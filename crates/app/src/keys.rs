//! API keys. They live in the operating system's credential store, or in memory
//! until the app closes. Nothing in here can hand a key to the UI.

use crate::Fail;
use iveq_types::{ErrorCode, KeyStorage};
use keyring_core::{CredentialStore, Entry, Error};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

const SERVICE: &str = "io.iveq.desktop";

pub struct Keys {
    session: Mutex<HashMap<String, String>>,
    system: Option<Arc<CredentialStore>>,
}

/// A key belongs to one provider at one address, so changing the address can
/// never send the key somewhere else.
pub fn name_for(provider: &str, base_url: &str) -> String {
    let origin = reqwest::Url::parse(base_url).map(|u| u.origin().ascii_serialization()).unwrap_or_default();
    format!("{provider}@{origin}")
}

impl Keys {
    pub fn system() -> Self {
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new().map(|s| s as Arc<CredentialStore>);
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new().map(|s| s as Arc<CredentialStore>);
        #[cfg(target_os = "linux")]
        let store = zbus_secret_service_keyring_store::Store::new().map(|s| s as Arc<CredentialStore>);
        Self { session: Mutex::default(), system: store.ok() }
    }

    pub fn session_only() -> Self {
        Self { session: Mutex::default(), system: None }
    }

    fn entry(&self, name: &str) -> Option<Entry> {
        Entry::new_in_store(self.system.as_ref()?, SERVICE, name).ok()
    }

    pub fn set(&self, name: &str, key: &str, storage: KeyStorage) -> Result<(), Fail> {
        match storage {
            KeyStorage::Session => {
                self.session.lock().unwrap().insert(name.into(), key.into());
                Ok(())
            }
            KeyStorage::OsStore => {
                let saved = self.entry(name).is_some_and(|e| e.set_password(key).is_ok());
                let message = "This computer's password store is not available.";
                if saved { Ok(()) } else { Err(Fail::new(ErrorCode::KeyStoreUnavailable, message)) }
            }
            KeyStorage::EncryptedFile => {
                Err(Fail::new(ErrorCode::KeyStoreUnavailable, "Encrypted key files are not supported yet."))
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let session = self.session.lock().unwrap().get(name).cloned();
        session.or_else(|| self.entry(name)?.get_password().ok())
    }

    pub fn delete(&self, name: &str) -> Result<(), Fail> {
        self.session.lock().unwrap().remove(name);
        match self.entry(name).map(|e| e.delete_credential()) {
            None | Some(Ok(()) | Err(Error::NoEntry)) => Ok(()),
            Some(Err(_)) => Err(Fail::new(ErrorCode::KeyStoreUnavailable, "The saved key could not be removed.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_tied_to_the_address_it_was_entered_for() {
        let a = name_for("p", "https://opencode.ai/inference/openai/v1");
        assert_eq!(a, name_for("p", "https://opencode.ai/other"));
        assert_ne!(a, name_for("p", "https://evil.example/inference/openai/v1"));
        assert_ne!(a, name_for("p", "http://opencode.ai/inference/openai/v1"));
    }

    /// Uses the real credential store, so it only runs when asked for:
    /// dbus-run-session -- sh -c 'echo x | gnome-keyring-daemon --unlock; cargo test -p iveq-app -- --ignored'
    #[test]
    #[ignore = "touches the system credential store"]
    fn the_system_store_keeps_and_forgets_a_key() {
        let k = Keys::system();
        k.set("selftest@x", "value", KeyStorage::OsStore).unwrap();
        assert_eq!(Keys::system().get("selftest@x").as_deref(), Some("value"));
        k.delete("selftest@x").unwrap();
        assert!(Keys::system().get("selftest@x").is_none());
    }

    #[test]
    fn without_a_system_store_only_the_session_works() {
        let k = Keys::session_only();
        assert_eq!(k.set("a", "x", KeyStorage::OsStore).unwrap_err().0.code, ErrorCode::KeyStoreUnavailable);
        k.set("a", "x", KeyStorage::Session).unwrap();
        assert_eq!(k.get("a").as_deref(), Some("x"));
        k.delete("a").unwrap();
        assert!(k.get("a").is_none());
    }
}
