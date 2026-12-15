use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const CURRENT_STORAGE_VERSION: u32 = 1;
pub const MAX_AUDIO_HISTORY: usize = 5;
pub const DEFAULT_CONCURRENCY: usize = 3;
pub const MIN_CONCURRENCY: usize = 1;
pub const MAX_CONCURRENCY: usize = 5;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TtsMode {
    Basic,
    VoiceDesign,
    VoiceClone,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum ProviderId {
    #[serde(rename = "mimo")]
    Mimo,
    #[serde(rename = "fish-audio")]
    FishAudio,
    #[serde(rename = "custom")]
    Custom,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    Mp3,
    Wav,
}

impl AudioFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }

    pub const fn extension(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormatTestResult {
    pub supported: bool,
    pub tested_at: u64,
    pub model_id: String,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub type AudioFormatTestResults = HashMap<AudioFormat, AudioFormatTestResult>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsParams {
    pub provider: ProviderId,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub mode: TtsMode,
    pub voice: String,
    pub voice_design_prompt: String,
    pub voice_clone_path: Option<String>,
    pub performance_prompt: String,
    pub audio_format: AudioFormat,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsResult {
    pub audio_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiVoice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityMapping {
    pub enabled: bool,
    pub model_id: String,
    #[serde(default)]
    pub format_tests: AudioFormatTestResults,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CapabilityMappings {
    pub basic: CapabilityMapping,
    #[serde(rename = "voice-design")]
    pub voice_design: CapabilityMapping,
    #[serde(rename = "voice-clone")]
    pub voice_clone: CapabilityMapping,
}

impl CapabilityMappings {
    pub fn get(&self, mode: TtsMode) -> &CapabilityMapping {
        match mode {
            TtsMode::Basic => &self.basic,
            TtsMode::VoiceDesign => &self.voice_design,
            TtsMode::VoiceClone => &self.voice_clone,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiConfig {
    pub id: String,
    pub name: String,
    pub provider: ProviderId,
    pub base_url: String,
    pub created_at: u64,
    pub capabilities: CapabilityMappings,
    #[serde(default)]
    pub voices: Vec<ApiVoice>,
}

/// Safe public view of an API config (never exposes raw API keys).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiConfigPublicView {
    pub id: String,
    pub name: String,
    pub provider: ProviderId,
    pub base_url: String,
    pub created_at: u64,
    pub capabilities: CapabilityMappings,
    pub voices: Vec<ApiVoice>,
    pub has_api_key: bool,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum LanguagePreference {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub language: LanguagePreference,
    #[serde(default)]
    pub theme: ThemePreference,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub api_configs: Vec<ApiConfig>,
    #[serde(default)]
    pub default_api_config_id: Option<String>,
}

const fn default_concurrency() -> usize {
    DEFAULT_CONCURRENCY
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePreference::System,
            theme: ThemePreference::System,
            concurrency: DEFAULT_CONCURRENCY,
            project: None,
            api_configs: Vec::new(),
            default_api_config_id: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceDesignPreset {
    pub id: String,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub preview_audio_path: Option<String>,
    #[serde(default)]
    pub preview_text: String,
    #[serde(default)]
    pub preview_api_config_id: Option<String>,
    #[serde(default)]
    pub last_verified_at: Option<u64>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCloneSample {
    pub id: String,
    pub name: String,
    pub file_path: String,
    #[serde(default)]
    pub created_at: u64,
    pub format: String,
    pub mime_type: String,
    #[serde(default)]
    pub byte_size: u64,
    #[serde(default)]
    pub encoded_size: usize,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default = "default_sample_source")]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_prompt: Option<String>,
}

fn default_sample_source() -> String {
    "uploaded".to_string()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSampleResult {
    pub file_path: String,
    pub format: String,
    pub mime_type: String,
    pub byte_size: u64,
    pub encoded_size: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SentenceStatus {
    #[default]
    Pending,
    Queued,
    Generating,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioVersion {
    pub audio_path: String,
    pub created_at: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sentence {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub style_instruction: String,
    #[serde(default)]
    pub status: SentenceStatus,
    #[serde(default)]
    pub audio_path: Option<String>,
    #[serde(default)]
    pub audio_history: Vec<AudioVersion>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasicVoiceConfig {
    pub mode: TtsMode,
    #[serde(default)]
    pub voice: String,
    #[serde(default)]
    pub performance_prompt: String,
}

impl Default for BasicVoiceConfig {
    fn default() -> Self {
        Self {
            mode: TtsMode::Basic,
            voice: String::new(),
            performance_prompt: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceDesignConfig {
    pub mode: TtsMode,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub prompt: String,
}

impl Default for VoiceDesignConfig {
    fn default() -> Self {
        Self {
            mode: TtsMode::VoiceDesign,
            preset_id: None,
            prompt: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCloneConfig {
    pub mode: TtsMode,
    #[serde(default)]
    pub sample_id: Option<String>,
    #[serde(default)]
    pub sample_path: Option<String>,
    #[serde(default)]
    pub performance_prompt: String,
}

impl Default for VoiceCloneConfig {
    fn default() -> Self {
        Self {
            mode: TtsMode::VoiceClone,
            sample_id: None,
            sample_path: None,
            performance_prompt: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectVoiceConfigs {
    #[serde(default)]
    pub basic: BasicVoiceConfig,
    #[serde(default, rename = "voice-design")]
    pub voice_design: VoiceDesignConfig,
    #[serde(default, rename = "voice-clone")]
    pub voice_clone: VoiceCloneConfig,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[serde(default)]
    pub api_config_id: Option<String>,
    #[serde(default = "default_tts_mode")]
    pub mode: TtsMode,
    #[serde(default = "default_audio_format")]
    pub output_format: AudioFormat,
    #[serde(default)]
    pub voice_configs: ProjectVoiceConfigs,
    #[serde(default)]
    pub sentences: Vec<Sentence>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub updated_at: u64,
}

const fn default_tts_mode() -> TtsMode {
    TtsMode::Basic
}

const fn default_audio_format() -> AudioFormat {
    AudioFormat::Wav
}

impl Default for Project {
    fn default() -> Self {
        Self {
            api_config_id: None,
            mode: TtsMode::Basic,
            output_format: AudioFormat::Wav,
            voice_configs: ProjectVoiceConfigs::default(),
            sentences: Vec::new(),
            revision: 0,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub name: Option<String>,
    pub sentence_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
    pub mode: TtsMode,
    pub api_config_id: Option<String>,
    pub revision: u64,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectConfigPatch {
    pub api_config_id: Option<Option<String>>,
    pub mode: Option<TtsMode>,
    pub output_format: Option<AudioFormat>,
    pub voice: Option<String>,
    pub voice_design_preset_id: Option<Option<String>>,
    pub voice_design_prompt: Option<String>,
    pub voice_clone_sample_id: Option<Option<String>>,
    pub voice_clone_path: Option<Option<String>>,
    pub performance_prompt: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptLineInput {
    pub text: String,
    #[serde(default, alias = "style")]
    pub style_instruction: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedSentenceEntry {
    pub index: usize,
    pub sentence_id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style_instruction: String,
    pub file: String,
    pub audio_path: String,
    pub source_audio_path: String,
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectExportResult {
    pub project: Option<String>,
    pub output_dir: String,
    pub manifest_path: String,
    pub exported_count: usize,
    pub skipped_count: usize,
    pub total_duration: f64,
    pub items: Vec<ExportedSentenceEntry>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationPlan {
    pub project: Option<String>,
    pub api_config_id: Option<String>,
    pub api_config_name: Option<String>,
    pub provider: Option<ProviderId>,
    pub mode: TtsMode,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub audio_format: AudioFormat,
    pub concurrency: usize,
    pub target_count: usize,
    pub target_sentence_ids: Vec<String>,
    pub has_api_key: bool,
    pub ready: bool,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationSentenceResult {
    pub sentence_id: String,
    pub status: SentenceStatus,
    pub audio_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationBatchResult {
    pub project: Option<String>,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub results: Vec<GenerationSentenceResult>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyFrontendSnapshot {
    pub settings: Option<Settings>,
    #[serde(default)]
    pub voice_designs: Vec<VoiceDesignPreset>,
    #[serde(default)]
    pub voice_samples: Vec<VoiceCloneSample>,
    #[serde(default)]
    pub default_project: Option<Project>,
    #[serde(default)]
    pub named_projects: HashMap<String, Project>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub pid: u32,
    pub endpoint: String,
    pub token: String,
    pub started_at: u64,
}
