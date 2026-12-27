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
        let code = if error.is_timeout() {
            "TIMEOUT"
        } else if error.is_connect() {
            "CONNECTION_FAILED"
        } else if status.is_some() {
            "RESPONSE_READ_FAILED"
        } else {
            "REQUEST_FAILED"
        };
        Self::new(code, status, code != "REQUEST_FAILED")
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
        let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
        let delay = Duration::from_millis((500 << (attempt - 1)) + jitter)
            .max(error.retry_after.unwrap_or_default());
        on_error(&error, attempt, Some(delay));
        tokio::time::sleep(delay).await;
        attempt += 1;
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
        audio::validate_raw_audio_response(
            params.audio_format.as_str(),
            content_type.as_ref().and_then(|h| h.to_str().ok()),
            &bytes,
        )
        .map_err(|_| failure("INVALID_AUDIO", false))?;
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
    audio::validate_generated_audio(params.audio_format.as_str(), &audio)
        .map_err(|_| failure("INVALID_AUDIO", false))?;
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AudioFormat, TtsMode};
    use std::io::{BufRead, BufReader, Read, Write};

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

    type AttemptLog = Vec<(&'static str, u32, bool)>;

    fn simulate(
        responses: Vec<(u16, String)>,
        retry: bool,
    ) -> (Result<Vec<u8>, String>, AttemptLog) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let params = TtsParams {
            provider: ProviderId::Mimo,
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            api_key: "private-key".into(),
            model: "test".into(),
            mode: TtsMode::Basic,
            voice: "Mia".into(),
            voice_design_prompt: String::new(),
            voice_clone_path: None,
            performance_prompt: String::new(),
            audio_format: AudioFormat::Wav,
        };
        let expected_attempts = responses.len();
        let server = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut socket, _) = listener.accept().unwrap();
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
                write!(socket, "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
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
        server.join().unwrap();
        (result, events.into_inner())
    }

    #[test]
    fn recovers_from_empty_and_truncated_responses() {
        let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";
        let body =
            serde_json::json!({"choices":[{"message":{"audio":{"data":STANDARD.encode(wav)}}}]});
        let (result, events) = simulate(
            vec![
                (200, String::new()),
                (200, "{".into()),
                (200, body.to_string()),
            ],
            true,
        );
        assert_eq!(result.unwrap(), wav);
        assert_eq!(
            events,
            [("EMPTY_RESPONSE", 1, true), ("TRUNCATED_JSON", 2, true)]
        );
    }

    #[test]
    fn stops_after_three_attempts_and_redacts_payloads() {
        let (result, events) = simulate(vec![(200, "private response".into()); 3], true);
        assert_eq!(events.len(), 3);
        assert_eq!(events[2], ("INVALID_JSON", 3, false));
        assert!(!result.unwrap_err().contains("private"));
        for (status, retry, code) in [
            (401, true, "AUTH_FAILED"),
            (503, false, "HTTP_ERROR"),
            (200, true, "MISSING_AUDIO"),
        ] {
            let (result, events) = simulate(vec![(status, r#"{"error":"private"}"#.into())], retry);
            assert_eq!(events, [(code, 1, false)]);
            let message = result.unwrap_err();
            assert!(message.contains(&format!("HTTP {status}")));
            assert!(!message.contains("private"));
        }
    }
}
