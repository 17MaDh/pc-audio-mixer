//! Settings and paired devices, kept in one JSON file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

pub const DEFAULT_PORT: u16 = 47800;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Lets a tablet recognise this PC after its address changes.
    pub server_id: String,
    pub port: u16,
    #[serde(default)]
    pub paired: Vec<PairedClient>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedClient {
    pub name: String,
    /// The token itself is known only to the tablet.
    pub token_hash: String,
}

pub struct ConfigStore {
    path: PathBuf,
    /// True when there was no config file, so this is the first run.
    pub is_new: bool,
    config: Mutex<Config>,
    /// Bumped whenever devices are forgotten, so open connections re-check.
    revocations: watch::Sender<u64>,
}

impl ConfigStore {
    pub fn load(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join("config.json");
        let existing = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(config) => Some(config),
                Err(error) => {
                    // Keep the damaged file: someone may want to repair it.
                    tracing::error!(%error, "config.json is damaged, starting fresh");
                    fs::rename(&path, dir.join("config.damaged.json"))?;
                    None
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let is_new = existing.is_none();
        let config = existing.unwrap_or_else(|| Config {
            server_id: hex(&rand::random::<[u8; 8]>()),
            port: DEFAULT_PORT,
            paired: Vec::new(),
        });
        let store = Self { path, is_new, config: Mutex::new(config), revocations: watch::Sender::new(0) };
        if is_new {
            store.save(&store.lock())?;
        }
        Ok(store)
    }

    pub fn server_id(&self) -> String {
        self.lock().server_id.clone()
    }

    pub fn port(&self) -> u16 {
        self.lock().port
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn paired_count(&self) -> usize {
        self.lock().paired.len()
    }

    /// Remembers a new device and returns the token it must present.
    pub fn add_client(&self, name: &str) -> io::Result<String> {
        let token = hex(&rand::random::<[u8; 32]>());
        let mut config = self.lock();
        let mut updated = config.clone();
        updated.paired.push(PairedClient { name: name.to_owned(), token_hash: token_hash(&token) });
        self.save(&updated)?;
        *config = updated;
        Ok(token)
    }

    pub fn is_paired(&self, token_hash: &str) -> bool {
        self.lock().paired.iter().any(|client| client.token_hash == token_hash)
    }

    /// Unpairs every device and disconnects those that are connected.
    pub fn forget_clients(&self) -> io::Result<()> {
        let mut config = self.lock();
        let mut updated = config.clone();
        updated.paired.clear();
        self.save(&updated)?;
        *config = updated;
        drop(config);
        self.revocations.send_modify(|count| *count += 1);
        Ok(())
    }

    pub fn revocations(&self) -> watch::Receiver<u64> {
        self.revocations.subscribe()
    }

    /// Writes a new file and swaps it in, so a crash cannot leave half a file.
    fn save(&self, config: &Config) -> io::Result<()> {
        let temporary = self.path.with_extension("json.new");
        fs::write(&temporary, serde_json::to_vec_pretty(config)?)?;
        fs::rename(&temporary, &self.path)
    }

    fn lock(&self) -> MutexGuard<'_, Config> {
        // The config is replaced whole, so a panic elsewhere cannot corrupt it.
        self.config.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub fn token_hash(token: &str) -> String {
    hex(&Sha256::digest(token))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("pc-audio-mixer-test-{}", hex(&rand::random::<[u8; 8]>()))))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn paired_devices_survive_a_restart() {
        let dir = TempDir::new();
        let store = ConfigStore::load(&dir.0).unwrap();
        assert!(store.is_new);
        let token = store.add_client("Tablet").unwrap();

        let reloaded = ConfigStore::load(&dir.0).unwrap();
        assert!(!reloaded.is_new);
        assert_eq!(reloaded.server_id(), store.server_id());
        assert!(reloaded.is_paired(&token_hash(&token)));
        assert!(!reloaded.is_paired(&token_hash("something else")));
    }

    #[test]
    fn the_token_is_never_written_to_disk() {
        let dir = TempDir::new();
        let token = ConfigStore::load(&dir.0).unwrap().add_client("Tablet").unwrap();
        assert!(!fs::read_to_string(dir.0.join("config.json")).unwrap().contains(&token));
    }

    #[test]
    fn forgetting_devices_is_saved_and_announced() {
        let dir = TempDir::new();
        let store = ConfigStore::load(&dir.0).unwrap();
        let token = store.add_client("Tablet").unwrap();
        let revocations = store.revocations();
        store.forget_clients().unwrap();
        assert!(revocations.has_changed().unwrap());
        assert!(!ConfigStore::load(&dir.0).unwrap().is_paired(&token_hash(&token)));
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = TempDir::new();
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(dir.0.join("config.json"), "{ nope").unwrap();
        assert!(ConfigStore::load(&dir.0).unwrap().is_new);
        assert_eq!(fs::read_to_string(dir.0.join("config.damaged.json")).unwrap(), "{ nope");
    }
}
