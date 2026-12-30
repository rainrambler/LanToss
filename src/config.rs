//! Persistent configuration, identity and trust storage.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::model::{DEFAULT_API_PORT, DEFAULT_UI_PORT, DeviceInfo, valid_device_type};
use crate::util::normalize_alias;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub alias: String,
    pub device_type: String,
    pub port: u16,
    pub ui_port: u16,
    pub download_dir: PathBuf,
    pub auto_accept_trusted: bool,
    pub open_folder_on_complete: bool,
    pub discovery: bool,
    /// UI language: `en`, `es`, `de`, `fr`, `it` or `zh`.
    #[serde(default = "default_language")]
    pub language: String,
}

/// English is the default UI language for fresh installs (docs/I18N.md); the
/// user picks a language in the settings dialog, and the choice persists.
/// Per-locale auto-detection only applies to the Android JNI surface and
/// terminal output, via `Lang::from_os_locale`.
fn default_language() -> String {
    "en".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        let alias = hostname::get()
            .ok()
            .and_then(|h| h.into_string().ok())
            .map(|h| normalize_alias(&h))
            .unwrap_or_else(|| "LanToss Device".to_string());
        let download_base = {
            #[cfg(target_os = "macos")]
            {
                crate::macos::download_dir().or_else(dirs::download_dir)
            }
            #[cfg(not(target_os = "macos"))]
            {
                dirs::download_dir()
            }
        };
        let download_dir = download_base
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("LanToss");
        Self {
            alias,
            device_type: "desktop".to_string(),
            port: DEFAULT_API_PORT,
            ui_port: DEFAULT_UI_PORT,
            download_dir,
            auto_accept_trusted: false,
            open_folder_on_complete: false,
            discovery: true,
            language: default_language(),
        }
    }
}

impl Settings {
    pub fn validate(mut self) -> Self {
        self.alias = normalize_alias(&self.alias);
        if !valid_device_type(&self.device_type) {
            self.device_type = "desktop".to_string();
        }
        if self.port == 0 {
            self.port = DEFAULT_API_PORT;
        }
        if self.ui_port == 0 {
            self.ui_port = DEFAULT_UI_PORT;
        }
        self.language = crate::i18n::Lang::from_code(&self.language)
            .code()
            .to_string();
        if self.download_dir.as_os_str().is_empty() {
            self.download_dir = std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("LanToss");
        }
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedEntry {
    pub alias: String,
    pub added_at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedStore {
    #[serde(default)]
    pub peers: BTreeMap<String, TrustedEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPeer {
    pub info: DeviceInfo,
    pub ip: String,
    /// Older files only contained manually added peers, so default to true.
    #[serde(default = "default_true")]
    pub manual: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPeers {
    #[serde(default)]
    pub peers: Vec<SavedPeer>,
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub root: PathBuf,
    pub cert_pem: PathBuf,
    pub key_pem: PathBuf,
    pub settings: PathBuf,
    pub identity: PathBuf,
    pub trusted: PathBuf,
    pub history: PathBuf,
    pub peers: PathBuf,
    pub download_dir_bookmark: PathBuf,
}

impl AppPaths {
    pub fn discover(override_dir: Option<PathBuf>) -> Result<Self> {
        let explicit =
            override_dir.or_else(|| std::env::var_os("LANTOSS_CONFIG_DIR").map(PathBuf::from));
        if let Some(root) = explicit {
            prepare_root(&root).with_context(|| {
                format!("无法使用配置目录 {}，请换一个可写目录", root.display())
            })?;
            return Ok(Self::at(root));
        }

        // Managed machines and security suites can deny writes to the roaming
        // config folder. Try a chain of sensible locations instead of giving up
        // after one fallback (the old fallback was the current directory, which
        // is usually the read-only install folder when launched from Explorer).
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = dirs::config_dir() {
            push_unique(&mut candidates, dir.join("LanToss"));
        }
        if let Some(dir) = dirs::data_local_dir() {
            push_unique(&mut candidates, dir.join("LanToss"));
        }
        if let Some(dir) = dirs::home_dir() {
            push_unique(&mut candidates, dir.join(".lantoss"));
        }
        push_unique(&mut candidates, std::env::temp_dir().join("lantoss"));
        push_unique(
            &mut candidates,
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(".lantoss"),
        );

        let primary = candidates
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from(".lantoss"));
        let mut failures = Vec::new();
        let mut chosen = None;
        for root in candidates {
            match prepare_root(&root) {
                Ok(()) => {
                    chosen = Some(root);
                    break;
                }
                // `{:#}` keeps the OS error (e.g. "拒绝访问 (os error 5)") that
                // callers previously lost when the context was displayed.
                Err(err) => failures.push(format!("  {}: {err:#}", root.display())),
            }
        }

        let Some(root) = chosen else {
            bail!(
                "默认配置目录及其备用目录均不可用：\n{}\n请用 --config-dir 指定可写目录，或设置 LANTOSS_CONFIG_DIR",
                failures.join("\n")
            );
        };

        if root != primary {
            tracing::warn!("默认配置目录不可用，本次改用 {}", root.display());
            for failure in &failures {
                tracing::warn!("{failure}");
            }
            migrate_config(&primary, &root);
        }
        Ok(Self::at(root))
    }

    fn at(root: PathBuf) -> Self {
        Self {
            cert_pem: root.join("identity.crt.pem"),
            key_pem: root.join("identity.key.pem"),
            settings: root.join("settings.json"),
            identity: root.join("identity.json"),
            trusted: root.join("trusted.json"),
            history: root.join("history.json"),
            peers: root.join("peers.json"),
            download_dir_bookmark: root.join("download_dir.bookmark"),
            root,
        }
    }

    pub fn load_settings(&self) -> Result<Settings> {
        let mut settings = read_json::<Settings>(&self.settings)
            .unwrap_or_default()
            .validate();
        // A user-selected save folder loses its Powerbox extension across
        // launches inside the App Sandbox unless we resolve the bookmark.
        #[cfg(target_os = "macos")]
        if crate::macos::is_sandboxed()
            && let Ok(bookmark) = fs::read(&self.download_dir_bookmark)
            && let Some(path) = crate::macos::resolve_security_scoped_bookmark(&bookmark)
        {
            settings.download_dir = path;
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        write_json_atomic(&self.settings, settings)?;
        #[cfg(target_os = "macos")]
        if crate::macos::is_sandboxed() {
            match crate::macos::create_security_scoped_bookmark(&settings.download_dir) {
                Some(bookmark) => {
                    let _ = fs::write(&self.download_dir_bookmark, bookmark);
                }
                None => {
                    let _ = fs::remove_file(&self.download_dir_bookmark);
                }
            }
        }
        Ok(())
    }

    /// Settings for a mobile shell (Android JNI or iOS C ABI).
    ///
    /// The persisted file owns user preferences (`auto_accept_trusted`,
    /// `open_folder_on_complete`, alias), while the fields the native shell must
    /// control — ports, save directory, discovery — are forced to what the shell
    /// passes in. Building `Settings` from scratch here used to reset
    /// `auto_accept_trusted` to `false` on every app start, so a device the user
    /// had trusted still had to confirm each transfer.
    ///
    /// `default_alias` (the device model) is only used when no settings file
    /// exists yet or the saved alias is blank. `default_device_type` is owned by
    /// the shell on every start (`phone` / `tablet` on iOS).
    pub fn load_mobile_settings(
        &self,
        default_alias: &str,
        default_device_type: Option<&str>,
        download_dir: PathBuf,
        port: u16,
        ui_port: u16,
    ) -> Result<Settings> {
        let first_run = !self.settings.exists();
        let mut settings = self.load_settings()?;
        if first_run || settings.alias.trim().is_empty() {
            settings.alias = normalize_alias(default_alias);
        }
        if let Some(device_type) = default_device_type
            && valid_device_type(device_type)
        {
            settings.device_type = device_type.to_string();
        }
        settings.port = port;
        settings.ui_port = ui_port;
        settings.download_dir = download_dir;
        settings.discovery = true;
        Ok(settings.validate())
    }

    /// Settings for the Android shell.
    pub fn load_android_settings(
        &self,
        default_alias: &str,
        download_dir: PathBuf,
        port: u16,
        ui_port: u16,
    ) -> Result<Settings> {
        self.load_mobile_settings(default_alias, None, download_dir, port, ui_port)
    }

    pub fn load_identity(&self) -> Result<Identity> {
        if let Some(identity) = read_json::<Identity>(&self.identity)
            && uuid::Uuid::parse_str(&identity.id).is_ok()
        {
            return Ok(identity);
        }
        let identity = Identity::default();
        write_json_atomic(&self.identity, &identity)?;
        Ok(identity)
    }

    pub fn load_trusted(&self) -> TrustedStore {
        read_json(&self.trusted).unwrap_or_default()
    }

    pub fn save_trusted(&self, trusted: &TrustedStore) -> Result<()> {
        write_json_atomic(&self.trusted, trusted)
    }

    pub fn load_saved_peers(&self) -> SavedPeers {
        read_json(&self.peers).unwrap_or_default()
    }

    pub fn save_saved_peers(&self, peers: &SavedPeers) -> Result<()> {
        write_json_atomic(&self.peers, peers)
    }
}

fn push_unique(candidates: &mut Vec<PathBuf>, path: PathBuf) {
    if !candidates.contains(&path) {
        candidates.push(path);
    }
}

/// Keep the device identity and history when we have to fall back to another
/// config directory. The original directory is usually still readable (only
/// writes are denied), so copying the files avoids generating a new device
/// fingerprint and silently dropping trusted peers.
fn migrate_config(from: &Path, to: &Path) {
    const FILES: &[&str] = &[
        "settings.json",
        "identity.json",
        "identity.crt.pem",
        "identity.key.pem",
        "trusted.json",
        "history.json",
        "peers.json",
    ];
    for name in FILES {
        let source = from.join(name);
        let target = to.join(name);
        if target.exists() {
            continue;
        }
        match fs::copy(&source, &target) {
            Ok(_) => tracing::info!("已从 {} 迁移 {}", source.display(), name),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => tracing::warn!("迁移 {} 失败：{err}", source.display()),
        }
    }
}

fn prepare_root(root: &Path) -> Result<()> {
    fs::create_dir_all(root).with_context(|| format!("无法创建配置目录 {}", root.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));
    }

    // Creating the directory is not enough: an existing directory can be
    // read-only, or a sandbox can deny writes to it. Probe with a tiny file so
    // the caller can fall back before certificate/settings writes fail.
    let probe = root.join(format!(
        ".lantoss-write-probe-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .with_context(|| {
            format!(
                "配置目录不可写 {}（探测文件 {}）",
                root.display(),
                probe.display()
            )
        })?;
    drop(file);
    let _ = fs::remove_file(&probe);
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let data = fs::read(path).ok()?;
    serde_json::from_slice(&data).ok()
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("无法创建目录 {}", parent.display()))?;
    }
    let data = serde_json::to_vec_pretty(value)?;
    let tmp = path.with_extension(format!(
        "{}.{}.tmp",
        path.extension().and_then(|s| s.to_str()).unwrap_or("json"),
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp, data).with_context(|| format!("无法写入 {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("无法替换 {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> (tempfile::TempDir, AppPaths) {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = AppPaths::discover(Some(temp.path().join("config"))).expect("paths");
        (temp, paths)
    }

    #[test]
    fn android_settings_keep_persisted_preferences() {
        let (_temp, paths) = temp_paths();
        let saved = Settings {
            alias: "客厅电视".to_string(),
            auto_accept_trusted: true,
            open_folder_on_complete: true,
            ..Default::default()
        };
        paths.save_settings(&saved).expect("save settings");

        let settings = paths
            .load_android_settings("Pixel 9", PathBuf::from("/sdcard/LanToss"), 53317, 53318)
            .expect("android settings");

        // The regression: restarting the app must not silently disable auto-accept.
        assert!(settings.auto_accept_trusted, "自动接收开关必须跨重启保留");
        assert!(settings.open_folder_on_complete);
        assert_eq!(settings.alias, "客厅电视", "用户改过的别名不应被机型覆盖");
        assert_eq!(settings.port, 53317);
        assert_eq!(settings.ui_port, 53318);
        assert_eq!(settings.download_dir, PathBuf::from("/sdcard/LanToss"));
        assert!(settings.discovery);
    }

    #[test]
    fn language_setting_round_trips_and_rejects_unknown_values() {
        let (_temp, paths) = temp_paths();
        let saved = Settings {
            language: "fr".to_string(),
            ..Default::default()
        };
        paths.save_settings(&saved).expect("save settings");
        assert_eq!(paths.load_settings().expect("settings").language, "fr");

        let invalid = Settings {
            language: "xx".to_string(),
            ..Default::default()
        };
        paths.save_settings(&invalid).expect("save settings");
        assert_eq!(paths.load_settings().expect("settings").language, "en");
    }

    #[test]
    fn android_settings_first_run_uses_device_model() {
        let (_temp, paths) = temp_paths();
        let settings = paths
            .load_android_settings("Pixel 9", PathBuf::from("/sdcard/LanToss"), 53317, 53318)
            .expect("android settings");
        assert_eq!(settings.alias, "Pixel 9");
        assert!(!settings.auto_accept_trusted);
        assert!(settings.discovery);
    }

    #[test]
    fn mobile_settings_apply_shell_device_type() {
        let (_temp, paths) = temp_paths();
        let settings = paths
            .load_mobile_settings(
                "iPad",
                Some("tablet"),
                PathBuf::from("/tmp/LanToss"),
                53317,
                53318,
            )
            .expect("mobile settings");
        assert_eq!(settings.alias, "iPad");
        assert_eq!(settings.device_type, "tablet");

        let saved = Settings {
            alias: "My iPad".to_string(),
            device_type: "desktop".to_string(),
            ..Default::default()
        };
        paths.save_settings(&saved).expect("save settings");
        let settings = paths
            .load_mobile_settings(
                "iPad",
                Some("tablet"),
                PathBuf::from("/tmp/LanToss"),
                53317,
                53318,
            )
            .expect("mobile settings");
        assert_eq!(settings.alias, "My iPad", "用户改过的别名不应被机型覆盖");
        assert_eq!(settings.device_type, "tablet");
    }
}
