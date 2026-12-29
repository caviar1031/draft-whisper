pub mod custom;
pub mod fish_audio;
pub mod mimo;

use std::sync::OnceLock;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

use crate::audio;
use crate::models::{ProviderId, TtsParams};

pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("failed to build HTTP client")
    })
}

pub fn build_speech_body(
    params: &TtsParams,
    text: &str,
    voice_audio_data_uri: Option<&str>,
) -> Result<Value, String> {
    match params.provider {
        ProviderId::Mimo => mimo::build_mimo_speech_body(params, text, voice_audio_data_uri),
        ProviderId::FishAudio => fish_audio::build_fish_speech_body(params, text),
        ProviderId::Custom => custom::build_custom_speech_body(params, text),
    }
}

pub async fn request_speech(
    params: &TtsParams,
    text: &str,
    voice_audio_data_uri: Option<&str>,
) -> Result<Vec<u8>, String> {
    let body = build_speech_body(params, text, voice_audio_data_uri)?;
    request_once(params, &body)
        .await
        .map_err(|error| error.to_string())
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechError {
    pub code: &'static str,
    pub http_status: Option<u16>,
    pub response_bytes: Option<usize>,
    pub retryable: bool,
    #[serde(skip)]
    retry_after: Option<Duration>,
}

impl std::fmt::Display for SpeechError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)?;
        if let Some(status) = self.http_status {
            write!(f, " (HTTP {status})")?;
        }
        if let Some(bytes) = self.response_bytes {
            write!(f, " [{bytes} bytes]")?;
        }
        Ok(())
    }
}

impl SpeechError {
    fn new(code: &'static str, status: Option<u16>, retryable: bool) -> Self {
        Self {
            code,
            http_status: status,
            retryable,
            response_bytes: None,
            retry_after: None,
        }
    }

    fn transport(error: reqwest::Error, status: Option<u16>) -> Self {
        // Never include the URL, request headers or provider payload in diagnostics.
        if error.is_timeout() {
            return Self::new("TIMEOUT", status, true);
        }
        if error.is_connect() || error.is_dns() {
            return Self::new("CONNECTION_FAILED", status, true);
        }
        if status.is_some() || error.is_body() || error.is_decode() {
            return Self::new("RESPONSE_READ_FAILED", status, true);
        }
        // Send-side request errors without an HTTP status (resets, closed
        // connections, interrupted writes) are transient. Builder, redirect
        // and other configuration failures stay permanent.
        if error.is_request() && !error.is_builder() && !error.is_redirect() {
            return Self::new("REQUEST_FAILED", status, true);
        }
        Self::new("REQUEST_FAILED", status, false)
    }

    fn http(status: u16, retry_after: Option<&reqwest::header::HeaderValue>) -> Self {
        let code = match status {
            429 => "RATE_LIMITED",
            401 | 403 => "AUTH_FAILED",
            408 => "TIMEOUT",
            _ => "HTTP_ERROR",
        };
        let mut error = Self::new(
            code,
            Some(status),
            matches!(status, 408 | 429 | 500 | 502 | 503 | 504),
        );
        if let Some(header) = retry_after {
            // Defer long or unrecognized Retry-After values to a later manual retry.
            match header
                .to_str()
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
            {
                Some(seconds @ 0..=30) => error.retry_after = Some(Duration::from_secs(seconds)),
                _ => error.retryable = false,
            }
        }
        error
    }
}

pub(crate) async fn request_with_retries(
    params: &TtsParams,
    text: &str,
    voice_audio_data_uri: Option<&str>,
    retry: bool,
    on_error: impl Fn(&SpeechError, u32, Option<Duration>),
) -> Result<Vec<u8>, String> {
    let body = build_speech_body(params, text, voice_audio_data_uri)?;
    let mut attempt = 1;
    loop {
        let error = match request_once(params, &body).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        if !retry || !error.retryable || attempt >= 3 {
            on_error(&error, attempt, None);
            return Err(format!("{error} (attempt {attempt})"));
        }
        let delay = retry_delay(attempt, error.retry_after);
        on_error(&error, attempt, Some(delay));
        tokio::time::sleep(delay).await;
        attempt += 1;
    }
}

fn retry_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
    retry_delay_with_jitter(attempt, retry_after, jitter)
}

fn retry_delay_with_jitter(attempt: u32, retry_after: Option<Duration>, jitter: u64) -> Duration {
    Duration::from_millis((500 << (attempt - 1)) + jitter).max(retry_after.unwrap_or_default())
}

fn invalid_audio_failure(format: &str, bytes: &[u8], status: Option<u16>) -> SpeechError {
    // A complete HTTP response can still carry a WAV that was cut off by the
    // provider. Treat clearly truncated headers or chunks as retryable, and
    // keep unrelated payloads such as HTML or JSON as permanent INVALID_AUDIO.
    let truncated = audio::is_truncated_audio(format, bytes);
    SpeechError {
        response_bytes: Some(bytes.len()),
        ..SpeechError::new(
            if truncated {
                "TRUNCATED_AUDIO"
            } else {
                "INVALID_AUDIO"
            },
            status,
            truncated,
        )
    }
}

async fn request_once(params: &TtsParams, body: &Value) -> Result<Vec<u8>, SpeechError> {
    let client = http_client();
    let resp = match params.provider {
        ProviderId::Mimo => {
            client
                .post(mimo::build_chat_endpoint(&params.base_url))
                .header("api-key", &params.api_key)
                .header("Content-Type", "application/json")
                .json(body)
                .send()
                .await
        }
        ProviderId::FishAudio => {
            client
                .post(fish_audio::build_fish_tts_endpoint(&params.base_url))
                .bearer_auth(&params.api_key)
                .header("Content-Type", "application/json")
                .header("model", params.model.trim())
                .json(body)
                .send()
                .await
        }
        ProviderId::Custom => {
            client
                .post(custom::custom_speech_endpoint(&params.base_url))
                .bearer_auth(&params.api_key)
                .header("Content-Type", "application/json")
                .json(body)
                .send()
                .await
        }
    }
    .map_err(|e| SpeechError::transport(e, None))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(SpeechError::http(
            status.as_u16(),
            resp.headers().get(reqwest::header::RETRY_AFTER),
        ));
    }
    let status = Some(status.as_u16());
    let content_type = resp.headers().get(reqwest::header::CONTENT_TYPE).cloned();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| SpeechError::transport(e, status))?;
    let failure = |code, retryable| SpeechError {
        response_bytes: Some(bytes.len()),
        ..SpeechError::new(code, status, retryable)
    };
    if bytes.is_empty() {
        return Err(failure("EMPTY_RESPONSE", true));
    }
    if params.provider != ProviderId::Mimo {
        if audio::validate_raw_audio_response(
            params.audio_format.as_str(),
            content_type.as_ref().and_then(|h| h.to_str().ok()),
            &bytes,
        )
        .is_err()
        {
            return Err(invalid_audio_failure(
                params.audio_format.as_str(),
                &bytes,
                status,
            ));
        }
        return Ok(bytes.to_vec());
    }
    let json: Value = serde_json::from_slice(&bytes).map_err(|e| {
        failure(
            if e.is_eof() {
                "TRUNCATED_JSON"
            } else {
                "INVALID_JSON"
            },
            true,
        )
    })?;
    let audio_data = json
        .pointer("/choices/0/message/audio/data")
        .and_then(Value::as_str)
        .ok_or_else(|| failure("MISSING_AUDIO", false))?;
    let audio = STANDARD
        .decode(audio_data)
        .map_err(|_| failure("INVALID_BASE64", false))?;
    if audio::validate_generated_audio(params.audio_format.as_str(), &audio).is_err() {
        return Err(invalid_audio_failure(
            params.audio_format.as_str(),
            &audio,
            status,
        ));
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AudioFormat, TtsMode};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const MINIMAL_WAV: &[u8] =
        b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";

    #[test]
    fn respects_rate_limits_and_skips_permanent_errors() {
        let rate = SpeechError::http(429, Some(&"7".parse().unwrap()));
        assert!(rate.retryable);
        assert_eq!(rate.retry_after, Some(Duration::from_secs(7)));
        assert!(!SpeechError::http(503, Some(&"120".parse().unwrap())).retryable);
        for status in [400, 401, 402, 403, 404, 422] {
            assert!(!SpeechError::http(status, None).retryable);
        }
    }

    #[test]
    fn retry_after_is_a_minimum_wait() {
        let rate = SpeechError::http(429, Some(&"7".parse().unwrap()));
        assert_eq!(
            retry_delay_with_jitter(1, rate.retry_after, 0),
            Duration::from_secs(7)
        );
        assert_eq!(
            retry_delay_with_jitter(1, None, 0),
            Duration::from_millis(500)
        );
        assert_eq!(
            retry_delay_with_jitter(2, Some(Duration::from_millis(200)), 10),
            Duration::from_millis(1010)
        );
    }

    type AttemptLog = Vec<(&'static str, u32, bool)>;

    #[derive(Clone)]
    struct FixtureResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        reset: bool,
    }

    impl FixtureResponse {
        fn http(status: u16, body: impl Into<Vec<u8>>) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body: body.into(),
                reset: false,
            }
        }

        fn reset() -> Self {
            Self {
                status: 0,
                headers: Vec::new(),
                body: Vec::new(),
                reset: true,
            }
        }
    }

    fn mimo_params(base_url: String) -> TtsParams {
        TtsParams {
            provider: ProviderId::Mimo,
            base_url,
            api_key: "private-key".into(),
            model: "test".into(),
            mode: TtsMode::Basic,
            voice: "Mia".into(),
            voice_design_prompt: String::new(),
            voice_clone_path: None,
            performance_prompt: String::new(),
            audio_format: AudioFormat::Wav,
        }
    }

    fn fish_params(base_url: String) -> TtsParams {
        TtsParams {
            provider: ProviderId::FishAudio,
            base_url,
            api_key: "private-key".into(),
            model: "test".into(),
            mode: TtsMode::Basic,
            voice: "voice".into(),
            voice_design_prompt: String::new(),
            voice_clone_path: None,
            performance_prompt: String::new(),
            audio_format: AudioFormat::Wav,
        }
    }

    fn simulate(
        responses: Vec<(u16, String)>,
        retry: bool,
    ) -> (Result<Vec<u8>, String>, AttemptLog) {
        simulate_provider(
            ProviderId::Mimo,
            responses
                .into_iter()
                .map(|(status, body)| FixtureResponse::http(status, body))
                .collect(),
            retry,
        )
    }

    fn simulate_provider(
        provider: ProviderId,
        responses: Vec<FixtureResponse>,
        retry: bool,
    ) -> (Result<Vec<u8>, String>, AttemptLog) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let params = match provider {
            ProviderId::Mimo => mimo_params(format!("http://{addr}")),
            ProviderId::FishAudio => fish_params(format!("http://{addr}")),
            ProviderId::Custom => unreachable!("tests use MiMo or Fish fixtures"),
        };
        let expected_attempts = responses.len();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accept_count = Arc::clone(&accepts);
        let server = std::thread::spawn(move || {
            for response in responses {
                let (mut socket, _) = listener.accept().unwrap();
                accept_count.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(&socket);
                let mut length = 0;
                for line in reader.by_ref().lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(size) = line.to_lowercase().strip_prefix("content-length: ") {
                        length = size.parse().unwrap();
                    }
                }
                reader.read_exact(&mut vec![0; length]).unwrap();
                if response.reset {
                    let _ = socket.shutdown(std::net::Shutdown::Both);
                    drop(socket);
                    continue;
                }
                let mut headers = format!(
                    "HTTP/1.1 {} Test\r\nConnection: close\r\nContent-Length: {}\r\n",
                    response.status,
                    response.body.len()
                );
                for (name, value) in response.headers {
                    headers.push_str(&format!("{name}: {value}\r\n"));
                }
                headers.push_str("\r\n");
                socket.write_all(headers.as_bytes()).unwrap();
                socket.write_all(&response.body).unwrap();
            }
        });
        let events = std::cell::RefCell::new(Vec::new());
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(request_with_retries(
                &params,
                "private script",
                None,
                retry,
                |err, n, delay| {
                    events.borrow_mut().push((err.code, n, delay.is_some()));
                },
            ));
        assert!(result.is_ok() || events.borrow().last().is_some_and(|e| !e.2));
        let actual_attempts = events.borrow().len() + usize::from(result.is_ok());
        assert_eq!(actual_attempts, expected_attempts);
        assert_eq!(accepts.load(Ordering::SeqCst), expected_attempts);
        server.join().unwrap();
        (result, events.into_inner())
    }

    fn mimo_audio_body(wav: &[u8]) -> String {
        serde_json::json!({"choices":[{"message":{"audio":{"data":STANDARD.encode(wav)}}}]})
            .to_string()
    }

    fn assert_redacted(text: &str) {
        for leak in [
            "private",
            "127.0.0.1",
            "localhost",
            "http://",
            "https://",
            "api-key",
            "private-key",
            "private script",
        ] {
            assert!(
                !text.to_ascii_lowercase().contains(leak),
                "leaked {leak:?} in {text}"
            );
        }
    }

    #[test]
    fn recovers_from_empty_and_truncated_responses() {
        let (result, events) = simulate(
            vec![
                (200, String::new()),
                (200, "{".into()),
                (200, mimo_audio_body(MINIMAL_WAV)),
            ],
            true,
        );
        assert_eq!(result.unwrap(), MINIMAL_WAV);
        assert_eq!(
            events,
            [("EMPTY_RESPONSE", 1, true), ("TRUNCATED_JSON", 2, true)]
        );
    }

    #[test]
    fn retries_truncated_wav_payloads_from_complete_http_responses() {
        let truncated = &MINIMAL_WAV[..MINIMAL_WAV.len() - 1];
        let (result, events) = simulate(
            vec![
                (200, mimo_audio_body(truncated)),
                (200, mimo_audio_body(MINIMAL_WAV)),
            ],
            true,
        );
        assert_eq!(result.unwrap(), MINIMAL_WAV);
        assert_eq!(events, [("TRUNCATED_AUDIO", 1, true)]);

        let (result, events) = simulate_provider(
            ProviderId::FishAudio,
            vec![
                FixtureResponse::http(200, truncated.to_vec()),
                FixtureResponse::http(200, MINIMAL_WAV.to_vec()),
            ],
            true,
        );
        assert_eq!(result.unwrap(), MINIMAL_WAV);
        assert_eq!(events, [("TRUNCATED_AUDIO", 1, true)]);
    }

    #[test]
    fn keeps_permanent_invalid_audio_unretried() {
        let (result, events) = simulate(vec![(200, mimo_audio_body(b"<!DOCTYPE html>"))], true);
        assert_eq!(events, [("INVALID_AUDIO", 1, false)]);
        assert_redacted(&result.unwrap_err());
    }

    #[test]
    fn no_retry_makes_a_single_attempt_on_transient_failure() {
        let (result, events) = simulate(vec![(200, String::new())], false);
        assert_eq!(events, [("EMPTY_RESPONSE", 1, false)]);
        assert!(result.unwrap_err().contains("attempt 1"));
    }

    #[test]
    fn retries_send_side_connection_resets() {
        let (result, events) = simulate_provider(
            ProviderId::Mimo,
            vec![
                FixtureResponse::reset(),
                FixtureResponse::http(200, mimo_audio_body(MINIMAL_WAV)),
            ],
            true,
        );
        assert_eq!(result.unwrap(), MINIMAL_WAV);
        assert_eq!(events.len(), 1);
        assert!(events[0].2);
        assert!(matches!(
            events[0].0,
            "REQUEST_FAILED" | "CONNECTION_FAILED" | "RESPONSE_READ_FAILED"
        ));
    }

    #[test]
    fn redacts_transport_errors_and_request_urls() {
        let params = mimo_params("http://127.0.0.1:1/private-secret-path?api_key=private".into());
        let events = std::cell::RefCell::new(Vec::new());
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(request_with_retries(
                &params,
                "private script",
                None,
                false,
                |err, n, delay| {
                    events.borrow_mut().push((err.code, n, delay.is_some()));
                    let encoded = serde_json::to_string(err).unwrap();
                    assert_redacted(&err.to_string());
                    assert_redacted(&encoded);
                },
            ));
        let message = result.unwrap_err();
        assert_redacted(&message);
        assert_eq!(events.borrow().len(), 1);
        assert!(!events.borrow()[0].2);

        let builder = mimo_params("http://[".into());
        let builder_error = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(request_once(&builder, &serde_json::json!({})))
            .unwrap_err();
        assert_eq!(builder_error.code, "REQUEST_FAILED");
        assert!(!builder_error.retryable);
        assert_redacted(&builder_error.to_string());
    }

    #[test]
    fn stops_after_three_attempts_and_redacts_payloads() {
        let (result, events) = simulate(vec![(200, "private response".into()); 3], true);
        assert_eq!(events.len(), 3);
        assert_eq!(events[2], ("INVALID_JSON", 3, false));
        assert_redacted(&result.unwrap_err());
        for (status, retry, code) in [
            (401, true, "AUTH_FAILED"),
            (503, false, "HTTP_ERROR"),
            (200, true, "MISSING_AUDIO"),
        ] {
            let (result, events) = simulate(vec![(status, r#"{"error":"private"}"#.into())], retry);
            assert_eq!(events, [(code, 1, false)]);
            let message = result.unwrap_err();
            assert!(message.contains(&format!("HTTP {status}")));
            assert_redacted(&message);
        }
    }
}
