//! DraftWhisper Core Engine — platform- and UI-agnostic domain logic,
//! JSON file storage with file locking, credential access, audio validation,
//! TTS provider orchestration, and local live-sync protocol.

pub mod audio;
pub mod catalog;
pub mod credentials;
pub mod engine;
pub mod models;
pub mod paths;
pub mod storage;
pub mod sync;
pub mod tts;

pub use engine::DraftWhisperEngine;
pub use paths::StoragePaths;
pub use storage::JsonStore;
pub use sync::{is_desktop_app_running, start_sync_server, CoreEvent, SyncServerHandle};
