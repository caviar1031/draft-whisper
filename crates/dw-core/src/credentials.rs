#[cfg(any(target_os = "macos", target_os = "windows"))]
const CREDENTIAL_SERVICE: &str = "com.draft-whisper.api-key";
const LEGACY_CREDENTIAL_ACCOUNT: &str = "default";

pub fn credential_account(config_id: &str) -> Result<String, String> {
    if config_id.is_empty()
        || !config_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Invalid API configuration ID".into());
    }
    Ok(format!("api-config:{config_id}"))
}

#[cfg(target_os = "macos")]
fn load_credential_account(account: &str) -> Result<Option<String>, String> {
    let output = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            CREDENTIAL_SERVICE,
            "-a",
            account,
            "-w",
        ])
        .output()
        .map_err(|e| format!("Failed to run security command: {e}"))?;
    if !output.status.success() {
        return Ok(None);
    }
    let key = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!key.is_empty()).then_some(key))
}

#[cfg(target_os = "macos")]
fn save_credential_account(account: &str, api_key: &str) -> Result<(), String> {
    let output = std::process::Command::new("security")
        .args([
            "add-generic-password",
            "-s",
            CREDENTIAL_SERVICE,
            "-a",
            account,
            "-w",
            api_key,
            "-U",
        ])
        .output()
        .map_err(|e| format!("Failed to run security command: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to save API key to Keychain: {stderr}"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn delete_credential_account(account: &str) -> Result<(), String> {
    let output = std::process::Command::new("security")
        .args([
            "delete-generic-password",
            "-s",
            CREDENTIAL_SERVICE,
            "-a",
            account,
        ])
        .output()
        .map_err(|e| format!("Failed to run security command: {e}"))?;
    if !output.status.success() {
        log::warn!("Keychain entry did not exist: {account}");
    }
    Ok(())
}

#[cfg(target_os = "windows")]
static WINDOWS_CREDENTIAL_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "windows")]
fn windows_credential_entry(account: &str) -> Result<keyring_core::Entry, String> {
    use keyring_core::api::CredentialStoreApi;

    windows_native_keyring_store::Store::new()
        .and_then(|store| store.build(CREDENTIAL_SERVICE, account, None))
        .map_err(|error| format!("Failed to access Windows Credential Manager: {error}"))
}

#[cfg(target_os = "windows")]
fn lock_windows_credential_store() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    WINDOWS_CREDENTIAL_STORE_LOCK
        .lock()
        .map_err(|_| "Windows Credential Manager lock was poisoned".to_string())
}

#[cfg(target_os = "windows")]
fn load_credential_account(account: &str) -> Result<Option<String>, String> {
    let _guard = lock_windows_credential_store()?;
    let entry = windows_credential_entry(account)?;
    match entry.get_password() {
        Ok(key) => Ok((!key.is_empty()).then_some(key)),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!(
            "Failed to load API key from Windows Credential Manager: {error}"
        )),
    }
}

#[cfg(target_os = "windows")]
fn save_credential_account(account: &str, api_key: &str) -> Result<(), String> {
    let _guard = lock_windows_credential_store()?;
    windows_credential_entry(account)?
        .set_password(api_key)
        .map_err(|error| format!("Failed to save API key to Windows Credential Manager: {error}"))
}

#[cfg(target_os = "windows")]
fn delete_credential_account(account: &str) -> Result<(), String> {
    let _guard = lock_windows_credential_store()?;
    match windows_credential_entry(account)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring_core::Error::NoEntry) => {
            log::warn!("Windows Credential Manager entry did not exist: {account}");
            Ok(())
        }
        Err(error) => Err(format!(
            "Failed to delete API key from Windows Credential Manager: {error}"
        )),
    }
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    not(any(test, feature = "test-support"))
))]
fn load_credential_account(_account: &str) -> Result<Option<String>, String> {
    Err("Secure API key storage is not supported on this platform".into())
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    not(any(test, feature = "test-support"))
))]
fn save_credential_account(_account: &str, _api_key: &str) -> Result<(), String> {
    Err("Secure API key storage is not supported on this platform".into())
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    not(any(test, feature = "test-support"))
))]
fn delete_credential_account(_account: &str) -> Result<(), String> {
    Err("Secure API key storage is not supported on this platform".into())
}

// Linux and other hosts have no Keychain/Credential Manager. Tests keep keys in
// process memory so CLI and engine generation can run against local fixtures.
#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    any(test, feature = "test-support")
))]
mod memory_credentials {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    fn store() -> &'static Mutex<HashMap<String, String>> {
        static STORE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
        STORE.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub fn load(account: &str) -> Result<Option<String>, String> {
        Ok(store()
            .lock()
            .map_err(|_| "Failed to lock in-memory credential store".to_string())?
            .get(account)
            .cloned())
    }

    pub fn save(account: &str, api_key: &str) -> Result<(), String> {
        store()
            .lock()
            .map_err(|_| "Failed to lock in-memory credential store".to_string())?
            .insert(account.to_string(), api_key.to_string());
        Ok(())
    }

    pub fn delete(account: &str) -> Result<(), String> {
        store()
            .lock()
            .map_err(|_| "Failed to lock in-memory credential store".to_string())?
            .remove(account);
        Ok(())
    }
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    any(test, feature = "test-support")
))]
fn load_credential_account(account: &str) -> Result<Option<String>, String> {
    memory_credentials::load(account)
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    any(test, feature = "test-support")
))]
fn save_credential_account(account: &str, api_key: &str) -> Result<(), String> {
    memory_credentials::save(account, api_key)
}

#[cfg(all(
    not(any(target_os = "macos", target_os = "windows")),
    any(test, feature = "test-support")
))]
fn delete_credential_account(account: &str) -> Result<(), String> {
    memory_credentials::delete(account)
}

pub fn save_api_key(config_id: &str, api_key: &str) -> Result<(), String> {
    save_credential_account(&credential_account(config_id)?, api_key)
}

pub fn load_api_key(config_id: &str) -> Result<Option<String>, String> {
    load_credential_account(&credential_account(config_id)?)
}

pub fn delete_api_key(config_id: &str) -> Result<(), String> {
    delete_credential_account(&credential_account(config_id)?)
}

pub fn migrate_legacy_api_key(config_id: &str) -> Result<Option<String>, String> {
    let account = credential_account(config_id)?;
    if let Some(existing) = load_credential_account(&account)? {
        return Ok(Some(existing));
    }
    let Some(legacy) = load_credential_account(LEGACY_CREDENTIAL_ACCOUNT)? else {
        return Ok(None);
    };
    save_credential_account(&account, &legacy)?;
    delete_credential_account(LEGACY_CREDENTIAL_ACCOUNT)?;
    Ok(Some(legacy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_api_credential_accounts() {
        assert_eq!(
            credential_account("config-A_42").unwrap(),
            "api-config:config-A_42"
        );
        for invalid in ["", "with space", "../escape", "配置"] {
            assert!(credential_account(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    #[ignore = "writes a temporary entry to the system credential store"]
    fn stores_api_keys_in_system_credential_store() {
        let account = format!("integration-test-{}", std::process::id());
        let secret = "draft-whisper-credential-test";
        let result = (|| -> Result<(), String> {
            save_credential_account(&account, secret)?;
            #[cfg(target_os = "windows")]
            {
                let attributes = windows_credential_entry(&account)?
                    .get_attributes()
                    .map_err(|error| format!("Failed to inspect the test credential: {error}"))?;
                let expected_target = format!("{account}.{CREDENTIAL_SERVICE}");
                if attributes.get("target_name") != Some(&expected_target)
                    || attributes.get("persistence").map(String::as_str) != Some("Enterprise")
                {
                    return Err("Windows credential target or persistence changed".into());
                }
            }
            let loaded = load_credential_account(&account)?;
            if loaded.as_deref() != Some(secret) {
                return Err("System credential store returned a different value".into());
            }
            Ok(())
        })();
        let cleanup = delete_credential_account(&account);

        result.expect("failed to round-trip a system credential");
        cleanup.expect("failed to remove the temporary system credential");
        assert_eq!(load_credential_account(&account).unwrap(), None);
    }
}
