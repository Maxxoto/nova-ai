//! Web-search credential (research-assistant R1): the Brave Search key lives in
//! the macOS Keychain beside the model key and is injected into the brain at
//! spawn, so `web_search` works with no environment variable set by anyone.
//!
//! `WebSearchTool` already reads `BRAVE_API_KEY` from the sidecar's environment
//! (`src/app/infrastructure/tools/web.py:79`) and the ask path registers it from
//! that variable (`src/app/interfaces/sidecar/server.py:396`). The shell is the
//! only place the key can come from without a hand-exported variable, so this
//! module is the whole of the shell-side change: a second Keychain entry, read
//! at spawn, never written to `settings.json`.

use std::sync::mpsc;
use std::time::Duration;

use keyring::Entry;

/// The service is the app's, not this module's: the search key is a second
/// account in the same Keychain service as the model key (`llm.rs`), declared
/// once so the two entries cannot drift into different services.
use crate::llm::KEYCHAIN_SERVICE;

/// The account name of the search entry. A second entry beside the model key's
/// (`llm::keychain_user()`): clearing one must never clear the other, and a
/// search key typed by mistake must not replace the key that answers questions.
pub const KEYCHAIN_USER_SEARCH: &str = "search-api-key";

/// The variable the brain's `WebSearchTool` reads, spelled exactly as the tool
/// spells it — see `src/app/infrastructure/tools/web.py:79`.
pub const ENV_SEARCH_KEY: &str = "BRAVE_API_KEY";

/// How long the spawn path waits for the Keychain before giving up on the key
/// this round. An unanswered access prompt must never starve the supervisor —
/// while it blocked, the brain never spawned and logged nothing at all.
const KEYCHAIN_READ_TIMEOUT: Duration = Duration::from_secs(3);

/// The one operation this module needs from a credential store. The real
/// implementation is the login Keychain; a test drives the same code through an
/// in-memory store, because an unsigned test binary cannot write the user's
/// Keychain without a prompt.
pub trait SecretStore {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

pub struct KeychainStore {
    entry: Entry,
}

impl KeychainStore {
    pub fn new() -> Result<Self, String> {
        let entry = Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER_SEARCH)
            .map_err(|e| format!("keychain unavailable: {e}"))?;
        Ok(Self { entry })
    }
}

impl SecretStore for KeychainStore {
    fn get(&self) -> Result<Option<String>, String> {
        match self.entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keychain read failed: {e}")),
        }
    }

    fn set(&self, value: &str) -> Result<(), String> {
        self.entry
            .set_password(value)
            .map_err(|e| format!("keychain write failed: {e}"))
    }

    fn delete(&self) -> Result<(), String> {
        match self.entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keychain delete failed: {e}")),
        }
    }
}

/// The stored key, trimmed, or `None`. An empty entry reads as "no key" so a
/// whitespace paste cannot look configured to the row that shows it.
pub fn read_key(store: &dyn SecretStore) -> Option<String> {
    store
        .get()
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Stores `raw` trimmed. An empty value clears the entry instead of writing an
/// empty credential, and the return value is what the Settings row shows.
pub fn write_key(store: &dyn SecretStore, raw: &str) -> Result<bool, String> {
    let key = raw.trim();
    if key.is_empty() {
        store.delete()?;
        return Ok(false);
    }
    store.set(key)?;
    Ok(true)
}

pub fn delete_key(store: &dyn SecretStore) -> Result<(), String> {
    store.delete()
}

/// Env pairs that carry the key into the brain. Empty when there is no key, so
/// an unconfigured shell injects nothing and `web_search` keeps answering that
/// it is unconfigured.
pub fn env_for_key(key: Option<String>) -> Vec<(String, String)> {
    match key {
        Some(key) => vec![(ENV_SEARCH_KEY.to_string(), key)],
        None => Vec::new(),
    }
}

/// The search key for this spawn: bounded, because an unanswered Keychain
/// prompt once starved the brain entirely.
pub fn stored_search_key_bounded() -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let key = stored_search_key();
        if tx.send(key.clone()).is_err() {
            // The spawn already gave up waiting: the prompt was answered
            // afterwards, so take the key into a fresh brain generation.
            if key.is_some() {
                eprintln!("ruoxi: keychain answered late — recycling the brain with the search key");
                crate::supervisor::request_brain_restart();
            }
        }
    });
    match rx.recv_timeout(KEYCHAIN_READ_TIMEOUT) {
        Ok(key) => key,
        Err(_) => {
            eprintln!(
                "ruoxi: keychain read still waiting (access prompt?) — spawning the brain without the search key"
            );
            None
        }
    }
}

pub fn stored_search_key() -> Option<String> {
    read_key(&KeychainStore::new().ok()?)
}

/// Put the store back to what it held before a change whose settings record
/// failed, so the Keychain and the row never disagree about whether a key is set.
fn restore_key(store: &dyn SecretStore, previous: &Option<String>) -> Result<(), String> {
    match previous {
        Some(value) => store.set(value),
        None => store.delete(),
    }
}

fn roll_back(store: &dyn SecretStore, previous: &Option<String>) {
    if let Err(error) = restore_key(store, previous) {
        eprintln!("ruoxi: could not restore the search key after a failed settings record: {error}");
    }
}

/// Persist a search-key change and recycle the brain so the running sidecar
/// picks up the new environment now instead of waiting for the next app start.
/// A failed write or settings record leaves the stored key and the epoch as
/// they were.
fn commit_key(
    store: &dyn SecretStore,
    raw: &str,
    record: impl FnOnce(bool) -> Result<(), String>,
) -> Result<bool, String> {
    let previous = store.get()?;
    let set = write_key(store, raw)?;
    if let Err(error) = record(set) {
        roll_back(store, &previous);
        return Err(error);
    }
    crate::supervisor::request_brain_restart();
    Ok(set)
}

/// The clear half of [`commit_key`]: delete the entry, record the flag, then
/// recycle the brain without a restart from the user. A failed record keeps
/// the old key in the store.
fn commit_clear(
    store: &dyn SecretStore,
    record: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let previous = store.get()?;
    delete_key(store)?;
    if let Err(error) = record() {
        roll_back(store, &previous);
        return Err(error);
    }
    crate::supervisor::request_brain_restart();
    Ok(())
}

/// Saves the key the user typed and records that one is set, so the row reads
/// "stored in Keychain" on the next launch without touching the secret.
#[tauri::command]
pub fn search_save_key(app: tauri::AppHandle, key: String) -> Result<bool, String> {
    let store = KeychainStore::new()?;
    // The flag is written inside the profile write lock (`settings::update`), so
    // any other settings write that lands while the key is being stored is
    // kept, not overwritten by a snapshot read before it (PR #124).
    commit_key(&store, &key, |set| {
        crate::settings::update(&app, |current| current.search_key_set = set).map(|_| ())
    })
}

#[tauri::command]
pub fn search_clear_key(app: tauri::AppHandle) -> Result<bool, String> {
    let store = KeychainStore::new()?;
    commit_clear(&store, || {
        crate::settings::update(&app, |current| current.search_key_set = false).map(|_| ())
    })?;
    Ok(false)
}

/// Whether a search key is on file. Reads the Keychain, not the settings flag,
/// so a key deleted outside the app is reported honestly.
#[tauri::command]
pub fn search_key_set() -> bool {
    stored_search_key().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Keychain's real entry cannot be written by a test — on macOS it is
    /// the user's login keychain and an unsigned test binary can prompt for it.
    /// The round trip is proven through the store interface the Keychain entry
    /// implements, and the entry itself is proven distinct from the model key.
    #[derive(Default)]
    struct MemoryStore {
        value: std::cell::RefCell<Option<String>>,
    }

    impl SecretStore for MemoryStore {
        fn get(&self) -> Result<Option<String>, String> {
            Ok(self.value.borrow().clone())
        }

        fn set(&self, value: &str) -> Result<(), String> {
            *self.value.borrow_mut() = Some(value.to_string());
            Ok(())
        }

        fn delete(&self) -> Result<(), String> {
            *self.value.borrow_mut() = None;
            Ok(())
        }
    }

    #[test]
    fn search_key_round_trips_through_the_keychain() {
        let store = MemoryStore::default();

        // Nothing saved yet: the brain is spawned with no search credential.
        assert_eq!(read_key(&store), None);
        assert!(env_for_key(read_key(&store)).is_empty());

        // A saved key is trimmed and read straight back out of the store.
        assert!(write_key(&store, "  BSA-test-key \n").unwrap());
        assert_eq!(read_key(&store).as_deref(), Some("BSA-test-key"));

        // And it reaches the brain as BRAVE_API_KEY — the name
        // `WebSearchTool` already reads, so no sidecar change is needed.
        assert_eq!(
            env_for_key(read_key(&store)),
            vec![(ENV_SEARCH_KEY.to_string(), "BSA-test-key".to_string())]
        );

        // Saving an empty field clears the entry instead of storing "".
        assert!(!write_key(&store, "   ").unwrap());
        assert_eq!(read_key(&store), None);

        // Clear is idempotent: a second clear is not an error.
        delete_key(&store).unwrap();
        delete_key(&store).unwrap();
        assert_eq!(read_key(&store), None);

        // The search key is a second Keychain entry, never the model key's.
        assert_ne!(KEYCHAIN_USER_SEARCH, crate::llm::keychain_user());
    }

    /// Saving or clearing the key in Settings must recycle the brain so the
    /// running sidecar picks up BRAVE_API_KEY without an app restart. A failed
    /// settings record leaves the brain alone. Written before the commit
    /// helper existed, so the old tree failed to compile this test.
    #[test]
    fn saving_or_clearing_a_search_key_recycles_the_brain() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let store = MemoryStore::default();
        let before = crate::supervisor::brain_epoch();
        let set = commit_key(&store, "  BSA-live ", |recorded| {
            assert!(recorded);
            Ok(())
        })
        .unwrap();
        assert!(set);
        assert_eq!(read_key(&store).as_deref(), Some("BSA-live"));
        assert!(
            crate::supervisor::brain_epoch() > before,
            "saving a key must request a brain recycle"
        );

        let before_failure = crate::supervisor::brain_epoch();
        assert_eq!(
            commit_key(&store, "BSA-other", |_| Err("settings write failed".to_string())),
            Err("settings write failed".to_string())
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before_failure,
            "a failed settings record must not recycle the brain"
        );
        assert_eq!(
            read_key(&store).as_deref(),
            Some("BSA-live"),
            "a failed settings record must roll the stored key back"
        );

        let before_clear_failure = crate::supervisor::brain_epoch();
        assert_eq!(
            commit_clear(&store, || Err("settings write failed".to_string())),
            Err("settings write failed".to_string())
        );
        assert_eq!(crate::supervisor::brain_epoch(), before_clear_failure);
        assert_eq!(
            read_key(&store).as_deref(),
            Some("BSA-live"),
            "a failed clear record must keep the stored key"
        );

        let empty = MemoryStore::default();
        assert_eq!(
            commit_key(&empty, "BSA-new", |_| Err("settings write failed".to_string())),
            Err("settings write failed".to_string())
        );
        assert_eq!(
            read_key(&empty),
            None,
            "a failed first save must not leave a key behind"
        );

        let before_clear = crate::supervisor::brain_epoch();
        commit_clear(&store, || Ok(())).unwrap();
        assert_eq!(read_key(&store), None);
        assert!(
            crate::supervisor::brain_epoch() > before_clear,
            "clearing a key must request a brain recycle"
        );
    }
}
