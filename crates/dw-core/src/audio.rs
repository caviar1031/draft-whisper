use std::collections::HashSet;
use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};

use crate::models::{AudioVersion, Sentence, VoiceSampleResult, MAX_AUDIO_HISTORY};
use crate::paths::{sanitize_filename, StoragePaths};

pub const MAX_VOICE_CLONE_DATA_URI_SIZE: usize = 10 * 1024 * 1024;
pub const MAX_VOICE_CLONE_DURATION_MS: u64 = 30_000;

pub fn validate_voice_clone_data_uri_size(size: usize) -> Result<(), String> {
    if size >= MAX_VOICE_CLONE_DATA_URI_SIZE {
        return Err(format!(
            "Voice clone sample is too large after Base64 encoding ({:.2} MB); it must be under 10 MB",
            size as f64 / 1024.0 / 1024.0
        ));
    }
    Ok(())
}

pub fn audio_format(path: &Path) -> Result<(&'static str, &'static str), String> {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("wav") => Ok(("wav", "audio/wav")),
        Some("mp3") => Ok(("mp3", "audio/mpeg")),
        _ => Err("Voice clone samples must be WAV or MP3 files".into()),
    }
}

pub fn validate_audio_signature(format: &str, bytes: &[u8]) -> Result<(), String> {
    let valid = match format {
        "wav" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "mp3" => {
            bytes.starts_with(b"ID3")
                || (bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0)
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(format!(
            "The selected file content does not match its .{format} extension"
        ))
    }
}

pub fn validate_generated_audio(format: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err(format!(
            "Provider returned an empty {format} audio response"
        ));
    }
    validate_audio_signature(format, bytes)
        .map_err(|_| format!("Provider returned invalid {format} audio data"))?;
    audio_duration_ms(format, bytes)
        .map_err(|error| format!("Provider returned unreadable {format} audio data: {error}"))?;
    Ok(())
}

/// True when a payload looks like WAV audio that was cut off in transit.
/// Complete but non-WAV bodies, including HTML or JSON, return false.
pub fn is_truncated_audio(format: &str, bytes: &[u8]) -> bool {
    format == "wav" && wav_is_truncated(bytes)
}

fn wav_is_truncated(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || &bytes[0..4] != b"RIFF" {
        return false;
    }
    if bytes.len() < 12 {
        return true;
    }
    if &bytes[8..12] != b"WAVE" {
        return false;
    }
    let riff_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if bytes.len() < 8 + riff_size {
        return true;
    }

    let mut offset = 12usize;
    let mut saw_fmt = false;
    let mut saw_data = false;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let data_start = offset + 8;
        if data_start + chunk_size > bytes.len() {
            return true;
        }
        if chunk_id == b"fmt " {
            saw_fmt = true;
        } else if chunk_id == b"data" {
            saw_data = true;
        }
        offset = data_start + chunk_size + (chunk_size % 2);
    }
    offset < bytes.len() || !saw_fmt || !saw_data
}

pub fn validate_raw_audio_response(
    format: &str,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<(), String> {
    if let Some(content_type) = content_type {
        let normalized = content_type
            .split(';')
            .next()
            .unwrap_or(content_type)
            .trim()
            .to_ascii_lowercase();
        if normalized.starts_with("text/") || normalized == "application/json" {
            return Err(format!(
                "Provider returned {content_type} instead of {format} audio"
            ));
        }
    }
    validate_generated_audio(format, bytes)
}

pub fn wav_duration_ms(bytes: &[u8]) -> Result<u64, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV header".into());
    }
    let mut offset = 12usize;
    let mut byte_rate = None;
    let mut data_size = None;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let data_start = offset + 8;
        if data_start + chunk_size > bytes.len() {
            return Err("Invalid WAV chunk size".into());
        }
        if chunk_id == b"fmt " && chunk_size >= 12 {
            byte_rate = Some(u32::from_le_bytes(
                bytes[data_start + 8..data_start + 12].try_into().unwrap(),
            ));
        } else if chunk_id == b"data" {
            data_size = Some(chunk_size as u64);
        }
        offset = data_start + chunk_size + (chunk_size % 2);
    }
    let byte_rate = byte_rate
        .filter(|rate| *rate > 0)
        .ok_or("WAV byte rate is missing")?;
    let data_size = data_size.ok_or("WAV audio data is missing")?;
    Ok(data_size.saturating_mul(1000) / u64::from(byte_rate))
}

pub fn mp3_duration_ms(bytes: &[u8]) -> Result<u64, String> {
    let mut offset = if bytes.len() >= 10 && bytes.starts_with(b"ID3") {
        10 + (((bytes[6] & 0x7f) as usize) << 21)
            + (((bytes[7] & 0x7f) as usize) << 14)
            + (((bytes[8] & 0x7f) as usize) << 7)
            + (bytes[9] & 0x7f) as usize
    } else {
        0
    };
    let mut duration_micros = 0u64;
    let mut frame_count = 0usize;
    while offset + 4 <= bytes.len() {
        let header = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());
        if header & 0xffe0_0000 != 0xffe0_0000 {
            offset += 1;
            continue;
        }
        let version = (header >> 19) & 0b11;
        let layer = (header >> 17) & 0b11;
        let bitrate_index = ((header >> 12) & 0b1111) as usize;
        let sample_index = ((header >> 10) & 0b11) as usize;
        if version == 0b01
            || layer != 0b01
            || bitrate_index == 0
            || bitrate_index == 15
            || sample_index == 3
        {
            offset += 1;
            continue;
        }
        const MPEG1_BITRATES: [u32; 16] = [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
        ];
        const MPEG2_BITRATES: [u32; 16] = [
            0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
        ];
        const BASE_SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 32_000];
        let is_mpeg1 = version == 0b11;
        let bitrate = if is_mpeg1 {
            MPEG1_BITRATES[bitrate_index]
        } else {
            MPEG2_BITRATES[bitrate_index]
        };
        let divisor = match version {
            0b11 => 1,
            0b10 => 2,
            0b00 => 4,
            _ => unreachable!(),
        };
        let sample_rate = BASE_SAMPLE_RATES[sample_index] / divisor;
        let padding = ((header >> 9) & 1) as usize;
        let coefficient = if is_mpeg1 { 144 } else { 72 };
        let frame_length = coefficient * bitrate as usize * 1000 / sample_rate as usize + padding;
        if frame_length < 4 || offset + frame_length > bytes.len() {
            break;
        }
        let samples_per_frame = if is_mpeg1 { 1152u64 } else { 576u64 };
        duration_micros += samples_per_frame * 1_000_000 / u64::from(sample_rate);
        frame_count += 1;
        offset += frame_length;
    }
    if frame_count == 0 {
        return Err("No valid MP3 audio frames found".into());
    }
    Ok(duration_micros / 1000)
}

pub fn audio_duration_ms(format: &str, bytes: &[u8]) -> Result<u64, String> {
    match format {
        "wav" => wav_duration_ms(bytes),
        "mp3" => mp3_duration_ms(bytes),
        _ => Err("Unsupported audio format".into()),
    }
}

pub fn audio_duration_seconds(format: &str, bytes: &[u8]) -> Option<f64> {
    audio_duration_ms(format, bytes)
        .ok()
        .map(|ms| (ms as f64 / 1000.0 * 1000.0).round() / 1000.0)
}

pub fn read_audio_duration_seconds(path: &Path) -> Option<f64> {
    let (format, _) = audio_format(path).ok()?;
    let bytes = std::fs::read(path).ok()?;
    audio_duration_seconds(format, &bytes)
}

pub fn validate_voice_clone_duration(duration_ms: u64) -> Result<(), String> {
    if duration_ms >= MAX_VOICE_CLONE_DURATION_MS {
        return Err(format!(
            "Voice clone sample is too long ({:.1} seconds); it must be under 30 seconds",
            duration_ms as f64 / 1000.0
        ));
    }
    Ok(())
}

pub fn build_voice_clone_data_uri(path: &Path) -> Result<String, String> {
    let (format, mime_type) = audio_format(path)?;
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read voice clone reference audio: {e}"))?;
    validate_audio_signature(format, &bytes)?;
    let duration_ms = audio_duration_ms(format, &bytes)?;
    validate_voice_clone_duration(duration_ms)?;
    let data_uri = format!("data:{mime_type};base64,{}", STANDARD.encode(bytes));
    validate_voice_clone_data_uri_size(data_uri.len())?;
    Ok(data_uri)
}

pub fn read_audio_base64(paths: &StoragePaths, path: &str) -> Result<String, String> {
    let safe_path = paths.is_in_audio_dir(path)?;
    let bytes = std::fs::read(&safe_path)
        .map_err(|e| format!("Failed to read audio file: {safe_path:?} -> {e}"))?;
    let (format, _) = audio_format(&safe_path)?;
    validate_generated_audio(format, &bytes)?;
    Ok(STANDARD.encode(&bytes))
}

pub fn delete_audio_files(paths: &StoragePaths, file_paths: &[String]) -> Result<(), String> {
    let mut errors = Vec::new();
    for path in file_paths {
        match paths.is_in_audio_dir(path) {
            Ok(safe_path) => {
                if safe_path.is_file() {
                    if let Err(e) = std::fs::remove_file(&safe_path) {
                        errors.push(format!("{path}: {e}"));
                    }
                }
            }
            Err(e) => errors.push(format!("{path}: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Failed to delete audio files: {}",
            errors.join("; ")
        ))
    }
}

pub fn save_voice_sample(
    paths: &StoragePaths,
    source_path: &str,
    sample_id: &str,
) -> Result<VoiceSampleResult, String> {
    let src = Path::new(source_path);
    if !src.exists() {
        return Err(format!("Source file not found: {source_path}"));
    }
    let (format, mime_type) = audio_format(src)?;
    let metadata = std::fs::metadata(src)
        .map_err(|e| format!("Failed to inspect audio file metadata: {e}"))?;
    if metadata.len() > 8 * 1024 * 1024 {
        return Err(format!(
            "Voice clone sample is too large ({:.2} MB raw); Base64 Data URI must stay under 10 MB",
            metadata.len() as f64 / 1024.0 / 1024.0
        ));
    }
    let bytes = std::fs::read(src).map_err(|e| format!("Failed to read audio file: {e}"))?;
    validate_audio_signature(format, &bytes)?;
    let duration_ms = audio_duration_ms(format, &bytes)?;
    validate_voice_clone_duration(duration_ms)?;
    let encoded_size = format!("data:{mime_type};base64,{}", STANDARD.encode(&bytes)).len();
    validate_voice_clone_data_uri_size(encoded_size)?;
    let dir = paths.voice_samples_dir()?;
    let file_name = format!("{}.{}", sanitize_filename(sample_id), format);
    let dest = dir.join(&file_name);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Failed to save audio file: {e}"))?;

    Ok(VoiceSampleResult {
        file_path: dest.to_string_lossy().to_string(),
        format: format.to_string(),
        mime_type: mime_type.to_string(),
        byte_size: bytes.len() as u64,
        encoded_size,
        duration_ms,
    })
}

pub fn delete_voice_sample(paths: &StoragePaths, path: &str) -> Result<(), String> {
    let safe_path = paths.is_in_audio_dir(path)?;
    if safe_path.exists() {
        std::fs::remove_file(&safe_path)
            .map_err(|e| format!("Failed to delete sample file: {e}"))?;
    }
    Ok(())
}

/// Retain only the most recent `MAX_AUDIO_HISTORY` versions and return evicted paths.
pub fn retain_recent_audio_versions(
    history: Vec<AudioVersion>,
) -> (Vec<AudioVersion>, Vec<String>) {
    if history.len() <= MAX_AUDIO_HISTORY {
        return (history, Vec::new());
    }
    let split_idx = history.len() - MAX_AUDIO_HISTORY;
    let evicted: Vec<AudioVersion> = history[..split_idx].to_vec();
    let retained: Vec<AudioVersion> = history[split_idx..].to_vec();
    let retained_paths: HashSet<&str> = retained.iter().map(|v| v.audio_path.as_str()).collect();
    let evicted_paths = evicted
        .into_iter()
        .map(|v| v.audio_path)
        .filter(|path| !retained_paths.contains(path.as_str()))
        .collect();
    (retained, evicted_paths)
}

pub fn collect_unreferenced_audio(previous: &[Sentence], next: &[Sentence]) -> Vec<String> {
    let collect = |sentences: &[Sentence]| -> HashSet<String> {
        let mut set = HashSet::new();
        for s in sentences {
            if let Some(ref p) = s.audio_path {
                set.insert(p.clone());
            }
            for v in &s.audio_history {
                set.insert(v.audio_path.clone());
            }
        }
        set
    };
    let retained = collect(next);
    collect(previous)
        .into_iter()
        .filter(|p| !retained.contains(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_supported_audio_formats_and_signatures() {
        assert_eq!(audio_format(Path::new("sample.wav")).unwrap().0, "wav");
        assert_eq!(
            audio_format(Path::new("sample.mp3")).unwrap().1,
            "audio/mpeg"
        );
        assert!(audio_format(Path::new("sample.m4a")).is_err());
        assert!(validate_audio_signature("wav", b"RIFF\0\0\0\0WAVE").is_ok());
        assert!(validate_audio_signature("mp3", b"ID3\0").is_ok());
        assert!(validate_audio_signature("wav", b"not-a-wave").is_err());
    }

    #[test]
    fn rejects_non_audio_generated_responses() {
        assert!(validate_generated_audio("wav", b"<!DOCTYPE html>").is_err());
        assert!(validate_raw_audio_response("mp3", Some("text/html"), b"not-audio").is_err());
        assert!(!is_truncated_audio("wav", b"<!DOCTYPE html>"));
        assert!(!is_truncated_audio("mp3", b"ID3"));
    }

    #[test]
    fn detects_truncated_wav_headers_and_chunks() {
        let data_size = 16u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        wav.resize(wav.len() + data_size as usize, 0);
        assert!(!is_truncated_audio("wav", &wav));
        assert!(validate_generated_audio("wav", &wav).is_ok());

        assert!(is_truncated_audio("wav", b"RIFF"));
        assert!(is_truncated_audio("wav", &wav[..20]));
        let mut short_chunk = wav.clone();
        short_chunk.truncate(wav.len() - 4);
        assert!(is_truncated_audio("wav", &short_chunk));
        assert!(validate_generated_audio("wav", &short_chunk).is_err());
    }

    #[test]
    fn enforces_ten_megabyte_encoded_sample_limit() {
        assert!(validate_voice_clone_data_uri_size(MAX_VOICE_CLONE_DATA_URI_SIZE - 1).is_ok());
        assert!(validate_voice_clone_data_uri_size(MAX_VOICE_CLONE_DATA_URI_SIZE).is_err());
    }

    #[test]
    fn reads_wav_and_mp3_duration_and_enforces_thirty_seconds() {
        let data_size = 16_000u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        wav.resize(wav.len() + data_size as usize, 0);
        assert_eq!(audio_duration_ms("wav", &wav).unwrap(), 1_000);

        let mut mp3 = Vec::new();
        for _ in 0..10 {
            let mut frame = vec![0u8; 417];
            frame[0..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
            mp3.extend(frame);
        }
        let duration = audio_duration_ms("mp3", &mp3).unwrap();
        assert!((250..=270).contains(&duration));
        assert!(validate_voice_clone_duration(29_999).is_ok());
        assert!(validate_voice_clone_duration(30_000).is_err());
    }

    #[test]
    fn retains_only_five_most_recent_versions() {
        let history: Vec<AudioVersion> = (1..=7)
            .map(|i| AudioVersion {
                audio_path: format!("/tmp/v{i}.wav"),
                created_at: i as u64,
            })
            .collect();
        let (retained, evicted) = retain_recent_audio_versions(history);
        assert_eq!(retained.len(), 5);
        assert_eq!(retained[0].audio_path, "/tmp/v3.wav");
        assert_eq!(retained[4].audio_path, "/tmp/v7.wav");
        assert_eq!(evicted, vec!["/tmp/v1.wav", "/tmp/v2.wav"]);
    }
}
