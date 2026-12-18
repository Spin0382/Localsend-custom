//! Persistence, mirroring the Flutter app's shared preferences.
//!
//! Everything lives in `desktop.json` in the LocalSend config directory, written
//! write-then-rename so a crash cannot truncate it. The device identity is the
//! same `identity.pem` the CLI uses, so both frontends show up as one device.

use anyhow::Context;
use localsend::crypto::cert::fingerprint_from_cert_der;
use localsend::http::dto_v2::RegisterDtoV2;
use localsend::http::server::TlsConfig;
use localsend::http::state::ClientInfo;
use localsend::model::discovery::{DeviceType, PROTOCOL_VERSION_V2, ProtocolType};
use localsend::multicast::MulticastDevice;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Single-user desktop app: no locale switcher, English strings.
// ---------------------------------------------------------------------------

pub const APP_VERSION: &str = "1.19.1";
pub const DEFAULT_PORT: u16 = 53317;
pub const DEFAULT_MULTICAST_GROUP: &str = "224.0.0.167";

const ADJECTIVES: &[&str] = &[
    "Awful",
    "Bespectacled",
    "Cool",
    "Curious",
    "Long",
    "Nervous",
    "Odd",
    "Polite",
    "Short",
    "Ugly",
    "Wild",
];
const FRUITS: &[&str] = &[
    "Ackee",
    "Broccoli",
    "Carrot",
    "Eggplant",
    "Grapefruit",
    "Grapes",
    "Jalapeño",
    "Kiwi",
    "Kohlrabi",
    "Lettuce",
    "Lime",
    "Mango",
    "Mushroom",
    "Nectarine",
    "Onion",
    "Peach",
    "Pineapple",
    "Potato",
    "Raspberry",
    "Tomato",
];

/// `generateRandomAlias()` of the app: one adjective and one fruit, hostname
/// free.
pub fn random_alias() -> String {
    let mut seed: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (std::process::id() as u64) << 32;
    let mut next = || {
        // xorshift64*, good enough for a device name
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        seed.wrapping_mul(0x2545F4914F6CDD1D)
    };
    let adjective = ADJECTIVES[(next() % ADJECTIVES.len() as u64) as usize];
    let fruit = FRUITS[(next() % FRUITS.len() as u64) as usize];
    format!("{adjective} {fruit}")
}

// ---------------------------------------------------------------------------
// Settings enums (stored as the app's `ls_*` values).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    System,
    Localsend,
    Oled,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendMode {
    Single,
    Multiple,
}

/// `QuickSaveMode` of the app: `paired` is the default, so favorites are
/// accepted without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuickSaveMode {
    Off,
    On,
    Paired,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub alias: Option<String>,
    pub theme: ThemeMode,
    pub color_mode: ColorMode,
    pub custom_color: u32,
    pub always_on_top: bool,
    pub animations: bool,
    pub quick_save: QuickSaveMode,
    pub pin: Option<String>,
    pub destination: Option<PathBuf>,
    pub auto_finish: bool,
    pub save_to_history: bool,
    pub create_checksums: bool,
    pub verify_checksums: bool,
    pub encryption: bool,
    pub send_mode: SendMode,
    pub port: u16,
    pub multicast_group: Option<String>,
    pub advanced_settings: bool,
    /// Advertised device type/model when set (advanced settings).
    pub device_type: Option<String>,
    pub device_model: Option<String>,
    /// Discovery probe timeout in milliseconds (advanced settings).
    pub discovery_timeout_ms: u64,
    /// Interface address patterns for discovery (advanced settings).
    pub network_whitelist: Vec<String>,
    pub network_blacklist: Vec<String>,
    /// Web-share downloads are accepted without asking.
    pub share_via_link_auto_accept: bool,
    pub favorites: Vec<Favorite>,
    pub history: Vec<HistoryEntry>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            alias: None,
            theme: ThemeMode::System,
            color_mode: ColorMode::System,
            custom_color: 0x009688,
            always_on_top: false,
            animations: true,
            quick_save: QuickSaveMode::Paired,
            pin: None,
            destination: None,
            auto_finish: false,
            save_to_history: true,
            create_checksums: false,
            verify_checksums: true,
            encryption: true,
            send_mode: SendMode::Single,
            port: DEFAULT_PORT,
            multicast_group: None,
            advanced_settings: false,
            device_type: None,
            device_model: None,
            discovery_timeout_ms: 500,
            network_whitelist: Vec::new(),
            network_blacklist: Vec::new(),
            share_via_link_auto_accept: false,
            favorites: Vec::new(),
            history: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Favorite {
    pub fingerprint: String,
    pub alias: String,
    pub ip: Option<String>,
    pub port: u16,
    pub https: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub file_name: String,
    pub file_type: String,
    pub path: String,
    pub file_size: u64,
    pub sender_alias: String,
    pub timestamp: u64,
}

/// The persisted file as a whole.
#[derive(Clone, Serialize, Deserialize, Default)]
struct Store {
    settings: Settings,
    /// Paired favorite fingerprints: their transfers are accepted without asking.
    paired: Vec<String>,
}

#[derive(Clone)]
pub struct Storage {
    dir: PathBuf,
    store: Store,

    /// ACEF… of the certificate in `identity.pem`.
    pub fingerprint: String,
    cert_pem: String,
    key_pem: String,
}

impl Storage {
    pub fn load() -> anyhow::Result<Self> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("Could not create {}", dir.display()))?;
        let store = match std::fs::read_to_string(dir.join("desktop.json")) {
            Ok(text) => serde_json::from_str::<Store>(&text)
                .context("Invalid desktop.json; delete it to reset the settings")?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Store::default(),
            Err(err) => return Err(err).context("Could not read desktop.json"),
        };
        let (cert_pem, key_pem, fingerprint) = load_or_generate_identity(&dir)?;
        let mut storage = Self {
            dir,
            store,
            fingerprint,
            cert_pem,
            key_pem,
        };
        // A missing alias is generated once and persisted, so the device
        // keeps the same name across restarts.
        if storage.store.settings.alias.is_none() {
            storage.store.settings.alias = Some(random_alias());
            storage.save();
        }
        Ok(storage)
    }

    pub fn settings(&self) -> &Settings {
        &self.store.settings
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.store.settings
    }

    pub fn is_paired(&self, fingerprint: &str) -> bool {
        self.store
            .paired
            .iter()
            .any(|paired| paired.eq_ignore_ascii_case(fingerprint))
    }

    pub fn add_paired(&mut self, fingerprint: &str) {
        if self.is_paired(fingerprint) {
            return;
        }
        self.store.paired.push(fingerprint.to_uppercase());
        self.save();
    }

    pub fn remove_paired(&mut self, fingerprint: &str) {
        self.store
            .paired
            .retain(|paired| !paired.eq_ignore_ascii_case(fingerprint));
        self.save();
    }

    pub fn pin_cert(&self) -> TlsConfig {
        TlsConfig {
            cert: self.cert_pem.clone(),
            private_key: self.key_pem.clone(),
        }
    }

    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    pub fn key_pem(&self) -> &str {
        &self.key_pem
    }

    /// Appends a finished receive to the history, newest first.
    pub fn push_history(&mut self, entries: Vec<HistoryEntry>) {
        let mut history = entries;
        history.extend(std::mem::take(&mut self.store.settings.history));
        history.truncate(1000);
        self.store.settings.history = history;
        self.save();
    }

    pub fn add_favorite(&mut self, favorite: Favorite) {
        self.store
            .settings
            .favorites
            .retain(|f| !f.fingerprint.eq_ignore_ascii_case(&favorite.fingerprint));
        self.store.settings.favorites.push(favorite);
        self.save();
    }

    pub fn remove_favorite(&mut self, fingerprint: &str) {
        self.store
            .settings
            .favorites
            .retain(|f| !f.fingerprint.eq_ignore_ascii_case(fingerprint));
        self.save();
    }

    pub fn is_favorite(&self, fingerprint: &str) -> bool {
        self.store
            .settings
            .favorites
            .iter()
            .any(|f| f.fingerprint.eq_ignore_ascii_case(fingerprint))
    }

    pub fn remove_history_entry(&mut self, index: usize) {
        if index < self.store.settings.history.len() {
            self.store.settings.history.remove(index);
            self.save();
        }
    }

    pub fn clear_history(&mut self) {
        self.store.settings.history.clear();
        self.save();
    }

    pub fn alias(&self) -> String {
        // Generated and persisted by `load`/`fallback`; never invented here.
        self.store.settings.alias.clone().unwrap_or_default()
    }

    pub fn device_type(&self) -> Option<DeviceType> {
        let named = self.store.settings.device_type.as_deref();
        Some(match named {
            Some("Mobile") => DeviceType::Mobile,
            Some("Web") => DeviceType::Web,
            Some("Headless") => DeviceType::Headless,
            Some("Server") => DeviceType::Server,
            _ => DeviceType::Desktop,
        })
    }

    /// The advertised model: the setting when set, else the OS name.
    pub fn device_model(&self) -> Option<String> {
        self.store
            .settings
            .device_model
            .clone()
            .filter(|model| !model.trim().is_empty())
            .or_else(|| Some(std::env::consts::OS.to_string()))
    }

    pub fn register_dto(&self) -> RegisterDtoV2 {
        RegisterDtoV2 {
            alias: self.alias(),
            version: PROTOCOL_VERSION_V2.to_string(),
            device_model: self.device_model(),
            device_type: self.device_type(),
            fingerprint: self.fingerprint.clone(),
            port: self.store.settings.port,
            protocol: self.protocol(),
            download: false,
        }
    }

    pub fn protocol(&self) -> ProtocolType {
        if self.store.settings.encryption {
            ProtocolType::Https
        } else {
            ProtocolType::Http
        }
    }

    pub fn multicast_device(&self) -> MulticastDevice {
        let register = self.register_dto();
        MulticastDevice {
            alias: register.alias,
            version: register.version,
            device_model: register.device_model,
            device_type: register.device_type,
            fingerprint: register.fingerprint,
            port: register.port,
            protocol: register.protocol,
            download: register.download,
        }
    }

    pub fn client_info(&self) -> ClientInfo {
        let register = self.register_dto();
        ClientInfo {
            alias: register.alias,
            version: register.version,
            device_model: register.device_model,
            device_type: register.device_type,
            token: register.fingerprint,
        }
    }

    pub fn destination(&self) -> PathBuf {
        self.store
            .settings
            .destination
            .clone()
            .or_else(dirs::download_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn save(&self) {
        // The fallback storage has no directory: it must not write into a
        // shared temp path.
        if self.dir.as_os_str().is_empty() {
            return;
        }
        let path = self.dir.join("desktop.json");
        let temp = path.with_extension("json.tmp");
        if let Ok(text) = serde_json::to_string_pretty(&self.store)
            && std::fs::write(&temp, text).is_ok()
        {
            let _ = std::fs::rename(&temp, &path);
        }
    }
}

/// `$XDG_CONFIG_HOME/localsend-desktop`, or `~/.config/localsend-desktop`.
/// A process-lifetime identity for the case where the config directory cannot be
/// read: the app still runs and can transfer, it just cannot reload settings.
pub fn fallback() -> Storage {
    let cert = localsend::crypto::cert::generate_self_signed().expect("RSA key generation");
    let mut storage = Storage {
        dir: PathBuf::new(),
        store: Store::default(),
        fingerprint: cert.fingerprint,
        cert_pem: cert.certificate_pem,
        key_pem: cert.private_key_pem,
    };
    storage.store.settings.alias = Some(random_alias());
    storage
}

impl Storage {
    /// The TLS identity for the HTTP server.
    pub fn pinned(&self) -> TlsConfig {
        self.pin_cert()
    }

    /// The identity discovery uses to answer register requests.
    pub fn identity(&self) -> localsend::discovery::DeviceIdentity {
        localsend::discovery::DeviceIdentity {
            cert_pem: self.cert_pem.clone(),
            private_key_pem: self.key_pem.clone(),
        }
    }
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| dirs::home_dir().map(|home| home.join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("localsend-desktop")
}

/// Reads `identity.pem` or generates it (owner-only permissions, it holds the
/// private key). Same file the CLI uses, so both frontends are one device.
fn load_or_generate_identity(dir: &Path) -> anyhow::Result<(String, String, String)> {
    let path = dir.join("identity.pem");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let blocks = pem::parse_many(&text).context("Invalid identity.pem")?;
            let cert = blocks
                .iter()
                .find(|block| block.tag() == "CERTIFICATE")
                .context("identity.pem has no CERTIFICATE")?;
            let key = blocks
                .iter()
                .find(|block| block.tag().ends_with("PRIVATE KEY"))
                .context("identity.pem has no PRIVATE KEY")?;
            Ok((
                pem::encode(cert),
                pem::encode(key),
                fingerprint_from_cert_der(cert.contents()),
            ))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let cert = localsend::crypto::cert::generate_self_signed()?;
            let contents = format!("{}{}", cert.certificate_pem, cert.private_key_pem);
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path)?;
                file.write_all(contents.as_bytes())?;
            }
            #[cfg(not(unix))]
            std::fs::write(&path, contents)?;
            Ok((cert.certificate_pem, cert.private_key_pem, cert.fingerprint))
        }
        Err(err) => Err(err).context("Could not read identity.pem"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_alias_is_two_words() {
        let alias = random_alias();
        assert_eq!(alias.split(' ').count(), 2, "{alias}");
    }

    #[test]
    fn store_round_trips() {
        let mut store = Store::default();
        store.settings.alias = Some("Test".into());
        store.settings.favorites.push(Favorite {
            fingerprint: "AB".into(),
            alias: "Peer".into(),
            ip: None,
            port: DEFAULT_PORT,
            https: true,
        });
        let text = serde_json::to_string(&store).unwrap();
        let back: Store = serde_json::from_str(&text).unwrap();
        assert_eq!(back.settings.alias.as_deref(), Some("Test"));
        assert_eq!(back.settings.favorites.len(), 1);
        assert_eq!(back.settings.port, DEFAULT_PORT);
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    fn temp_storage() -> Storage {
        Storage {
            dir: std::env::temp_dir().join(format!(
                "localsend-desktop-storage-{}",
                uuid::Uuid::new_v4()
            )),
            store: Store::default(),
            fingerprint: "TEST".into(),
            cert_pem: String::new(),
            key_pem: String::new(),
        }
    }

    #[test]
    fn pairing_is_case_insensitive_and_removable() {
        let mut storage = temp_storage();
        assert!(!storage.is_paired("ab:cd"));
        storage.add_paired("ab:cd");
        assert!(storage.is_paired("AB:CD"));
        storage.remove_paired("Ab:Cd");
        assert!(!storage.is_paired("ab:cd"));
    }

    #[test]
    fn storage_round_trips_through_disk() {
        let mut storage = temp_storage();
        std::fs::create_dir_all(&storage.dir).unwrap();
        storage.store.settings.alias = Some("Disk Test".into());
        storage.store.settings.create_checksums = true;
        storage.add_paired("deadbeef");
        storage.save();
        let text = std::fs::read_to_string(storage.dir.join("desktop.json")).unwrap();
        let store: Store = serde_json::from_str(&text).unwrap();
        assert_eq!(store.settings.alias.as_deref(), Some("Disk Test"));
        assert!(store.settings.create_checksums);
        assert_eq!(store.paired, vec!["DEADBEEF".to_string()]);
        let _ = std::fs::remove_dir_all(storage.dir);
    }

    #[test]
    fn fallback_never_writes_into_the_temp_directory() {
        let storage = fallback();
        assert!(storage.dir.as_os_str().is_empty());
        // save() is a no-op for the in-memory fallback.
        storage.save();
        assert!(!std::path::Path::new("desktop.json").exists());
    }

    #[test]
    fn defaults_match_the_flutter_app() {
        let settings = Settings::default();
        assert_eq!(settings.port, DEFAULT_PORT);
        assert!(settings.encryption);
        assert!(settings.verify_checksums);
        assert!(!settings.create_checksums);
        assert_eq!(settings.quick_save, QuickSaveMode::Paired);
    }
}
