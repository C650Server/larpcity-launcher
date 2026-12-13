//! Everything that is not UI: config, GitHub releases, installing versions
//! (fresh or copy-and-update), Proton detection and environment handling.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Primary regular LARP release source.
pub const DEFAULT_REPO: &str = "https://github.com/larpcity/larp";
/// Fallback regular LARP release source used when GitHub is unavailable.
pub const BACKUP_REPO: &str = "https://git.larpcity.xyz/larpcity/larp";
/// Primary LARP Neo release source.
pub const DEFAULT_NEO_REPO: &str = "https://github.com/larpcity/larpcity-neo";
/// Fallback LARP Neo release source used when GitHub is unavailable.
pub const BACKUP_NEO_REPO: &str = "https://git.larpcity.xyz/larpcity/larpcity-neo";
pub const LAUNCHER_REPO: &str = "C650Server/larpcity-launcher";
pub const GAME_EXE_NAME: &str = "game_scarlett_master.exe";

#[derive(Clone, Debug, Default)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
}

pub fn platform_label() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else {
        "Linux"
    }
}

pub fn runtime_dir_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

pub fn run_script_name() -> &'static str {
    if cfg!(windows) {
        "run.bat"
    } else {
        "run.sh"
    }
}

pub fn setup_script_name() -> &'static str {
    if cfg!(windows) {
        "setup.bat"
    } else {
        "setup.sh"
    }
}

/// Build arguments for running a Windows batch script. The script and its
/// arguments stay as separate raw Windows arguments so Rust can apply the
/// correct process-level quoting. Embedding quotes inside the `/C` argument
/// makes `cmd.exe` receive literal `\"` characters.
pub fn windows_script_command(script: &Path, args: &[String]) -> Vec<String> {
    let script = normalize_windows_path(script.to_path_buf());
    let mut command = vec![
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()),
        "/D".into(),
        "/S".into(),
        "/C".into(),
        "call".into(),
        script.to_string_lossy().into_owned(),
    ];
    command.extend(args.iter().cloned());
    command
}

/// Removes the Windows verbatim path prefix returned by some versions of
/// `canonicalize` (for example `\\?\F:\Larp\Larp`). Batch files and the LARP
/// launcher expect ordinary DOS paths, so keep the prefix out of persisted
/// metadata and process arguments.
pub fn normalize_windows_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let value = path.to_string_lossy();
        if let Some(rest) = value.strip_prefix("\\\\?\\UNC\\") {
            return PathBuf::from(format!("\\\\{rest}"));
        }
        if let Some(rest) = value.strip_prefix("\\\\?\\") {
            return PathBuf::from(rest);
        }
        if let Some(rest) = value.strip_prefix("\\?\\") {
            return PathBuf::from(rest);
        }
    }
    path
}

pub fn detect_gpu() -> GpuInfo {
    #[cfg(windows)]
    {
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "(Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join '; '"])
            .output();
        let name = output
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .replace('\r', "")
                    .replace('\n', "; ")
            })
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        let vendor = if lower.contains("nvidia") {
            "nvidia"
        } else if lower.contains("amd") || lower.contains("radeon") {
            "amd"
        } else if lower.contains("intel") || lower.contains("arc") {
            "intel"
        } else {
            "generic"
        };
        return GpuInfo {
            name: if name.is_empty() {
                "Unknown GPU".into()
            } else {
                name
            },
            vendor: vendor.into(),
        };
    }
    #[cfg(not(windows))]
    {
        let output = std::process::Command::new("sh")
            .args([
                "-c",
                "lspci 2>/dev/null | grep -Ei 'vga|3d|display' | head -1",
            ])
            .output();
        let name = output
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        let vendor = if lower.contains("nvidia") {
            "nvidia"
        } else if lower.contains("amd") || lower.contains("radeon") {
            "amd"
        } else if lower.contains("intel") || lower.contains("arc") {
            "intel"
        } else {
            "generic"
        };
        GpuInfo {
            name: if name.is_empty() {
                "Unknown GPU".into()
            } else {
                name
            },
            vendor: vendor.into(),
        }
    }
}

// ------------------------------------------------------------------ paths

pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

#[cfg(not(windows))]
fn xdg(var: &str, fallback: &[&str]) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() && Path::new(&v).is_absolute() => PathBuf::from(v),
        _ => fallback.iter().fold(home(), |p, s| p.join(s)),
    }
}

pub fn config_home() -> PathBuf {
    #[cfg(windows)]
    {
        return std::env::var_os("APPDATA")
            .filter(|value| Path::new(value).is_absolute())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join("AppData").join("Roaming"));
    }
    #[cfg(not(windows))]
    {
        xdg("XDG_CONFIG_HOME", &[".config"])
    }
}
pub fn data_home() -> PathBuf {
    #[cfg(windows)]
    {
        return std::env::var_os("LOCALAPPDATA")
            .filter(|value| Path::new(value).is_absolute())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join("AppData").join("Local"));
    }
    #[cfg(not(windows))]
    {
        xdg("XDG_DATA_HOME", &[".local", "share"])
    }
}
pub fn config_file() -> PathBuf {
    config_home().join("larp-launcher").join("config.json")
}
pub fn versions_dir() -> PathBuf {
    data_home().join("larp-launcher").join("versions")
}

/// Resolve the user-selected parent folder for installed versions. An empty
/// setting keeps the launcher in its platform-native default location.
pub fn versions_storage_root(setting: &str) -> PathBuf {
    let path = PathBuf::from(setting.trim());
    if !setting.trim().is_empty() && path.is_absolute() {
        path
    } else {
        versions_dir()
    }
}

pub fn versions_dir_for_setting(setting: &str, neo: bool) -> PathBuf {
    versions_storage_root(setting).join(if neo { "neo" } else { "regular" })
}

pub fn versions_dir_for(neo: bool) -> PathBuf {
    versions_dir().join(if neo { "neo" } else { "regular" })
}
pub fn cache_dir() -> PathBuf {
    #[cfg(windows)]
    {
        data_home().join("larp-launcher").join("cache")
    }
    #[cfg(not(windows))]
    {
        xdg("XDG_CACHE_HOME", &[".cache"]).join("larp-launcher")
    }
}

/// Shared progress/configuration directory for the optional achievements DLL.
/// It intentionally does not live inside a version folder, so regular LARP
/// versions all use one achievement pool.
pub fn achievements_dir() -> PathBuf {
    data_home().join("larp-launcher").join("achievements")
}

pub fn achievements_progress_path() -> PathBuf {
    achievements_dir().join("progress.txt")
}
pub fn releases_cache() -> PathBuf {
    cache_dir().join("releases.json")
}
pub fn run_log() -> PathBuf {
    cache_dir().join("last-run.log")
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn write_json<T: Serialize>(path: &Path, data: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!("{name}.tmp"));
    fs::write(
        &tmp,
        serde_json::to_vec_pretty(data).map_err(io::Error::other)?,
    )?;
    fs::rename(&tmp, path)
}

/// Older Windows launcher builds incorrectly used the Linux-style
/// `%USERPROFILE%\\.local\\share` and `%USERPROFILE%\\.config` folders.
/// Move those folders to the native Windows locations when possible. If a
/// move is not possible, version discovery still checks the legacy location.
#[cfg(windows)]
fn migrate_windows_legacy_paths() {
    let old_data = home().join(".local").join("share").join("larp-launcher");
    let new_data = data_home().join("larp-launcher");
    if old_data.is_dir() && !new_data.exists() {
        if let Some(parent) = new_data.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&old_data, &new_data);
    }

    let old_config = home().join(".config").join("larp-launcher");
    let new_config = config_home().join("larp-launcher");
    if old_config.is_dir() && !new_config.exists() {
        if let Some(parent) = new_config.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(old_config, new_config);
    }
}

// ------------------------------------------------------------------ config

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub repo: String,
    pub game_path: String,
    pub console: String,
    /// Empty means "automatic": larp picks Proton itself.
    pub proton_path: String,
    pub extra_env: String,
    pub show_test_builds: bool,
    pub selected_version: String,
    pub minimize_on_play: bool,
    pub mfg_enabled: bool,
    pub mfg_dll_path: String,
    pub streamline_enabled: bool,
    pub optiscaler_enabled: bool,
    /// Enables Proton's FSR4 upgrade path on Linux.
    pub fsr4_enabled: bool,
    /// Enables the optional NVIDIA DLSS runtime entry in the Runtimes page.
    pub dlss_enabled: bool,
    /// Enables the optional Intel XeSS runtime entry in the Runtimes page.
    pub xess_enabled: bool,
    /// Enables the optional AMD FidelityFX runtime entry in the Runtimes page.
    pub fidelityfx_enabled: bool,
    /// Enables the optional DittoSR game integration entry in the Runtimes page.
    pub dittosr_enabled: bool,
    /// Uses the Proton-provided DXVK translation layer when available.
    pub dxvk_enabled: bool,
    /// Uses the Proton-provided VKD3D-Proton translation layer when available.
    pub vkd3d_enabled: bool,
    /// Enables MangoHud through the Linux launch environment.
    pub mangohud_enabled: bool,
    /// Enables vkBasalt through the Linux launch environment.
    pub vkbasalt_enabled: bool,
    pub neo_enabled: bool,
    /// Optional parent folder for installed versions. Empty uses the default
    /// platform data folder; channel subfolders are added automatically.
    pub versions_path: String,
    pub neo_repo: String,
    pub log_level: String,
    pub log_to_file: bool,
    /// Selects the optional modern dashboard UI. `false` is the classic layout.
    pub modern_ui: bool,
    /// Used once to migrate configurations created before the style selector
    /// existed. Those versions normalized this field to `true`, so their first
    /// launch with the selector starts in the current classic layout.
    pub ui_style_migrated: bool,
    /// First-run setup has been acknowledged by the user.
    pub setup_completed: bool,
    /// Third-party DLL integrations are always opt-in and disabled by default.
    pub third_party_integrations: bool,
    /// Loads DLL/ASI files from the selected LARP version's mods folder.
    pub mods_enabled: bool,
    /// Version whose mods folder is managed by the Mods page.
    pub mods_version: String,
    /// Enables the bundled achievements DLL and shared progress pool for regular
    /// LARP builds. The integration works with native Windows and Linux/Proton
    /// regular builds; Neo remains unsupported.
    pub achievements_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            repo: DEFAULT_REPO.into(),
            game_path: String::new(),
            console: "series-x".into(),
            proton_path: String::new(),
            extra_env: String::new(),
            show_test_builds: false,
            selected_version: String::new(),
            minimize_on_play: false,
            mfg_enabled: false,
            mfg_dll_path: String::new(),
            streamline_enabled: false,
            optiscaler_enabled: false,
            fsr4_enabled: false,
            dlss_enabled: false,
            xess_enabled: false,
            fidelityfx_enabled: false,
            dittosr_enabled: false,
            dxvk_enabled: true,
            vkd3d_enabled: true,
            mangohud_enabled: false,
            vkbasalt_enabled: false,
            neo_enabled: false,
            versions_path: String::new(),
            neo_repo: DEFAULT_NEO_REPO.into(),
            log_level: "info".into(),
            log_to_file: true,
            modern_ui: false,
            ui_style_migrated: false,
            setup_completed: false,
            third_party_integrations: false,
            mods_enabled: false,
            mods_version: String::new(),
            achievements_enabled: true,
        }
    }
}

pub fn load_config() -> Config {
    #[cfg(windows)]
    migrate_windows_legacy_paths();
    let mut cfg: Config = fs::read_to_string(config_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.console != "series-s" {
        cfg.console = "series-x".into();
    }
    if cfg.repo.trim().is_empty()
        || matches!(
            cfg.repo.trim().trim_end_matches('/'),
            "larpcity/larp"
                | "https://github.com/larpcity/larp"
                | "https://github.com/larpcity/larp.git"
                | "https://git.gtahub.st/gamingwithhomie69/larpcity"
                | "https://git.larpcity.xyz/larpcity/larp"
        )
    {
        cfg.repo = DEFAULT_REPO.into();
    }
    if cfg.neo_repo.trim().is_empty()
        || matches!(
            cfg.neo_repo.trim().trim_end_matches('/'),
            "larpcity/larpcity-neo"
                | "https://github.com/larpcity/larpcity-neo"
                | "https://github.com/larpcity/larpcity-neo.git"
                | "https://git.gtahub.st/gamingwithhomie69/larpcity-neo-full"
                | "https://git.larpcity.xyz/larpcity/larpcity-neo"
        )
    {
        cfg.neo_repo = DEFAULT_NEO_REPO.into();
    }
    if !matches!(cfg.log_level.as_str(), "quiet" | "info" | "debug") {
        cfg.log_level = "info".into();
    }
    // Older builds forced this field to `true` and did not expose a selector.
    // Migrate those configs to the current classic layout once; later changes
    // made by the user are preserved normally.
    if !cfg.ui_style_migrated {
        cfg.modern_ui = false;
        cfg.ui_style_migrated = true;
    }
    if cfg!(windows) {
        cfg.proton_path.clear();
    } else {
        cfg.neo_enabled = false;
    }
    cfg
}

pub fn save_config(cfg: &Config) -> io::Result<()> {
    write_json(&config_file(), cfg)
}

pub fn saves_dir_for(root: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        return root.join("data").join("7952987A").join("saves");
    }
    #[cfg(not(windows))]
    {
        let mut larp_home = data_home().join("larp");
        let env_file = config_home().join("larp").join("linux.env");
        if let Ok(text) = fs::read_to_string(env_file) {
            let (vars, _) = parse_env(&text);
            if let Some((_, value)) = vars.iter().find(|(key, value)| {
                (key == "LARP_HOME" || key == "LARP_LINUX_DATA") && Path::new(value).is_absolute()
            }) {
                larp_home = PathBuf::from(value);
            }
        }
        let _ = root;
        larp_home.join("data").join("7952987A").join("saves")
    }
}

/// User-provided LARP plugins live beside the selected build's launcher.
pub fn mods_dir_for(root: &Path) -> PathBuf {
    root.join("mods")
}

#[derive(Clone)]
pub struct ModFile {
    pub path: PathBuf,
    pub name: String,
    pub enabled: bool,
}

/// Return direct DLL/ASI plugins from a build's mods folder. Disabled plugins
/// stay in that folder with a `.disabled` suffix, so they can be toggled back
/// on without losing their original filename. Nested folders are left alone.
pub fn list_mod_files(root: &Path) -> Vec<ModFile> {
    let Ok(entries) = fs::read_dir(mods_dir_for(root)) else {
        return Vec::new();
    };
    let mut files = entries
        .flatten()
        .map(|entry| entry.path())
        .filter_map(|path| {
            if !path.is_file() {
                return None;
            }
            let enabled = path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi")
            });
            let disabled = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("disabled"));
            let name = if enabled {
                path.file_name()?.to_string_lossy().into_owned()
            } else if disabled {
                let stem = path.file_stem()?;
                let stem_path = Path::new(stem);
                if !stem_path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi")
                }) {
                    return None;
                }
                stem.to_string_lossy().into_owned()
            } else {
                return None;
            };
            Some(ModFile {
                path,
                name,
                enabled,
            })
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|mod_file| mod_file.name.to_ascii_lowercase());
    files
}

pub fn export_saves(source: &Path, archive_path: &Path) -> io::Result<usize> {
    if !source.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Save folder does not exist: {}", source.display()),
        ));
    }
    if let Some(parent) = archive_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = File::create(archive_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    fn add_dir(
        base: &Path,
        dir: &Path,
        zip: &mut zip::ZipWriter<File>,
        options: zip::write::SimpleFileOptions,
        count: &mut usize,
    ) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .map_err(io::Error::other)?
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                add_dir(base, &path, zip, options, count)?;
            } else if path.is_file() {
                zip.start_file(rel, options).map_err(io::Error::other)?;
                let mut input = File::open(path)?;
                io::copy(&mut input, zip)?;
                *count += 1;
            }
        }
        Ok(())
    }
    let mut count = 0;
    add_dir(source, source, &mut zip, options, &mut count)?;
    zip.finish().map_err(io::Error::other)?;
    Ok(count)
}

pub fn import_saves(archive_path: &Path, destination: &Path) -> Result<usize, String> {
    let file = File::open(archive_path).map_err(|e| format!("Could not open save archive: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Invalid save archive: {e}"))?;
    let mut count = 0;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Could not read save archive: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            return Err("The save archive contains an unsafe path.".into());
        };
        if entry.is_dir() {
            fs::create_dir_all(destination.join(rel)).map_err(|e| e.to_string())?;
            continue;
        }
        let target = destination.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut output = File::create(target).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut output).map_err(|e| e.to_string())?;
        count += 1;
    }
    Ok(count)
}

#[derive(Clone, Debug)]
pub struct SaveSnapshot {
    pub path: PathBuf,
    pub created: u64,
    pub size: u64,
    pub files: usize,
}

pub fn save_snapshots_dir(channel: &str, version: &str) -> PathBuf {
    data_home()
        .join("larp-launcher")
        .join("save-snapshots")
        .join(if channel == "neo" { "neo" } else { "regular" })
        .join(safe_dir_name(version))
}

fn snapshot_timestamp_name(secs: u64) -> String {
    if secs == 0 {
        return "unknown-time".into();
    }
    let timestamp = fmt_timestamp(secs);
    format!(
        "{}_{}-{:02}",
        &timestamp[0..10],
        timestamp[11..16].replace(':', "-"),
        secs % 60
    )
}

/// Store a complete, dated save snapshot. This is used automatically before
/// imports/restores and can also be started manually from the Save Manager.
pub fn snapshot_saves(
    source: &Path,
    channel: &str,
    version: &str,
    label: &str,
) -> Result<SaveSnapshot, String> {
    if !source.is_dir() {
        return Err(format!("Save folder does not exist: {}", source.display()));
    }
    let created = now_secs();
    let dir = save_snapshots_dir(channel, version);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = format!(
        "{}-{}",
        safe_dir_name(label),
        snapshot_timestamp_name(created)
    );
    let mut path = dir.join(format!("{base}.zip"));
    let mut duplicate = 2;
    while path.exists() {
        path = dir.join(format!("{base}-{duplicate}.zip"));
        duplicate += 1;
    }
    let files = export_saves(source, &path).map_err(|e| e.to_string())?;
    let size = path.metadata().map(|m| m.len()).unwrap_or(0);
    Ok(SaveSnapshot {
        path,
        created,
        size,
        files,
    })
}

pub fn list_save_snapshots(channel: &str, version: &str) -> Vec<SaveSnapshot> {
    let dir = save_snapshots_dir(channel, version);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut snapshots = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                && path.is_file())
            .then(|| {
                let metadata = entry.metadata().ok();
                let created = metadata
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                SaveSnapshot {
                    size: metadata.map(|m| m.len()).unwrap_or(0),
                    path,
                    created,
                    files: 0,
                }
            })
        })
        .collect::<Vec<_>>();
    snapshots.sort_by(|a, b| b.created.cmp(&a.created).then(b.path.cmp(&a.path)));
    snapshots
}

/// Replace the current save folder with a snapshot. The caller creates a
/// safety snapshot first; this function validates the archive before touching
/// the destination.
pub fn restore_saves(archive_path: &Path, destination: &Path) -> Result<usize, String> {
    let temp = std::env::temp_dir().join(format!(
        "larp-save-restore-{}-{}",
        now_secs(),
        std::process::id()
    ));
    let result = (|| -> Result<usize, String> {
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        let count = import_saves(archive_path, &temp)?;
        fs::create_dir_all(destination).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(destination)
            .map_err(|e| e.to_string())?
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                fs::remove_dir_all(path).map_err(|e| e.to_string())?;
            } else {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        let cancel = AtomicBool::new(false);
        let noop = |_: &str, _: u64, _: u64| {};
        let mut done = 0;
        copy_tree(
            &temp,
            destination,
            &mut done,
            dir_size(&temp),
            &noop,
            &cancel,
        )
        .map_err(|e| match e {
            InstallError::Cancelled => "Restore cancelled.".into(),
            InstallError::Failed(s) => s,
        })?;
        Ok(count)
    })();
    let _ = fs::remove_dir_all(&temp);
    result
}

// ------------------------------------------------------------------ formatting

pub fn fmt_size(n: u64) -> String {
    const KB: u64 = 1 << 10;
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    if n >= GB {
        format!("{:.1} GB", n as f64 / GB as f64)
    } else if n >= MB {
        format!("{:.0} MB", n as f64 / MB as f64)
    } else if n >= KB {
        format!("{:.0} KB", n as f64 / KB as f64)
    } else {
        format!("{n} B")
    }
}

/// "2026-12-07T17:31:00Z" -> "07 Dec 2026"
pub fn fmt_date(iso: &str) -> String {
    const M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let b = iso.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
        if let Ok(m) = iso[5..7].parse::<usize>() {
            if (1..=12).contains(&m) {
                return format!("{} {} {}", &iso[8..10], M[m - 1], &iso[0..4]);
            }
        }
    }
    iso.chars().take(10).collect()
}

pub fn fmt_timestamp(secs: u64) -> String {
    if secs == 0 {
        return "never".into();
    }
    let days = (secs / 86_400) as i64;
    let seconds = secs % 86_400;
    // Civil date conversion from a Unix day count; this avoids a platform-
    // specific date library while keeping the UI identical on Linux/Windows.
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        seconds / 3600,
        (seconds / 60) % 60
    )
}

pub fn safe_dir_name(tag: &str) -> String {
    let s: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() {
        "version".into()
    } else {
        s
    }
}

// ------------------------------------------------------------------ releases

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub checksum_url: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub published: String,
    pub body: String,
    pub url: String,
    pub full: Asset,
    /// The small "update over an existing folder" zip, when the release has one.
    pub update: Option<Asset>,
    pub neo: bool,
}

fn parse_asset_with_checksum(a: &serde_json::Value, checksum_url: Option<String>) -> Asset {
    let digest = a["digest"].as_str().unwrap_or("").to_ascii_lowercase();
    Asset {
        name: a["name"].as_str().unwrap_or("").to_string(),
        url: a["browser_download_url"]
            .as_str()
            .or_else(|| a["download_url"].as_str())
            .unwrap_or("")
            .to_string(),
        size: a["size"].as_u64().unwrap_or(0),
        sha256: digest.strip_prefix("sha256:").unwrap_or("").to_string(),
        checksum_url: checksum_url.unwrap_or_default(),
    }
}

fn parse_asset(a: &serde_json::Value) -> Asset {
    parse_asset_with_checksum(a, None)
}

fn sidecar_url(name: &str, assets: &[serde_json::Value]) -> Option<String> {
    let name = name.to_ascii_lowercase();
    let wanted = [
        format!("{name}.sha256"),
        format!("{name}.sha256sum"),
        format!("{name}.sha256.txt"),
    ];
    assets.iter().find_map(|asset| {
        let candidate = asset["name"].as_str()?.to_ascii_lowercase();
        if wanted.iter().any(|w| w == &candidate) {
            asset["browser_download_url"]
                .as_str()
                .or_else(|| asset["download_url"].as_str())
                .map(str::to_owned)
        } else {
            None
        }
    })
}

fn asset_is_windows(name: &str) -> bool {
    !name.contains("linux")
        && (name.contains("windows") || name.contains("win32") || name.contains("-win"))
}

fn asset_is_linux(name: &str) -> bool {
    name.contains("linux") && !name.contains("windows") && !name.contains("win32")
}

fn parse_release(r: &serde_json::Value, neo: bool) -> Option<Release> {
    if r["draft"].as_bool().unwrap_or(false) {
        return None;
    }
    let tag = r["tag_name"].as_str()?.to_string();
    let mut full = None;
    let mut update = None;
    let gpu = detect_gpu().vendor;
    let assets = r["assets"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    for a in assets {
        let name = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        let platform_match = if neo {
            cfg!(windows) && asset_is_windows(&name)
        } else if cfg!(windows) {
            asset_is_windows(&name)
        } else {
            asset_is_linux(&name)
        };
        if !platform_match {
            continue;
        }
        let asset_gpu = if name.contains("nvidia") {
            Some("nvidia")
        } else if name.contains("amd") || name.contains("radeon") {
            Some("amd")
        } else if name.contains("intel") || name.contains("arc") {
            Some("intel")
        } else {
            None
        };
        let gpu_match = if cfg!(windows) {
            // The regular unlabelled Windows package is the NVIDIA build.
            // AMD and Intel Arc must have an explicit vendor-labelled asset.
            asset_gpu == Some(gpu.as_str()) || (asset_gpu.is_none() && gpu == "nvidia")
        } else {
            asset_gpu.is_none() || asset_gpu == Some(gpu.as_str())
        };
        if !gpu_match {
            continue;
        }
        let asset = parse_asset_with_checksum(a, sidecar_url(&name, assets));
        if asset.url.is_empty() {
            continue;
        }
        if (name.ends_with("-full.zip") || (neo && name.ends_with(".zip"))) && full.is_none() {
            full = Some(asset);
        } else if name.ends_with("-update.zip") && update.is_none() {
            update = Some(asset);
        }
    }
    let name = r["name"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tag.clone());
    Some(Release {
        full: full?,
        update,
        name,
        tag,
        prerelease: r["prerelease"].as_bool().unwrap_or(false),
        published: r["published_at"]
            .as_str()
            .or(r["created_at"].as_str())
            .unwrap_or("")
            .to_string(),
        body: r["body"].as_str().unwrap_or("").to_string(),
        url: r["html_url"].as_str().unwrap_or("").to_string(),
        neo,
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(&format!("larp-launcher/{APP_VERSION}"))
        .build()
}

fn http_error(e: ureq::Error, what: &str) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            if code == 403 || code == 429 {
                let reset = resp
                    .header("X-RateLimit-Reset")
                    .and_then(|v| v.parse::<u64>().ok());
                let wait = reset
                    .map(|r| {
                        format!(
                            " Try again in about {} minutes.",
                            r.saturating_sub(now_secs()) / 60 + 1
                        )
                    })
                    .unwrap_or_default();
                format!("GitHub's hourly request limit was reached.{wait} Set GITHUB_TOKEN to raise the limit.")
            } else if code == 404 {
                format!("{what} was not found on GitHub.")
            } else {
                format!("GitHub answered with HTTP {code}.")
            }
        }
        ureq::Error::Transport(t) => format!("Could not reach GitHub ({t})."),
    }
}

/// Returns the release sources in priority order. The built-in sources use the
/// original GitHub repositories first and the current release server second.
/// A custom repository entered by the user is used on its own.
pub fn release_sources(repo: &str, neo: bool) -> Vec<String> {
    let primary = if neo { DEFAULT_NEO_REPO } else { DEFAULT_REPO };
    let backup = if neo { BACKUP_NEO_REPO } else { BACKUP_REPO };
    let configured = repo.trim().trim_end_matches('/');
    let managed = configured.is_empty()
        || if neo {
            matches!(
                configured,
                "larpcity/larpcity-neo"
                    | "https://github.com/larpcity/larpcity-neo"
                    | "https://github.com/larpcity/larpcity-neo.git"
                    | "https://git.gtahub.st/gamingwithhomie69/larpcity-neo-full"
                    | "https://git.larpcity.xyz/larpcity/larpcity-neo"
            )
        } else {
            matches!(
                configured,
                "larpcity/larp"
                    | "https://github.com/larpcity/larp"
                    | "https://github.com/larpcity/larp.git"
                    | "https://git.gtahub.st/gamingwithhomie69/larpcity"
                    | "https://git.larpcity.xyz/larpcity/larp"
            )
        };
    if managed {
        vec![primary.into(), backup.into()]
    } else {
        vec![configured.to_owned()]
    }
}

/// Fetch releases from the primary source and automatically try the backup
/// source when the primary is unreachable or returns an error.
pub fn fetch_releases_with_fallback(
    repo: &str,
    neo: bool,
) -> Result<(Vec<Release>, String), String> {
    let sources = release_sources(repo, neo);
    let mut errors = Vec::new();
    for source in &sources {
        match fetch_releases(source) {
            Ok(releases) => return Ok((releases, source.clone())),
            Err(error) => errors.push(format!("{source}: {error}")),
        }
    }
    Err(format!(
        "Could not load releases from the configured sources:\n{}",
        errors.join("\n")
    ))
}

pub fn fetch_releases(repo: &str) -> Result<Vec<Release>, String> {
    let repo = repo.trim().trim_end_matches('/');
    let (api_base, repo_path, html_base) = if let Some(rest) = repo.strip_prefix("https://") {
        let (host, path) = rest
            .split_once('/')
            .ok_or_else(|| format!("Invalid repository URL: {repo}"))?;
        let path = path
            .trim_matches('/')
            .trim_end_matches("/releases")
            .trim_end_matches(".git")
            .trim_matches('/');
        if host.is_empty() || path.split('/').filter(|p| !p.is_empty()).count() != 2 {
            return Err(format!("Invalid repository URL: {repo}"));
        }
        if host.eq_ignore_ascii_case("github.com") {
            (
                "https://api.github.com".to_string(),
                path.to_string(),
                "https://github.com".to_string(),
            )
        } else {
            (
                format!("https://{host}/api/v1"),
                path.to_string(),
                format!("https://{host}"),
            )
        }
    } else if let Some(rest) = repo.strip_prefix("http://") {
        let (host, path) = rest
            .split_once('/')
            .ok_or_else(|| format!("Invalid repository URL: {repo}"))?;
        let path = path
            .trim_matches('/')
            .trim_end_matches("/releases")
            .trim_end_matches(".git")
            .trim_matches('/');
        if host.is_empty() || path.split('/').filter(|p| !p.is_empty()).count() != 2 {
            return Err(format!("Invalid repository URL: {repo}"));
        }
        (
            format!("http://{host}/api/v1"),
            path.trim_matches('/').to_string(),
            format!("http://{host}"),
        )
    } else {
        let valid = repo.split('/').count() == 2
            && repo.split('/').all(|p| {
                !p.is_empty()
                    && p.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
            });
        if !valid {
            return Err(format!(
                "“{repo}” must be an owner/repository name or repository URL."
            ));
        }
        (
            "https://api.github.com".to_string(),
            repo.to_string(),
            "https://github.com".to_string(),
        )
    };
    let agent = agent();
    let mut raw: Vec<serde_json::Value> = Vec::new();
    for page in 1..=10 {
        let url = if api_base == "https://api.github.com" {
            format!("{api_base}/repos/{repo_path}/releases?per_page=100&page={page}")
        } else {
            format!("{api_base}/repos/{repo_path}/releases?page={page}&limit=100")
        };
        let mut req = agent.get(&url).set("Accept", "application/json");
        if api_base == "https://api.github.com" {
            req = req.set("X-GitHub-Api-Version", "2022-11-28");
        }
        if let Ok(t) = std::env::var("GITHUB_TOKEN") {
            if !t.trim().is_empty() {
                req = req.set("Authorization", &format!("Bearer {}", t.trim()));
            }
        }
        let resp = req
            .call()
            .map_err(|e| http_error(e, &format!("Repository {repo}")))?;
        let data: serde_json::Value = resp
            .into_json()
            .map_err(|e| format!("Could not read the release list ({e})."))?;
        let arr = data
            .as_array()
            .ok_or("The repository server sent an unexpected answer.")?;
        raw.extend(arr.iter().cloned());
        if arr.len() < 100 {
            break;
        }
    }
    let neo = repo_path.ends_with("/larpcity-neo") || repo_path.ends_with("/larpcity-neo-full");
    let mut rels: Vec<Release> = raw.iter().filter_map(|r| parse_release(r, neo)).collect();
    for rel in &mut rels {
        if rel.url.is_empty() {
            rel.url = format!("{html_base}/{repo_path}/releases/tag/{}", rel.tag);
        }
    }
    rels.sort_by(|a, b| b.published.cmp(&a.published));
    Ok(rels)
}

#[derive(Serialize, Deserialize)]
pub struct ReleaseCache {
    pub repo: String,
    pub fetched: u64,
    pub releases: Vec<Release>,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub gpu: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct LauncherUpdate {
    pub version: String,
    pub release_url: String,
    pub asset: Asset,
}

/// Installs the currently running Linux launcher into the user's local bin
/// directory so it can be started as `larp-launcher` from the desktop or shell.
pub fn install_launcher_to_local_bin() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        return Err("Installing the launcher to ~/.local/bin is only available on Linux.".into());
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;

        let current =
            std::env::current_exe().map_err(|e| format!("Could not locate the launcher: {e}"))?;
        let bin_dir = home().join(".local").join("bin");
        fs::create_dir_all(&bin_dir)
            .map_err(|e| format!("Could not create {}: {e}", bin_dir.display()))?;
        let destination = bin_dir.join("larp-launcher");
        let temporary = bin_dir.join(format!(".larp-launcher-{}.tmp", std::process::id()));

        fs::copy(&current, &temporary).map_err(|e| {
            format!(
                "Could not copy the launcher to {}: {e}",
                temporary.display()
            )
        })?;
        if let Err(error) = fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Could not make the launcher executable: {error}"));
        }
        if let Err(error) = fs::rename(&temporary, &destination) {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "Could not install the launcher to {}: {error}",
                destination.display()
            ));
        }
        Ok(destination)
    }
}

fn version_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let version = version
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let mut parts = version.split('.');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn launcher_asset_matches(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let platform = if cfg!(windows) {
        name.contains("windows") || name.contains("win32") || name.contains("-win")
    } else {
        name.contains("linux")
    };
    platform && name.contains("larp-launcher") && name.ends_with(".zip")
}

fn github_auth(req: ureq::Request) -> ureq::Request {
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        if !token.trim().is_empty() {
            return req.set("Authorization", &format!("Bearer {}", token.trim()));
        }
    }
    req
}

/// Checks the public launcher repository for a newer stable release.
pub fn fetch_launcher_update() -> Result<Option<LauncherUpdate>, String> {
    let url = format!("https://api.github.com/repos/{LAUNCHER_REPO}/releases/latest");
    let req = github_auth(
        agent()
            .get(&url)
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28"),
    );
    let response = req
        .call()
        .map_err(|e| http_error(e, "The launcher update release"))?;
    let release: serde_json::Value = response
        .into_json()
        .map_err(|e| format!("Could not read the launcher update information ({e})."))?;
    let tag = release["tag_name"]
        .as_str()
        .ok_or("The launcher release did not contain a tag.")?
        .to_string();
    let version = tag.trim_start_matches('v').to_string();
    let latest = version_tuple(&version).ok_or("The launcher release has an invalid version.")?;
    let current =
        version_tuple(APP_VERSION).ok_or("The installed launcher has an invalid version.")?;
    if latest <= current {
        return Ok(None);
    }

    let asset = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|asset| {
            asset["name"]
                .as_str()
                .map(launcher_asset_matches)
                .unwrap_or(false)
        })
        .map(parse_asset)
        .find(|asset| !asset.url.is_empty())
        .ok_or_else(|| {
            format!(
                "Release {tag} has no {} launcher archive.",
                platform_label()
            )
        })?;

    Ok(Some(LauncherUpdate {
        version,
        release_url: release["html_url"].as_str().unwrap_or("").to_string(),
        asset,
    }))
}

fn launcher_zip_binary(zip_path: &Path, destination: &Path) -> Result<(), String> {
    let wanted = if cfg!(windows) {
        "larp-launcher.exe"
    } else {
        "larp-launcher"
    };
    let mut zip = zip::ZipArchive::new(File::open(zip_path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("The launcher update is not a valid ZIP archive ({e})."))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|e| format!("Could not read the launcher update ({e})."))?;
        if !entry.is_file() {
            continue;
        }
        let Some(path) = entry.enclosed_name() else {
            return Err("The launcher update contains an unsafe path.".into());
        };
        if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
        {
            let mut output = File::create(destination).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut output).map_err(|e| e.to_string())?;
            return Ok(());
        }
    }
    Err(format!("The launcher update does not contain {wanted}."))
}

#[cfg(not(windows))]
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

/// Downloads and stages a launcher update, then starts a helper that replaces
/// the running executable after this process exits and launches the new one.
pub fn install_launcher_update(update: &LauncherUpdate) -> Result<(), String> {
    let current =
        std::env::current_exe().map_err(|e| format!("Could not locate the launcher: {e}"))?;
    let stage = std::env::temp_dir().join(format!(
        "larp-launcher-update-{}-{}",
        safe_dir_name(&update.version),
        now_secs()
    ));
    fs::create_dir_all(&stage).map_err(|e| format!("Could not create the update folder: {e}"))?;
    let archive = stage.join("launcher.zip");
    let cancel = AtomicBool::new(false);
    match download(&update.asset, &archive, &|_, _, _| {}, &cancel) {
        Ok(()) => {}
        Err(InstallError::Cancelled) => return Err("Launcher update cancelled.".into()),
        Err(InstallError::Failed(e)) => return Err(e),
    }

    let new_binary = stage.join(if cfg!(windows) {
        "larp-launcher.exe"
    } else {
        "larp-launcher"
    });
    launcher_zip_binary(&archive, &new_binary)?;

    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Stdio;
        fs::set_permissions(&new_binary, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Could not prepare the new launcher: {e}"))?;
        let script = stage.join("update.sh");
        let body = format!(
            "#!/bin/sh\nold={}\nnew={}\npid={}\nwhile kill -0 \"$pid\" 2>/dev/null; do sleep 1; done\ntmp=\"$old.new\"\ncp \"$new\" \"$tmp\" && chmod 755 \"$tmp\" && mv -f \"$tmp\" \"$old\"\nexec \"$old\"\n",
            shell_quote(&current),
            shell_quote(&new_binary),
            std::process::id()
        );
        fs::write(&script, body)
            .map_err(|e| format!("Could not prepare the update helper: {e}"))?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Could not prepare the update helper: {e}"))?;
        Command::new("sh")
            .arg(&script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start the update helper: {e}"))?;
    }

    #[cfg(windows)]
    {
        let script = stage.join("update.cmd");
        let body = format!(
            "@echo off\r\nsetlocal\r\nset \"OLD={}\"\r\nset \"NEW={}\"\r\nset \"PID={}\"\r\n:wait\r\ntasklist /FI \"PID eq %PID%\" | findstr /C:\" %PID% \" >nul\r\nif not errorlevel 1 (\r\n  timeout /t 1 /nobreak >nul\r\n  goto wait\r\n)\r\ncopy /y \"%NEW%\" \"%OLD%\" >nul\r\nif errorlevel 1 (\r\n  start \"\" \"%OLD%\"\r\n  del \"%~f0\" >nul 2>nul\r\n  exit /b 1\r\n)\r\nstart \"\" \"%OLD%\"\r\ndel \"%NEW%\" >nul 2>nul\r\ndel \"%~f0\" >nul 2>nul\r\n",
            current.display(),
            new_binary.display(),
            std::process::id()
        );
        fs::write(&script, body)
            .map_err(|e| format!("Could not prepare the update helper: {e}"))?;
        Command::new("cmd")
            .args(["/C", "start", "", "/b"])
            .arg(&script)
            .spawn()
            .map_err(|e| format!("Could not start the update helper: {e}"))?;
    }

    Ok(())
}

// ------------------------------------------------------------------ installed versions

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct VersionMeta {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub published: String,
    pub body: String,
    pub url: String,
    /// Folder inside the version directory that holds linux/run.sh.
    pub root: String,
    /// Tag of the version this one was copied from, if any.
    pub copied_from: String,
    /// Name of the zip that was applied.
    pub package: String,
    /// Portable timestamps and size used by the installed-version manager.
    pub installed_at: u64,
    pub last_used: u64,
    /// Total time spent running this installed version, in seconds.
    pub play_seconds: u64,
    pub size: u64,
    /// Absolute path of a user-managed installation registered with the
    /// launcher. Imported installations are never copied or removed by the
    /// version manager; the marker directory is removed instead.
    pub external_path: String,
}

#[derive(Clone)]
pub struct Installed {
    pub meta: VersionMeta,
    pub dir: PathBuf,
    pub root_dir: PathBuf,
}

pub fn mark_version_used(installed: &Installed) -> io::Result<()> {
    let mut meta = installed.meta.clone();
    meta.last_used = now_secs();
    write_json(&installed.dir.join("version.json"), &meta)
}

/// Adds a completed game session to an installed version's persistent
/// playtime. Read the marker first so a last-used update written immediately
/// before launch is not overwritten by an older in-memory copy.
pub fn record_playtime(installed: &Installed, seconds: u64) -> io::Result<u64> {
    let marker = installed.dir.join("version.json");
    let mut meta: VersionMeta = fs::read_to_string(&marker)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| installed.meta.clone());
    meta.play_seconds = meta.play_seconds.saturating_add(seconds);
    write_json(&marker, &meta)?;
    Ok(meta.play_seconds)
}

#[derive(Clone, Debug)]
pub struct ExistingInstallationInfo {
    pub root_dir: PathBuf,
    pub neo: bool,
    pub build_version: Option<String>,
    pub git_version: Option<String>,
    pub git_date: Option<String>,
}

/// Extracts a useful version/tag from the common `build.txt` formats used by
/// LARP builds. The file may contain a bare version, `version=...`, or a
/// human-readable line with a version token.
pub fn parse_build_version_text(text: &str) -> Option<String> {
    fn clean_token(raw: &str) -> Option<String> {
        let token = raw
            .trim()
            .trim_matches(|c: char| {
                matches!(c, '"' | '\'' | '`' | '[' | ']' | '(' | ')' | ',' | ';')
            })
            .trim_end_matches(['.', ':']);
        if token.is_empty() {
            return None;
        }
        let version = token.strip_prefix('v').unwrap_or(token);
        let first = version.chars().next()?;
        if !first.is_ascii_digit() || !version.chars().any(|c| c == '.') {
            return None;
        }
        Some(token.to_string())
    }

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let value = line
            .split_once('=')
            .or_else(|| line.split_once(':'))
            .map(|(_, value)| value.trim())
            .unwrap_or(line);
        for token in value.split_whitespace() {
            if let Some(version) = clean_token(token) {
                return Some(version);
            }
        }
    }
    None
}

fn git_value(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn existing_root_candidate(path: &Path) -> bool {
    path.join("build.txt").is_file()
        || path.join("bin").join("larp.exe").is_file()
        || path.join("linux").join("run.sh").is_file()
        || path.join("windows").join("run.bat").is_file()
}

/// Inspects a user-selected folder. The chooser accepts either the install
/// parent (containing `Larp/` or `LarpNeo/`) or the root itself.
pub fn inspect_existing_installation(selected: &Path) -> Result<ExistingInstallationInfo, String> {
    let selected = normalize_windows_path(
        fs::canonicalize(selected).unwrap_or_else(|_| selected.to_path_buf()),
    );
    let mut candidates = Vec::new();
    if existing_root_candidate(&selected) {
        candidates.push(selected.clone());
    }
    candidates.push(selected.join("Larp"));
    candidates.push(selected.join("LarpNeo"));

    let root_dir = candidates
        .into_iter()
        .find(|root| {
            let neo = root
                .file_name()
                .map(|name| name.to_string_lossy().eq_ignore_ascii_case("LarpNeo"))
                .unwrap_or(false);
            if cfg!(windows) {
                root.join("bin").join("larp.exe").is_file()
            } else {
                !neo && root.join("linux").join("run.sh").is_file()
            }
        })
        .ok_or_else(|| {
            format!(
                "The selected folder is not a valid {} LARP installation. Choose the folder containing Larp/build.txt or the platform launcher files.",
                platform_label()
            )
        })?;

    let neo = root_dir
        .file_name()
        .map(|name| name.to_string_lossy().eq_ignore_ascii_case("LarpNeo"))
        .unwrap_or(false);
    let build_version = fs::read_to_string(root_dir.join("build.txt"))
        .ok()
        .and_then(|text| parse_build_version_text(&text));
    let git_version = git_value(&root_dir, &["describe", "--tags", "--always"]);
    let git_date = git_value(&root_dir, &["log", "-1", "--format=%cI"]);

    Ok(ExistingInstallationInfo {
        root_dir,
        neo,
        build_version,
        git_version,
        git_date,
    })
}

#[cfg(test)]
pub fn installed_versions_for(neo: bool) -> Vec<Installed> {
    installed_versions_for_path(neo, "")
}

pub fn installed_versions_for_path(neo: bool, storage_path: &str) -> Vec<Installed> {
    let mut found = Vec::new();
    let selected = versions_dir_for_setting(storage_path, neo);
    let default = versions_dir_for(neo);
    let mut dirs = vec![selected];
    if dirs[0] != default {
        dirs.push(default);
    }
    if !neo {
        // Versions installed by launcher 2.0.0 and earlier lived directly here.
        dirs.push(versions_dir());
    }
    #[cfg(windows)]
    {
        // Keep discovering installations if the automatic migration could not
        // move the old Linux-style folder (for example, due to permissions).
        let legacy_root = home()
            .join(".local")
            .join("share")
            .join("larp-launcher")
            .join("versions");
        dirs.push(legacy_root.join(if neo { "neo" } else { "regular" }));
        if !neo {
            dirs.push(legacy_root);
        }
    }
    for base in dirs {
        let Ok(rd) = fs::read_dir(base) else { continue };
        for e in rd.flatten() {
            let dir = e.path();
            let fname = e.file_name().to_string_lossy().into_owned();
            if fname.starts_with('.')
                || (!neo && (fname == "regular" || fname == "neo"))
                || !dir.is_dir()
            {
                continue;
            }
            let mut meta: VersionMeta = fs::read_to_string(dir.join("version.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            if meta.root.is_empty() {
                meta.root = if neo { "LarpNeo" } else { "Larp" }.into();
            }
            let root_dir = if meta.external_path.trim().is_empty() {
                dir.join(&meta.root)
            } else {
                normalize_windows_path(PathBuf::from(meta.external_path.trim()))
            };
            let valid = if neo || cfg!(windows) {
                cfg!(windows) && root_dir.join("bin").join("larp.exe").is_file()
            } else {
                root_dir
                    .join(runtime_dir_name())
                    .join(run_script_name())
                    .is_file()
            };
            if !valid {
                continue;
            }
            if meta.tag.is_empty() {
                meta.tag = fname;
            }
            found.push(Installed {
                meta,
                dir,
                root_dir,
            });
        }
    }
    found.sort_by(|a, b| {
        b.meta
            .published
            .cmp(&a.meta.published)
            .then(b.meta.tag.cmp(&a.meta.tag))
    });
    found
}

#[cfg(test)]
pub fn installed_versions() -> Vec<Installed> {
    installed_versions_for(false)
}

pub fn cleanup_partials_for_path(storage_path: &str) {
    for variant in [false, true] {
        let mut dirs = vec![
            versions_dir_for_setting(storage_path, variant),
            versions_dir_for(variant),
        ];
        dirs.dedup();
        #[cfg(windows)]
        dirs.push(
            home()
                .join(".local")
                .join("share")
                .join("larp-launcher")
                .join("versions")
                .join(if variant { "neo" } else { "regular" }),
        );
        for base in dirs {
            let Ok(rd) = fs::read_dir(base) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".zip.part") && name.starts_with('.') {
                    let _ = fs::remove_file(e.path());
                } else if name.ends_with(".staging") && name.starts_with('.') {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }
}

// ------------------------------------------------------------------ installing

#[derive(Debug)]
pub enum InstallError {
    Cancelled,
    Failed(String),
}

impl From<io::Error> for InstallError {
    fn from(e: io::Error) -> Self {
        InstallError::Failed(format!("File error: {e}"))
    }
}

impl From<String> for InstallError {
    fn from(s: String) -> Self {
        InstallError::Failed(s)
    }
}

impl From<&str> for InstallError {
    fn from(s: &str) -> Self {
        InstallError::Failed(s.to_string())
    }
}

pub type Progress<'a> = &'a dyn Fn(&str, u64, u64);

pub fn free_space(p: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                directory: *const u16,
                available: *mut u64,
                total: *mut u64,
                free: *mut u64,
            ) -> i32;
        }
        let mut path = p.to_path_buf();
        while !path.exists() {
            let Some(parent) = path.parent() else { break };
            if parent == path {
                break;
            }
            path = parent.to_path_buf();
        }
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut available = 0;
        let mut total = 0;
        let mut free = 0;
        let ok =
            unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free) };
        return (ok != 0).then_some(available);
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        Some((s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
    }
}

pub fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), InstallError> {
    if cancel.load(Ordering::Relaxed) {
        Err(InstallError::Cancelled)
    } else {
        Ok(())
    }
}

fn copy_tree(
    src: &Path,
    dst: &Path,
    done: &mut u64,
    total: u64,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<(), InstallError> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        check_cancel(cancel)?;
        let to = dst.join(e.file_name());
        let ft = e.file_type()?;
        if ft.is_symlink() {
            #[cfg(windows)]
            {
                fs::copy(e.path(), &to)?;
            }
            #[cfg(not(windows))]
            std::os::unix::fs::symlink(fs::read_link(e.path())?, &to)?;
        } else if ft.is_dir() {
            copy_tree(&e.path(), &to, done, total, progress, cancel)?;
        } else if ft.is_file() {
            fs::copy(e.path(), &to)?;
            *done += e.metadata().map(|m| m.len()).unwrap_or(0);
            progress("Copying files", *done, total);
        }
    }
    Ok(())
}

fn download(
    asset: &Asset,
    dest: &Path,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<(), InstallError> {
    let result = (|| -> Result<(), InstallError> {
        let expected = if asset.sha256.trim().is_empty() {
            let url = asset.checksum_url.trim();
            if url.is_empty() {
                return Err(InstallError::Failed(format!(
                    "The release asset {} has no SHA-256 checksum. Installation was stopped for safety.",
                    asset.name
                )));
            }
            let text = agent()
                .get(url)
                .call()
                .map_err(|e| InstallError::Failed(http_error(e, "The release checksum")))?
                .into_string()
                .map_err(|e| {
                    InstallError::Failed(format!("Could not read the release checksum: {e}"))
                })?;
            text.split_whitespace()
                .map(|token| token.trim_matches(|c: char| !c.is_ascii_hexdigit()))
                .find(|token| token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase)
                .ok_or_else(|| {
                    InstallError::Failed(
                        "The release checksum file did not contain a SHA-256 digest.".into(),
                    )
                })?
        } else {
            asset.sha256.to_ascii_lowercase()
        };
        let resp = agent()
            .get(&asset.url)
            .set("Accept", "application/octet-stream")
            .call()
            .map_err(|e| {
                InstallError::Failed(match e {
                    ureq::Error::Status(c, _) => format!("Download failed: HTTP {c}."),
                    ureq::Error::Transport(t) => format!("Download failed: {t}."),
                })
            })?;
        let total = resp
            .header("Content-Length")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(asset.size);
        let mut reader = resp.into_reader();
        let partial = dest.with_file_name(format!(
            ".{}.part-{}",
            dest.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download"),
            std::process::id()
        ));
        let mut file = File::create(&partial)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut done = 0u64;
        loop {
            check_cancel(cancel)?;
            let n = reader
                .read(&mut buf)
                .map_err(|e| InstallError::Failed(format!("Download failed: {e}.")))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            done += n as u64;
            progress("Downloading", done, total);
        }
        file.flush()?;
        drop(file);
        if total > 0 && done != total {
            return Err("The download stopped early. Try again.".into());
        }
        if format!("{:x}", hasher.finalize()) != expected {
            return Err("The downloaded file does not match GitHub's checksum. Try again.".into());
        }
        fs::rename(partial, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let partial = dest.with_file_name(format!(
            ".{}.part-{}",
            dest.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download"),
            std::process::id()
        ));
        let _ = fs::remove_file(partial);
    }
    result
}

// ------------------------------------------------------------------ optional Windows integrations

/// Optional third-party integrations that can be installed into a regular
/// Windows LARP build. These are deliberately opt-in: the launcher never
/// bundles these DLLs in its own release archive.
#[derive(Clone, Copy, Debug, Default)]
pub struct IntegrationSelection {
    pub streamline: bool,
    pub optiscaler: bool,
    pub mfg_unlocker: bool,
    pub dittosr: bool,
}

impl IntegrationSelection {
    pub fn any(self) -> bool {
        self.streamline || self.optiscaler || self.mfg_unlocker || self.dittosr
    }

    pub fn windows_env_any(self) -> bool {
        self.streamline || self.mfg_unlocker
    }
}

const STREAMLINE_REPO: &str = "NVIDIA-RTX/Streamline";
const OPTISCALER_REPO: &str = "optiscaler/OptiScaler";
const MFG_UNLOCKER_REPO: &str = "dashdogy/MFG-Unlocker";
const DITTOSR_REPO: &str = "Vancete/DittoSR";

fn latest_integration_asset(
    repo: &str,
    description: &str,
    matches: fn(&str) -> bool,
) -> Result<Asset, InstallError> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let response = github_auth(
        agent()
            .get(&url)
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28"),
    )
    .call()
    .map_err(|e| InstallError::Failed(http_error(e, description)))?;
    let release: serde_json::Value = response.into_json().map_err(|e| {
        InstallError::Failed(format!("Could not read the {description} metadata ({e})."))
    })?;
    let assets = release["assets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    assets
        .iter()
        .filter_map(|asset| {
            let name = asset["name"].as_str()?.to_ascii_lowercase();
            matches(&name).then(|| parse_asset_with_checksum(asset, sidecar_url(&name, assets)))
        })
        .find(|asset| {
            !asset.url.is_empty()
                && (!asset.sha256.trim().is_empty() || !asset.checksum_url.trim().is_empty())
        })
        .ok_or_else(|| {
            InstallError::Failed(format!(
                "The latest {description} release has no supported archive with a SHA-256 checksum."
            ))
        })
}

fn is_streamline_archive(name: &str) -> bool {
    name.contains("streamline-sdk")
        && name.ends_with(".zip")
        && !name.contains("aarch64")
        && !name.contains("arm64ec")
}

fn is_optiscaler_archive(name: &str) -> bool {
    name.contains("optiscaler") && name.ends_with(".7z")
}

fn is_mfg_archive(name: &str) -> bool {
    name.contains("mfgunlocker") && name.ends_with(".zip")
}

fn is_dittosr_archive(name: &str) -> bool {
    name == "dittosr.zip"
}

fn backup_existing(target: &Path, root: &Path, backup_root: &Path) -> Result<(), InstallError> {
    if target.symlink_metadata().is_err() {
        return Ok(());
    }
    let relative = target
        .strip_prefix(root)
        .map_err(|_| "Could not calculate the integration backup path.")?;
    let backup = backup_root.join(relative);
    if let Some(parent) = backup.parent() {
        fs::create_dir_all(parent)?;
    }
    if backup.symlink_metadata().is_ok() {
        if backup.is_dir() {
            fs::remove_dir_all(&backup)?;
        } else {
            fs::remove_file(&backup)?;
        }
    }
    fs::rename(target, backup)?;
    Ok(())
}

fn copy_file_replace(
    source: &Path,
    target: &Path,
    root: &Path,
    backup_root: &Path,
    progress: Progress,
    stage: &str,
) -> Result<(), InstallError> {
    let Some(parent) = target.parent() else {
        return Err("The integration target has no parent folder.".into());
    };
    fs::create_dir_all(parent)?;
    backup_existing(target, root, backup_root)?;
    fs::copy(source, target)?;
    let size = source.metadata().map(|m| m.len()).unwrap_or(0);
    progress(stage, size, size);
    Ok(())
}

fn find_named_file(root: &Path, wanted: &str) -> Option<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = entry.file_type().ok()?;
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(wanted)
            {
                return Some(path);
            }
        }
    }
    None
}

fn find_named_dir(root: &Path, wanted: &str) -> Option<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(&dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = entry.file_type().ok()?;
            if file_type.is_dir() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(wanted)
                {
                    return Some(path);
                }
                pending.push(path);
            }
        }
    }
    None
}

fn find_zip_file(zip_path: &Path, wanted: &str) -> Result<usize, InstallError> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path)?)
        .map_err(|e| format!("The downloaded integration archive is not a valid ZIP ({e})."))?;
    let mut fallback = None;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| format!("Could not read the integration archive ({e})."))?;
        if entry.is_file()
            && entry.enclosed_name().is_some_and(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(wanted))
            })
        {
            let path = entry
                .enclosed_name()
                .map(|path| path.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            // Streamline archives also contain development and artifact copies
            // of the same DLLs. Prefer the production bin/x64 copy.
            if !path.contains("development")
                && !path.contains("develop_")
                && !path.contains("debug")
                && !path.contains("_artifacts/")
            {
                return Ok(index);
            }
            fallback.get_or_insert(index);
        }
    }
    fallback.ok_or_else(|| format!("The integration archive is missing {wanted}.").into())
}

fn copy_zip_file(
    archive_path: &Path,
    wanted: &str,
    target: &Path,
    root: &Path,
    backup_root: &Path,
    progress: Progress,
    stage: &str,
) -> Result<(), InstallError> {
    let index = find_zip_file(archive_path, wanted)?;
    let mut archive = zip::ZipArchive::new(File::open(archive_path)?)
        .map_err(|e| format!("The downloaded integration archive is not a valid ZIP ({e})."))?;
    let mut entry = archive
        .by_index(index)
        .map_err(|e| format!("Could not read {wanted} from the integration archive ({e})."))?;
    let size = entry.size();
    let Some(parent) = target.parent() else {
        return Err("The integration target has no parent folder.".into());
    };
    fs::create_dir_all(parent)?;
    backup_existing(target, root, backup_root)?;
    let mut output = File::create(target)?;
    io::copy(&mut entry, &mut output)?;
    progress(stage, size, size);
    Ok(())
}

fn extract_optiscaler(
    archive: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    progress: Progress,
) -> Result<(), InstallError> {
    check_cancel(cancel)?;
    progress(
        "Extracting OptiScaler",
        0,
        archive.metadata().map(|m| m.len()).unwrap_or(0),
    );
    sevenz_rust::decompress_file(archive, destination)
        .map_err(|e| format!("Could not extract the OptiScaler archive ({e})."))?;
    check_cancel(cancel)?;
    progress("Extracting OptiScaler", 1, 1);
    Ok(())
}

fn install_streamline(
    archive: &Path,
    root: &Path,
    backup_root: &Path,
    progress: Progress,
) -> Result<(), InstallError> {
    let destination = root.join("bin").join("streamline");
    for name in [
        "sl.interposer.dll",
        "sl.common.dll",
        "sl.dlss_g.dll",
        "sl.reflex.dll",
        "sl.pcl.dll",
    ] {
        copy_zip_file(
            archive,
            name,
            &destination.join(name),
            root,
            backup_root,
            progress,
            "Installing Streamline",
        )?;
    }
    // Some Streamline releases ship the DLSS-G bridge alongside the runtime;
    // copy it when present, but do not reject a release that does not include it.
    if let Ok(index) = find_zip_file(archive, "nvngx_dlssg.dll") {
        let mut zip = zip::ZipArchive::new(File::open(archive)?)
            .map_err(|e| format!("The Streamline archive is not a valid ZIP ({e})."))?;
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        let target = destination.join("nvngx_dlssg.dll");
        let size = entry.size();
        fs::create_dir_all(&destination)?;
        backup_existing(&target, root, backup_root)?;
        let mut output = File::create(target)?;
        io::copy(&mut entry, &mut output)?;
        progress("Installing Streamline", size, size);
    }
    Ok(())
}

fn install_optiscaler(
    archive: &Path,
    root: &Path,
    target_dir: &Path,
    backup_root: &Path,
    cancel: &AtomicBool,
    progress: Progress,
) -> Result<(), InstallError> {
    let extracted = std::env::temp_dir().join(format!(
        "larp-launcher-optiscaler-{}-{}",
        now_secs(),
        std::process::id()
    ));
    let result = (|| -> Result<(), InstallError> {
        let _ = fs::remove_dir_all(&extracted);
        fs::create_dir_all(&extracted)?;
        extract_optiscaler(archive, &extracted, cancel, progress)?;
        fs::create_dir_all(target_dir)?;
        let dll = find_named_file(&extracted, "OptiScaler.dll")
            .ok_or("The OptiScaler archive is missing OptiScaler.dll.")?;
        copy_file_replace(
            &dll,
            &target_dir.join("dxgi.dll"),
            root,
            backup_root,
            progress,
            "Installing OptiScaler",
        )?;
        for name in [
            "libxess_fg.dll",
            "libxell.dll",
            "libxess.dll",
            "libxess_dx11.dll",
        ] {
            if let Some(source) = find_named_file(&extracted, name) {
                copy_file_replace(
                    &source,
                    &target_dir.join(name),
                    root,
                    backup_root,
                    progress,
                    "Installing OptiScaler",
                )?;
            }
        }
        // Keep the user's existing OptiScaler.ini; it contains tuning that
        // should survive an integration update.
        let ini = target_dir.join("OptiScaler.ini");
        if !ini.is_file() {
            if let Some(source) = find_named_file(&extracted, "OptiScaler.ini") {
                copy_file_replace(
                    &source,
                    &ini,
                    root,
                    backup_root,
                    progress,
                    "Installing OptiScaler",
                )?;
            }
        }
        for name in ["D3D12_Optiscaler", "Licenses"] {
            if let Some(source) = find_named_dir(&extracted, name) {
                let target = target_dir.join(name);
                backup_existing(&target, root, backup_root)?;
                let mut done = 0;
                let total = dir_size(&source);
                copy_tree(&source, &target, &mut done, total, progress, cancel)?;
            }
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&extracted);
    result
}

fn install_mfg_unlocker(
    archive: &Path,
    root: &Path,
    backup_root: &Path,
    progress: Progress,
) -> Result<(), InstallError> {
    copy_zip_file(
        archive,
        "MFGUnlocker.dll",
        &root.join("bin").join("winmm.dll"),
        root,
        backup_root,
        progress,
        "Installing MFG Unlocker",
    )
}

fn install_dittosr(
    archive: &Path,
    root: &Path,
    backup_root: &Path,
    progress: Progress,
) -> Result<(), InstallError> {
    let target_dir = root.join("bin").join("dittosr");
    fs::create_dir_all(&target_dir)?;

    // DittoSR's release ZIP contains the Windows DLLs used by both native
    // Windows and Proton. Keep the files together in Larp/bin/dittosr so the
    // game can discover the upscaler through LARP_DITTOSR_PATH.
    for name in [
        "amd_fidelityfx_dx12.dll",
        "amd_fidelityfx_loader_dx12.dll",
        "amd_fidelityfx_upscaler_dx12.dll",
        "amd_fidelityfx_vk.dll",
        "libxess.dll",
        "nvngx.dll",
    ] {
        if find_zip_file(archive, name).is_ok() {
            copy_zip_file(
                archive,
                name,
                &target_dir.join(name),
                root,
                backup_root,
                progress,
                "Installing DittoSR",
            )?;
        }
    }
    if !target_dir.join("amd_fidelityfx_dx12.dll").is_file() {
        return Err("The DittoSR archive is missing amd_fidelityfx_dx12.dll.".into());
    }

    // DittoSR keeps this file across upgrades. Copy the packaged default only
    // on first install so user tuning is not overwritten by an update.
    if !target_dir.join("dittosr.ini").is_file() && find_zip_file(archive, "dittosr.ini").is_ok() {
        copy_zip_file(
            archive,
            "dittosr.ini",
            &target_dir.join("dittosr.ini"),
            root,
            backup_root,
            progress,
            "Installing DittoSR",
        )?;
    }
    Ok(())
}

/// Installs selected integrations from the latest official GitHub release of
/// each project. Existing files are moved to a timestamped backup folder
/// before replacement. These optional DLL integrations are supported by the
/// Windows LARP build, while DittoSR is also supported for Linux Proton builds
/// because its upstream package provides the Windows DLLs used by Proton.
pub fn install_integrations(
    root: &Path,
    selection: IntegrationSelection,
    progress: Progress,
    cancel: &AtomicBool,
    windows: bool,
) -> Result<(), InstallError> {
    if !selection.any() {
        return Err("Select at least one integration first.".into());
    }
    if !windows && (selection.streamline || selection.mfg_unlocker || selection.optiscaler) {
        return Err(
            "Streamline, OptiScaler, and MFG Unlocker are Windows-only. DittoSR is the installable third-party DLL runtime for Linux Proton.".into(),
        );
    }
    let temp = std::env::temp_dir().join(format!(
        "larp-launcher-integrations-{}-{}",
        now_secs(),
        std::process::id()
    ));
    let result = (|| -> Result<(), InstallError> {
        fs::create_dir_all(&temp)?;
        fs::create_dir_all(root)?;
        let mut downloads: Vec<(&str, Asset, PathBuf)> = Vec::new();
        if selection.streamline {
            downloads.push((
                "Streamline",
                latest_integration_asset(STREAMLINE_REPO, "Streamline", is_streamline_archive)?,
                temp.join("streamline.zip"),
            ));
        }
        if selection.optiscaler {
            downloads.push((
                "OptiScaler",
                latest_integration_asset(OPTISCALER_REPO, "OptiScaler", is_optiscaler_archive)?,
                temp.join("optiscaler.7z"),
            ));
        }
        if selection.mfg_unlocker {
            downloads.push((
                "MFG Unlocker",
                latest_integration_asset(MFG_UNLOCKER_REPO, "MFG Unlocker", is_mfg_archive)?,
                temp.join("mfg-unlocker.zip"),
            ));
        }
        if selection.dittosr {
            downloads.push((
                "DittoSR",
                latest_integration_asset(DITTOSR_REPO, "DittoSR", is_dittosr_archive)?,
                temp.join("dittosr.zip"),
            ));
        }
        for (name, asset, path) in &downloads {
            check_cancel(cancel)?;
            progress(&format!("Downloading {name}"), 0, asset.size);
            download(asset, path, progress, cancel)?;
        }
        let backup_root = root.join(".larp-launcher-backup").join(format!(
            "integrations-{}-{}",
            now_secs(),
            std::process::id()
        ));
        fs::create_dir_all(&backup_root)?;
        let optiscaler_target = if windows {
            root.join("bin")
        } else {
            root.to_path_buf()
        };
        for (name, _asset, path) in &downloads {
            check_cancel(cancel)?;
            match *name {
                "Streamline" => install_streamline(path, root, &backup_root, progress)?,
                "OptiScaler" => install_optiscaler(
                    path,
                    root,
                    &optiscaler_target,
                    &backup_root,
                    cancel,
                    progress,
                )?,
                "MFG Unlocker" => install_mfg_unlocker(path, root, &backup_root, progress)?,
                "DittoSR" => install_dittosr(path, root, &backup_root, progress)?,
                _ => return Err(format!("Unknown integration: {name}.").into()),
            }
        }
        if windows {
            sync_windows_integrations(root, selection)?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&temp);
    result
}

/// Writes only the launcher's managed block, leaving user.env lines outside
/// that block untouched. The LARP Windows scripts read this file on launch.
pub fn sync_windows_integrations(
    root: &Path,
    selection: IntegrationSelection,
) -> Result<(), InstallError> {
    let path = root.join("user.env");
    let existing = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let mut lines = Vec::new();
    let mut managed = false;
    for line in existing.lines() {
        let marker = line.trim();
        if marker == "# BEGIN LARP LAUNCHER INTEGRATIONS" {
            managed = true;
            continue;
        }
        if marker == "# END LARP LAUNCHER INTEGRATIONS" {
            managed = false;
            continue;
        }
        if !managed {
            lines.push(line.to_string());
        }
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let mut managed_lines = vec!["# BEGIN LARP LAUNCHER INTEGRATIONS".to_string()];
    if selection.streamline {
        managed_lines.push("LARP_FG_BACKEND=streamline".into());
    }
    if selection.mfg_unlocker {
        managed_lines.push("LARP_MFG_UNLOCKER=1".into());
    }
    managed_lines.push("# END LARP LAUNCHER INTEGRATIONS".into());
    if selection.windows_env_any() {
        lines.extend(managed_lines);
    }
    let mut output = lines.join("\n");
    if !output.is_empty() {
        output.push('\n');
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, output)?;
    Ok(())
}

/// Unpacks `zip_path` into `dest_root`, replacing files that already exist there.
/// Returns the paths (relative to the root) that the zip provided.
fn extract_overlay(
    zip_path: &Path,
    dest_root: &Path,
    neo: bool,
    overlaying: bool,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<BTreeSet<PathBuf>, InstallError> {
    let mut zip = zip::ZipArchive::new(File::open(zip_path)?)
        .map_err(|_| "The downloaded file is not a valid zip archive.")?;
    let mut prefix: Option<PathBuf> = None;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        if let Some(p) = f.enclosed_name() {
            let marker = if neo || cfg!(windows) {
                "bin/larp.exe".to_string()
            } else {
                format!("{}/{}", runtime_dir_name(), run_script_name())
            };
            if p.to_string_lossy().replace('\\', "/").ends_with(&marker) {
                prefix = p.parent().and_then(|x| x.parent()).map(|x| x.to_path_buf());
                break;
            }
        }
    }
    let prefix =
        prefix.ok_or_else(|| format!("This release has no {} build files.", platform_label()))?;

    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        if f.enclosed_name()
            .map(|p| p.starts_with(&prefix))
            .unwrap_or(false)
        {
            total += f.size();
        }
    }
    let parent = dest_root.parent().unwrap_or(dest_root);
    if let Some(free) = free_space(parent) {
        if total > free {
            return Err(format!(
                "Not enough disk space to unpack: needs {}, {} free.",
                fmt_size(total),
                fmt_size(free)
            )
            .into());
        }
    }

    let mut written = BTreeSet::new();
    let mut done = 0u64;
    for i in 0..zip.len() {
        check_cancel(cancel)?;
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(p) = f.enclosed_name() else {
            return Err(format!("The archive has an unsafe path: {}", f.name()).into());
        };
        let Ok(rel) = p.strip_prefix(&prefix) else {
            continue;
        };
        if rel.as_os_str().is_empty() || f.is_symlink() {
            continue;
        }
        let rel = rel.to_path_buf();
        let target = dest_root.join(&rel);
        if f.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        // Keep the user's own settings (options.ini, controls.ini) when updating a copy.
        let at_root = rel
            .parent()
            .map(|x| x.as_os_str().is_empty())
            .unwrap_or(true);
        let is_ini = rel
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false);
        if overlaying && at_root && is_ini && target.exists() {
            written.insert(rel);
            continue;
        }
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        if target.is_dir() {
            fs::remove_dir_all(&target)?;
        } else if target.symlink_metadata().is_ok() {
            fs::remove_file(&target)?;
        }
        #[cfg(not(windows))]
        let mode = f.unix_mode().unwrap_or(0);
        let mut out = File::create(&target)?;
        io::copy(&mut f, &mut out)?;
        drop(out);
        #[cfg(not(windows))]
        {
            let exec = rel.extension().map(|e| e == "sh").unwrap_or(false) || mode & 0o111 != 0;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                &target,
                fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 }),
            )?;
        }
        done += f.size();
        written.insert(rel);
        progress("Replacing files", done, total);
    }
    Ok(written)
}

/// After overlaying a package on a copied folder: delete files the new package
/// no longer ships from the folders it fully owns (shader-replace, linux, docs...).
/// The folder root and bin/ are never pruned, so the user's own files and
/// anything the small update zip does not carry stay.
fn prune_stale(root: &Path, written: &BTreeSet<PathBuf>) -> io::Result<()> {
    let mut owned: HashSet<PathBuf> = HashSet::new();
    for w in written {
        let mut cur = w.parent();
        while let Some(d) = cur {
            if d.as_os_str().is_empty() {
                break;
            }
            if d != Path::new("bin") {
                owned.insert(d.to_path_buf());
            }
            cur = d.parent();
        }
    }
    let is_owned = |dir: &Path| dir.ancestors().any(|a| owned.contains(a));
    fn walk(
        root: &Path,
        rel: &Path,
        written: &BTreeSet<PathBuf>,
        is_owned: &dyn Fn(&Path) -> bool,
    ) -> io::Result<()> {
        for e in fs::read_dir(root.join(rel))? {
            let e = e?;
            let child = rel.join(e.file_name());
            let ft = e.file_type()?;
            if ft.is_dir() {
                walk(root, &child, written, is_owned)?;
                if is_owned(&child) && fs::read_dir(e.path())?.next().is_none() {
                    fs::remove_dir(e.path())?;
                }
            } else if is_owned(rel) && !written.contains(&child) {
                fs::remove_file(e.path())?;
            }
        }
        Ok(())
    }
    walk(root, Path::new(""), written, &is_owned)
}

/// Installs `rel`. With `base`, that installed version is copied first and the
/// release's (small) update zip is applied over the copy; without it the full zip is unpacked.
#[cfg(test)]
pub fn install(
    rel: &Release,
    base: Option<&Installed>,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<(), InstallError> {
    install_in(rel, base, &versions_dir_for(rel.neo), progress, cancel)
}

pub fn install_in(
    rel: &Release,
    base: Option<&Installed>,
    vdir: &Path,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<(), InstallError> {
    fs::create_dir_all(&vdir)?;
    let name = safe_dir_name(&rel.tag);
    let final_dir = vdir.join(&name);
    if final_dir.exists() {
        return Err(format!("{} is already installed.", rel.tag).into());
    }
    let staging = vdir.join(format!(".{name}.staging"));
    let part = vdir.join(format!(".{name}.zip.part"));
    let _ = fs::remove_dir_all(&staging);

    let result = (|| -> Result<(), InstallError> {
        let pkg = match (base, &rel.update) {
            (Some(_), Some(u)) => u,
            _ => &rel.full,
        };
        let base_size = base.map(|b| dir_size(&b.root_dir)).unwrap_or(0);
        let need = base_size + pkg.size * if base.is_some() { 3 } else { 4 };
        if let Some(free) = free_space(&vdir) {
            if free < need {
                return Err(format!(
                    "Not enough disk space: about {} needed, {} free.",
                    fmt_size(need),
                    fmt_size(free)
                )
                .into());
            }
        }
        let root_name = if rel.neo { "LarpNeo" } else { "Larp" };
        let root = staging.join(root_name);
        match base {
            Some(b) => {
                let mut done = 0;
                copy_tree(&b.root_dir, &root, &mut done, base_size, progress, cancel)?;
            }
            None => fs::create_dir_all(&root)?,
        }
        download(pkg, &part, progress, cancel)?;
        let written = extract_overlay(&part, &root, rel.neo, base.is_some(), progress, cancel)?;
        if base.is_some() {
            progress("Removing outdated files", 0, 0);
            prune_stale(&root, &written)?;
        }
        let valid = if rel.neo || cfg!(windows) {
            cfg!(windows) && root.join("bin").join("larp.exe").is_file()
        } else {
            root.join(runtime_dir_name())
                .join(run_script_name())
                .is_file()
        };
        if !valid {
            return Err(
                format!("This release has no {} launcher script.", platform_label()).into(),
            );
        }
        let meta = VersionMeta {
            tag: rel.tag.clone(),
            name: rel.name.clone(),
            prerelease: rel.prerelease,
            published: rel.published.clone(),
            body: rel.body.clone(),
            url: rel.url.clone(),
            root: root_name.into(),
            copied_from: base.map(|b| b.meta.tag.clone()).unwrap_or_default(),
            package: pkg.name.clone(),
            installed_at: now_secs(),
            last_used: 0,
            play_seconds: 0,
            size: dir_size(&root),
            external_path: String::new(),
        };
        write_json(&staging.join("version.json"), &meta)?;
        fs::rename(&staging, &final_dir)?;
        Ok(())
    })();
    let _ = fs::remove_file(&part);
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

// ------------------------------------------------------------------ Proton

#[derive(Clone)]
pub struct ProtonInstall {
    pub name: String,
    pub path: PathBuf,
    pub recommended: bool,
}

/// GE-Proton11-16 and later carry the shader translation fix larp needs.
fn ge_proton_fixed(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("GE-Proton") else {
        return false;
    };
    let mut it = rest.splitn(2, '-');
    let major = it.next().and_then(|s| s.parse::<u32>().ok());
    let minor = it
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok());
    match (major, minor) {
        (Some(a), Some(b)) => a > 11 || (a == 11 && b >= 16),
        _ => false,
    }
}

fn natural_key(s: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((0, std::mem::take(&mut txt)));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((num.parse().unwrap_or(0), String::new()));
                num.clear();
            }
            txt.push(c);
        }
    }
    if !num.is_empty() {
        out.push((num.parse().unwrap_or(0), String::new()));
    }
    if !txt.is_empty() {
        out.push((0, txt));
    }
    out
}

pub fn detect_protons() -> Vec<ProtonInstall> {
    let h = home();
    let mut libraries: Vec<PathBuf> = Vec::new();
    let push = |libs: &mut Vec<PathBuf>, p: PathBuf| {
        if p.is_dir() && !libs.contains(&p) {
            libs.push(p);
        }
    };
    let roots = [
        h.join(".local/share/Steam"),
        h.join(".steam/root"),
        h.join(".steam/steam"),
        h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        h.join(".var/app/com.valvesoftware.Steam/data/Steam"),
    ];
    for r in &roots {
        if !r.is_dir() {
            continue;
        }
        push(&mut libraries, r.clone());
        for vdf in [
            r.join("steamapps/libraryfolders.vdf"),
            r.join("config/libraryfolders.vdf"),
        ] {
            let Ok(text) = fs::read_to_string(vdf) else {
                continue;
            };
            for line in text.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                // "path"    "/mnt/games/SteamLibrary"
                if parts.len() >= 4 && parts[1] == "path" {
                    push(&mut libraries, PathBuf::from(parts[3].replace("\\\\", "/")));
                }
            }
        }
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    let list = |dir: PathBuf, only_proton: bool, out: &mut Vec<PathBuf>| {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                if !only_proton || e.file_name().to_string_lossy().starts_with("Proton") {
                    out.push(e.path());
                }
            }
        }
    };
    for l in &libraries {
        list(l.join("steamapps/common"), true, &mut cands);
        list(l.join("compatibilitytools.d"), false, &mut cands);
    }
    let system = std::env::var("LARP_SYSTEM_COMPAT_TOOLS")
        .unwrap_or_else(|_| "/usr/share/steam/compatibilitytools.d".into());
    list(PathBuf::from(system), false, &mut cands);

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<ProtonInstall> = Vec::new();
    for c in cands {
        if !c.join("proton").is_file() {
            continue;
        }
        let canon = c.canonicalize().unwrap_or_else(|_| c.clone());
        if !seen.insert(canon) {
            continue;
        }
        let name = c
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let recommended = name == "Proton - Experimental" || ge_proton_fixed(&name);
        out.push(ProtonInstall {
            name,
            path: c,
            recommended,
        });
    }
    out.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| natural_key(&b.name).cmp(&natural_key(&a.name)))
    });
    out
}

// ------------------------------------------------------------------ environment and game

pub fn resolve_game(path: &str) -> Option<PathBuf> {
    let t = path.trim();
    if t.is_empty() {
        return None;
    }
    let p = if let Some(rest) = t.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(t)
    };
    let p = normalize_windows_path(p);
    if p.is_dir() {
        [p.join(GAME_EXE_NAME), p.join("game").join(GAME_EXE_NAME)]
            .into_iter()
            .find(|c| c.is_file())
    } else if p.is_file() {
        Some(p)
    } else {
        None
    }
}

pub fn parse_env(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut env = Vec::new();
    let mut errors = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(r) = line.strip_prefix("export ") {
            line = r.trim();
        }
        let Some((k, v)) = line.split_once('=') else {
            errors.push(format!("Line {}: “{}” is not KEY=value", n + 1, raw.trim()));
            continue;
        };
        let k = k.trim();
        let valid = !k.is_empty()
            && !k.starts_with(|c: char| c.is_ascii_digit())
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            errors.push(format!("Line {}: “{}” is not KEY=value", n + 1, raw.trim()));
            continue;
        }
        let mut v = v.trim();
        if v.len() >= 2
            && (v.starts_with('"') && v.ends_with('"') || v.starts_with('\'') && v.ends_with('\''))
        {
            v = &v[1..v.len() - 1];
        }
        env.push((k.to_string(), v.to_string()));
    }
    (env, errors)
}

/// Environment variables to set for larp's scripts (on top of the inherited ones).
pub fn build_env(cfg: &Config) -> (Vec<(String, String)>, Vec<String>) {
    let mut vars: Vec<(String, String)> = Vec::new();
    let separator = if cfg!(windows) { ';' } else { ':' };
    #[cfg(windows)]
    let parts: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(separator)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    #[cfg(not(windows))]
    let mut parts: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(separator)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    #[cfg(not(windows))]
    for extra in [
        home().join(".local/bin").to_string_lossy().into_owned(),
        "/usr/local/bin".into(),
        "/usr/bin".into(),
        "/bin".into(),
    ] {
        if !parts.contains(&extra) {
            parts.push(extra);
        }
    }
    vars.push(("PATH".into(), parts.join(&separator.to_string())));
    if cfg!(windows) && cfg.mfg_enabled {
        vars.push(("LARP_MFG_UNLOCKER".into(), "1".into()));
    }
    if !cfg!(windows) && cfg.fsr4_enabled {
        // FSR4 is selected through Proton even when OptiScaler is disabled.
        // It is the supported AMD replacement for a native DLSS selection.
        vars.push(("PROTON_FSR4_UPGRADE".into(), "1".into()));
    }
    // The current Linux LARP build does not support external OptiScaler DLL
    // installation. Keep old imported config values inert rather than adding
    // a misleading DXGI override to the launch environment.
    if !cfg!(windows) && cfg.third_party_integrations && cfg.mangohud_enabled {
        vars.push(("MANGOHUD".into(), "1".into()));
    }
    if !cfg!(windows) && cfg.third_party_integrations && cfg.vkbasalt_enabled {
        vars.push(("ENABLE_VKBASALT".into(), "1".into()));
    }
    if !cfg.proton_path.trim().is_empty() {
        let p = cfg.proton_path.trim();
        let p = if let Some(rest) = p.strip_prefix("~/") {
            home().join(rest).to_string_lossy().into_owned()
        } else {
            p.to_string()
        };
        vars.push(("PROTONPATH".into(), p));
    }
    let (extra, errors) = parse_env(&cfg.extra_env);
    for (k, v) in extra {
        vars.retain(|(ek, _)| *ek != k);
        vars.push((k, v));
    }
    (vars, errors)
}

pub fn env_get(vars: &[(String, String)], key: &str) -> Option<String> {
    vars.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var(key).ok())
        .filter(|v| !v.is_empty())
}

pub fn command_exists(name: &str, vars: &[(String, String)]) -> bool {
    let separator = if cfg!(windows) { ';' } else { ':' };
    env_get(vars, "PATH")
        .unwrap_or_default()
        .split(separator)
        .any(|d| {
            let p = Path::new(d).join(name);
            p.is_file() && {
                #[cfg(windows)]
                {
                    true
                }
                #[cfg(not(windows))]
                {
                    fs::metadata(&p)
                        .map(|m| {
                            std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0
                        })
                        .unwrap_or(false)
                }
            }
        })
}

/// Mirrors linux/common.sh: LARP_LINUX_DATA, else LARP_HOME, else XDG data/larp.
pub fn larp_data_dir(vars: &[(String, String)]) -> PathBuf {
    if let Some(v) = env_get(vars, "LARP_LINUX_DATA").or_else(|| env_get(vars, "LARP_HOME")) {
        return PathBuf::from(v);
    }
    data_home().join("larp")
}

pub fn prefix_ready(vars: &[(String, String)]) -> bool {
    if cfg!(windows) {
        return true;
    }
    let cfg_file = env_get(vars, "LARP_LINUX_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| config_home().join("larp").join("linux.env"));
    if cfg_file.is_file() {
        return true; // paths are managed there; let run.sh decide
    }
    let prefix = env_get(vars, "WINEPREFIX")
        .map(PathBuf::from)
        .unwrap_or_else(|| larp_data_dir(vars).join("pfx"));
    prefix.join("pfx").join("system.reg").is_file()
}

// ------------------------------------------------------------------ small tools

/// Folder/file chooser through zenity or kdialog. Ok(None) = cancelled.
pub fn pick_path(folder: bool, title: &str, start: &str) -> Result<Option<String>, String> {
    use std::process::Command;
    #[cfg(windows)]
    {
        let _ = (title, start);
        let script = if folder {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){ $d.SelectedPath }"
        } else {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object Windows.Forms.OpenFileDialog; if($d.ShowDialog() -eq 'OK'){ $d.FileName }"
        };
        return match Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
        {
            Ok(o) if o.status.success() => {
                Ok(String::from_utf8_lossy(&o.stdout).trim().to_string().into())
            }
            Ok(_) => Ok(None),
            Err(e) => Err(format!("Could not open the Windows file chooser: {e}")),
        };
    }
    #[cfg(not(windows))]
    {
        let _ = (title, start);
        let start_dir = if Path::new(start).exists() {
            start.to_string()
        } else {
            home().to_string_lossy().into_owned()
        };
        let mut z = Command::new("zenity");
        z.arg("--file-selection")
            .arg(format!("--title={title}"))
            .arg(format!("--filename={}/", start_dir.trim_end_matches('/')));
        if folder {
            z.arg("--directory");
        }
        match z.output() {
            Ok(o) if o.status.success() => {
                return Ok(Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .filter(|s| !s.is_empty()))
            }
            Ok(_) => return Ok(None),
            Err(_) => {}
        }
        let mut k = Command::new("kdialog");
        if folder {
            k.arg("--getexistingdirectory").arg(&start_dir);
        } else {
            k.arg("--getopenfilename")
                .arg(&start_dir)
                .arg("*.exe|Game executable");
        }
        match k.output() {
            Ok(o) if o.status.success() => {
                Ok(Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .filter(|s| !s.is_empty()))
            }
            Ok(_) => Ok(None),
            Err(_) => {
                Err("No file chooser found. Install zenity or kdialog, or type the path.".into())
            }
        }
    }
}

pub fn open_with_xdg(target: &str) -> bool {
    #[cfg(windows)]
    {
        return std::process::Command::new("explorer")
            .arg(target)
            .spawn()
            .is_ok();
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};
        Command::new("xdg-open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .is_ok()
    }
}

/// Strips the markdown that the GitHub release notes use so they read as plain text.
pub fn clean_notes(body: &str) -> String {
    let mut out = Vec::new();
    for line in body.replace('\r', "").lines() {
        let mut s = line.replace("**", "").replace('`', "");
        loop {
            let t = s.trim_start();
            match t.strip_prefix('>') {
                Some(r) => s = r.trim_start().to_string(),
                None => break,
            }
        }
        let t = s.trim();
        if t.starts_with("[!") && t.ends_with(']') {
            let w = &t[2..t.len() - 1];
            let mut c = w.chars();
            s = match c.next() {
                Some(f) => format!("{}{}:", f.to_uppercase(), c.as_str().to_lowercase()),
                None => String::new(),
            };
        } else if t.starts_with('#') {
            s = t.trim_start_matches('#').trim().to_string();
        } else if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            let indent = s.len() - s.trim_start().len();
            s = format!("{}• {}", " ".repeat(indent), r);
        }
        out.push(s);
    }
    out.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn hash_tree(root: &Path) -> BTreeMap<String, String> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else {
                    let mut h = Sha256::new();
                    h.update(fs::read(&p).unwrap());
                    out.insert(
                        p.strip_prefix(base).unwrap().to_string_lossy().into_owned(),
                        format!("{:x}", h.finalize()),
                    );
                }
            }
        }
        let mut m = BTreeMap::new();
        walk(root, root, &mut m);
        m
    }

    #[test]
    fn parse_helpers() {
        assert_eq!(
            release_sources(DEFAULT_REPO, false),
            vec![DEFAULT_REPO.to_string(), BACKUP_REPO.to_string()]
        );
        assert_eq!(
            release_sources(DEFAULT_NEO_REPO, true),
            vec![DEFAULT_NEO_REPO.to_string(), BACKUP_NEO_REPO.to_string()]
        );
        assert_eq!(
            release_sources("https://example.com/team/larp", false),
            vec!["https://example.com/team/larp".to_string()]
        );
        assert!(asset_is_windows("larp-v1.3.1-windows-nvidia-full.zip"));
        assert!(!asset_is_windows("larp-v1.3.1-linux-full.zip"));
        assert!(!asset_is_windows("larp-v1.3.1-linux-windows-full.zip"));
        assert!(asset_is_linux("larp-v1.3.1-linux-full.zip"));
        assert!(!asset_is_linux("larp-v1.3.1-windows-full.zip"));
        assert_eq!(version_tuple("v2.3.0"), Some((2, 3, 0)));
        assert_eq!(version_tuple("2.4.1-beta.1"), Some((2, 4, 1)));
        assert!(launcher_asset_matches(
            "larp-launcher-v2.4.0-linux-x86_64.zip"
        ));
        assert!(is_dittosr_archive("dittosr.zip"));
        assert!(!is_dittosr_archive("dittosr-source.zip"));
        assert_eq!(versions_storage_root(""), versions_dir());
        assert_eq!(
            versions_dir_for_setting("/mnt/games/LARP", false),
            PathBuf::from("/mnt/games/LARP/regular")
        );
        assert_eq!(
            versions_dir_for_setting("/mnt/games/LARP", true),
            PathBuf::from("/mnt/games/LARP/neo")
        );
        let windows_cmd = windows_script_command(
            Path::new(r"C:\Program Files\Larp City\series-x.cmd"),
            &[r"C:\Games\Game\game_scarlett_master.exe".into()],
        );
        assert_eq!(windows_cmd[1..5], ["/D", "/S", "/C", "call"]);
        assert_eq!(windows_cmd[5], r"C:\Program Files\Larp City\series-x.cmd");
        assert_eq!(windows_cmd[6], r"C:\Games\Game\game_scarlett_master.exe");
        assert_eq!(fmt_date("2026-12-07T17:31:00Z"), "07 Dec 2026");
        assert_eq!(fmt_size(133_537_186), "127 MB");
        assert!(
            ge_proton_fixed("GE-Proton11-16")
                && ge_proton_fixed("GE-Proton12-1")
                && !ge_proton_fixed("GE-Proton11-3")
                && !ge_proton_fixed("Proton 9.0")
        );
        let (e, errs) = parse_env("A=1\nexport B=\"x y\"\n# c\nbad line\n1X=2");
        assert_eq!(
            e,
            vec![("A".into(), "1".into()), ("B".into(), "x y".into())]
        );
        assert_eq!(errs.len(), 2);
        assert_eq!(safe_dir_name("v1.2.6-linux-rc.2"), "v1.2.6-linux-rc.2");
        assert_eq!(
            parse_build_version_text("# LARP build\nversion = v1.3.1-linux-rc.4\n"),
            Some("v1.3.1-linux-rc.4".into())
        );
        assert_eq!(
            parse_build_version_text("LARP 1.4.0\n"),
            Some("1.4.0".into())
        );
        assert_eq!(
            clean_notes("> [!WARNING]\n> - hi **x**"),
            "Warning:\n• hi x"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn inspect_existing_linux_installation_reads_build_file() {
        let root = std::env::temp_dir().join(format!(
            "larp-existing-install-test-{}-{}",
            now_secs(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("linux")).unwrap();
        fs::write(root.join("linux/run.sh"), "#!/bin/sh\n").unwrap();
        fs::write(root.join("build.txt"), "version=v9.8.7-custom\n").unwrap();
        let info = inspect_existing_installation(&root).unwrap();
        assert_eq!(info.root_dir, fs::canonicalize(&root).unwrap());
        assert!(!info.neo);
        assert_eq!(info.build_version.as_deref(), Some("v9.8.7-custom"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn integration_env_keeps_user_lines_and_replaces_managed_block() {
        let root = std::env::temp_dir().join(format!(
            "larp-integration-env-test-{}-{}",
            now_secs(),
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("user.env"),
            "CUSTOM_SETTING=keep\n# BEGIN LARP LAUNCHER INTEGRATIONS\nOLD=1\n# END LARP LAUNCHER INTEGRATIONS\n",
        )
        .unwrap();

        sync_windows_integrations(
            &root,
            IntegrationSelection {
                streamline: true,
                optiscaler: false,
                mfg_unlocker: true,
                dittosr: false,
            },
        )
        .unwrap();
        let enabled = fs::read_to_string(root.join("user.env")).unwrap();
        assert!(enabled.contains("CUSTOM_SETTING=keep"));
        assert!(enabled.contains("LARP_FG_BACKEND=streamline"));
        assert!(enabled.contains("LARP_MFG_UNLOCKER=1"));
        assert!(!enabled.contains("OLD=1"));

        sync_windows_integrations(&root, IntegrationSelection::default()).unwrap();
        let disabled = fs::read_to_string(root.join("user.env")).unwrap();
        assert!(disabled.contains("CUSTOM_SETTING=keep"));
        assert!(!disabled.contains("LARP_FG_BACKEND"));
        assert!(!disabled.contains("LARP_MFG_UNLOCKER"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dittosr_installs_runtime_files_and_preserves_ini_on_update() {
        let root = std::env::temp_dir().join(format!(
            "larp-dittosr-install-test-{}-{}",
            now_secs(),
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("DittoSR.zip");
        let file = File::create(&archive).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("build/amd_fidelityfx_dx12.dll", options)
            .unwrap();
        zip.write_all(b"ditto dll").unwrap();
        zip.start_file("build/amd_fidelityfx_vk.dll", options)
            .unwrap();
        zip.write_all(b"ditto vk dll").unwrap();
        zip.start_file("build/dittosr.ini", options).unwrap();
        zip.write_all(b"sharpness=0.8\n").unwrap();
        zip.finish().unwrap();

        let backup = root.join("backup");
        let progress = |_: &str, _: u64, _: u64| {};
        install_dittosr(&archive, &root, &backup, &progress).unwrap();
        let target = root.join("bin").join("dittosr");
        assert_eq!(
            fs::read(target.join("amd_fidelityfx_dx12.dll")).unwrap(),
            b"ditto dll"
        );
        assert!(target.join("amd_fidelityfx_vk.dll").is_file());
        fs::write(target.join("dittosr.ini"), "sharpness=0.2\n").unwrap();

        install_dittosr(&archive, &root, &backup, &progress).unwrap();
        assert_eq!(
            fs::read_to_string(target.join("dittosr.ini")).unwrap(),
            "sharpness=0.2\n"
        );
        assert!(backup.join("bin/dittosr/amd_fidelityfx_dx12.dll").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runtime_checksum_sidecars_are_selected_and_linux_layers_are_opt_in() {
        let assets = vec![
            serde_json::json!({
                "name": "runtime.zip",
                "browser_download_url": "https://example.invalid/runtime.zip",
                "size": 12
            }),
            serde_json::json!({
                "name": "runtime.zip.sha256",
                "browser_download_url": "https://example.invalid/runtime.zip.sha256"
            }),
        ];
        let checksum = sidecar_url("runtime.zip", &assets).expect("sidecar");
        assert_eq!(checksum, "https://example.invalid/runtime.zip.sha256");
        let parsed = parse_asset_with_checksum(&assets[0], Some(checksum));
        assert!(parsed.sha256.is_empty());
        assert!(!parsed.checksum_url.is_empty());

        if !cfg!(windows) {
            let mut cfg = Config::default();
            cfg.third_party_integrations = true;
            cfg.mangohud_enabled = true;
            cfg.vkbasalt_enabled = true;
            let (env, errors) = build_env(&cfg);
            assert!(errors.is_empty());
            assert_eq!(env_get(&env, "MANGOHUD").as_deref(), Some("1"));
            assert_eq!(env_get(&env, "ENABLE_VKBASALT").as_deref(), Some("1"));
        }
    }

    #[test]
    #[ignore]
    fn copy_and_update_matches_fresh_install() {
        let tmp = std::env::temp_dir().join(format!("larp-test-{}", now_secs()));
        std::env::set_var("XDG_DATA_HOME", &tmp);
        let rels: Vec<Release> = match std::env::var("LARP_TEST_RELEASES") {
            Ok(f) => {
                serde_json::from_str::<Vec<serde_json::Value>>(&fs::read_to_string(f).unwrap())
                    .unwrap()
                    .iter()
                    .filter_map(|r| parse_release(r, false))
                    .collect()
            }
            Err(_) => fetch_releases(DEFAULT_REPO).unwrap(),
        };
        let old = rels
            .iter()
            .find(|r| r.tag == "v1.2.4-linux")
            .expect("old")
            .clone();
        let new = rels
            .iter()
            .find(|r| r.tag == "v1.2.6-linux-rc.2")
            .expect("new")
            .clone();
        assert!(
            new.update.is_some(),
            "new release should have an update zip"
        );
        let noop = |_: &str, _: u64, _: u64| {};
        let cancel = AtomicBool::new(false);

        assert!(install(&old, None, &noop, &cancel).is_ok());
        let base = installed_versions()
            .into_iter()
            .find(|i| i.meta.tag == old.tag)
            .unwrap();
        // user data and leftovers inside the base folder
        fs::write(base.root_dir.join("options.ini"), "user=1").unwrap();
        fs::write(base.root_dir.join("controls.ini"), "mine=1").unwrap();
        fs::write(base.root_dir.join("linux/stale.txt"), "x").unwrap();
        fs::write(base.root_dir.join("bin/shader-replace/old.dxil"), "x").unwrap();
        fs::write(base.root_dir.join("bin/custom.dll"), "x").unwrap();
        fs::create_dir_all(base.root_dir.join("bin/shader-replace/heap-1")).unwrap();
        fs::write(
            base.root_dir.join("bin/shader-replace/heap-1/old2.dxil"),
            "x",
        )
        .unwrap();

        let stages = Mutex::new(BTreeSet::new());
        let rec = |s: &str, _: u64, _: u64| {
            stages.lock().unwrap().insert(s.to_string());
        };
        assert!(install(&new, Some(&base), &rec, &cancel).is_ok());
        println!("stages: {:?}", stages.lock().unwrap());
        let copy = installed_versions()
            .into_iter()
            .find(|i| i.meta.tag == new.tag)
            .unwrap();
        assert_eq!(copy.meta.copied_from, old.tag);
        assert_eq!(
            fs::read_to_string(copy.root_dir.join("options.ini")).unwrap(),
            "user=1"
        );
        assert_eq!(
            fs::read_to_string(copy.root_dir.join("controls.ini")).unwrap(),
            "mine=1"
        );
        assert!(!copy.root_dir.join("linux/stale.txt").exists());
        assert!(!copy.root_dir.join("bin/shader-replace/old.dxil").exists());
        assert!(!copy.root_dir.join("bin/shader-replace/heap-1").exists());
        assert!(copy.root_dir.join("bin/custom.dll").exists());
        assert!(
            base.root_dir.join("linux/stale.txt").exists(),
            "base must stay untouched"
        );

        // A fresh install of the new release must match the copy except for the user's files.
        let mut fresh_rel = new.clone();
        fresh_rel.tag = "fresh-new".into();
        assert!(install(&fresh_rel, None, &noop, &cancel).is_ok());
        let fresh = installed_versions()
            .into_iter()
            .find(|i| i.meta.tag == "fresh-new")
            .unwrap();
        let mut a = hash_tree(&copy.root_dir);
        let mut b = hash_tree(&fresh.root_dir);
        for k in ["options.ini", "controls.ini", "bin/custom.dll", "BUILD.txt"] {
            a.remove(k);
            b.remove(k);
        }
        let only_a: Vec<_> = a.keys().filter(|k| !b.contains_key(*k)).collect();
        let only_b: Vec<_> = b.keys().filter(|k| !a.contains_key(*k)).collect();
        let differ: Vec<_> = a
            .iter()
            .filter(|(k, v)| b.get(*k).map(|x| x != *v).unwrap_or(false))
            .map(|(k, _)| k)
            .collect();
        println!("only in copy: {only_a:?}\nonly in fresh: {only_b:?}\ndiffering: {differ:?}");
        assert!(only_a.is_empty() && only_b.is_empty() && differ.is_empty());

        // Cancel leaves nothing behind.
        let c2 = AtomicBool::new(true);
        let mut r3 = new.clone();
        r3.tag = "cancelme".into();
        assert!(matches!(
            install(&r3, Some(&base), &noop, &c2),
            Err(InstallError::Cancelled)
        ));
        let leftovers: Vec<_> = fs::read_dir(versions_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        println!("dirs: {leftovers:?}");
        assert!(!leftovers.iter().any(|n| n.contains("cancelme")));
        let _ = fs::remove_dir_all(&tmp);
    }
}
