mod achievement_icons;
mod achievements;
mod core;

use crate::core::*;
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Margin, RichText, Sense,
    Stroke, TextStyle, UiBuilder, Vec2,
};
use image::ImageReader;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Cursor, Read};
#[cfg(unix)]
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BUNDLED_ACHIEVEMENTS_DLL: &[u8] = include_bytes!("../assets/achievements.dll");
const FLUXER_LOGO_PNG: &[u8] = include_bytes!("../assets/fluxer-logo.png");
const GITHUB_LOGO_PNG: &[u8] = include_bytes!("../assets/github-logo.png");

const BG: Color32 = Color32::from_rgb(0x23, 0x25, 0x27);
const SIDE: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x1d);
const PANEL: Color32 = Color32::from_rgb(0x2e, 0x30, 0x33);
const PANEL2: Color32 = Color32::from_rgb(0x38, 0x3b, 0x3f);
const BORDER: Color32 = Color32::from_rgb(0x4a, 0x4d, 0x52);
const TEXT: Color32 = Color32::from_rgb(0xec, 0xeb, 0xe8);
const MUTED: Color32 = Color32::from_rgb(0xa2, 0xa6, 0xac);
const GREEN: Color32 = Color32::from_rgb(0x3c, 0x85, 0x27);
const MINT: Color32 = Color32::from_rgb(0x49, 0xd3, 0xa6);
const BLUE: Color32 = Color32::from_rgb(0x2d, 0x7d, 0xd2);
const RED: Color32 = Color32::from_rgb(0xb3, 0x41, 0x2f);
const SEL: Color32 = Color32::from_rgb(0x3f, 0x4d, 0x3b);
const OK: Color32 = Color32::from_rgb(0x7f, 0xc1, 0x6a);
const WARN: Color32 = Color32::from_rgb(0xe0, 0xb2, 0x52);
const MODERN_BG: Color32 = Color32::from_rgb(0x10, 0x18, 0x20);
const MODERN_SIDE: Color32 = Color32::from_rgb(0x0d, 0x14, 0x1b);
const MODERN_PANEL: Color32 = Color32::from_rgb(0x18, 0x26, 0x31);
const MODERN_PANEL2: Color32 = Color32::from_rgb(0x21, 0x34, 0x40);
const MODERN_BORDER: Color32 = Color32::from_rgb(0x36, 0x55, 0x63);

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Play,
    Versions,
    Saves,
    Runtimes,
    Mods,
    Achievements,
    Settings,
    GameSettings,
    Logs,
    Info,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Play,
    Setup,
}

#[derive(Clone, Copy)]
enum PickTarget {
    GameDir,
    GameFile,
    Proton,
    MfgFile,
    ConfigImport,
    SavesImport,
    SavesImportTo,
    ModFile,
    VersionsPath,
    ExistingInstall,
}

enum Msg {
    Releases(String, Result<(Vec<Release>, String), String>),
    InstalledSizes(Vec<(PathBuf, u64)>),
    LauncherCheck(Result<Option<LauncherUpdate>, String>),
    LauncherUpdated(Result<(), String>),
    InstallDone(String, Result<(), Option<String>>),
    IntegrationsDone(Result<(), Option<String>>),
    Log(String),
    ProcExit {
        id: u64,
        code: Option<i32>,
        signal: Option<i32>,
    },
    Picked(PickTarget, Result<Option<String>, String>),
}

enum Dialog {
    Alert(String, String),
    ConfirmStop,
    ConfirmUninstall(String),
    ConfirmRestoreSave(PathBuf),
    ImportExisting,
    SetupFirst,
    FirstRunSetup,
    ConfirmQuit(String),
}

enum Act {
    Goto(Page),
    Play,
    RunSetup(bool),
    Refresh,
    Install,
    InstallIntegrations,
    InstallRuntime(RuntimeKind),
    CancelInstall,
    UseVersion(String),
    LaunchVersion(String),
    Uninstall(String),
    OpenVersion(String),
    ReleasePage(String),
    Browse(PickTarget),
    Rescan,
    ClearLog,
    CopyLog,
    OpenPlayLog,
    OpenDataDir,
    OpenVersionsDir,
    OpenUrl(String),
    InstallMfg,
    ReloadGameSettings,
    SaveGameSettings,
    OpenGameSettings,
    ExportConfig,
    ExportSaves,
    ImportSaves,
    LoadSavesTo,
    CreateSaveSnapshot,
    RestoreSave(PathBuf),
    DeleteSaveSnapshot(PathBuf),
    SendSaveSnapshot {
        archive: PathBuf,
        destination_tag: String,
    },
    SelectSaveVersion(String),
    OpenSaves,
    OpenSaveExports,
    ToggleMod(PathBuf),
    RemoveMod(PathBuf),
    OpenMods,
    InstallAchievements,
    OpenAchievementsDir,
    SetNeo(bool),
    CheckLauncherUpdate,
    ApplyLauncherUpdate,
    InstallLauncherToLocalBin,
}

#[derive(Clone, Copy)]
enum RuntimeKind {
    OptiScaler,
    Streamline,
    MfgUnlocker,
    Fsr4,
    XeSs,
    DittoSr,
    Dlss,
}

#[derive(Clone)]
struct ImportCandidate {
    label: String,
    tag: String,
}

struct ExistingImportDraft {
    info: ExistingInstallationInfo,
    candidates: Vec<ImportCandidate>,
    selected: usize,
    tag: String,
    name: String,
}

struct InstallJob {
    tag: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<(String, u64, u64)>>,
    started: Instant,
}

struct Running {
    id: u64,
    pid: i32,
    kind: Kind,
    tag: String,
    started: Instant,
    stop_at: Arc<AtomicU64>,
}

#[derive(Clone, Copy, Default)]
struct AchievementProgress {
    percent: u8,
    unlocked_at: u64,
}

struct AchievementToast {
    id: u32,
    until: Instant,
}

struct App {
    ctx: egui::Context,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    cfg: Config,
    saved: Config,
    page: Page,
    releases: Vec<Release>,
    rel_status: (String, bool),
    fetching: bool,
    installed: Vec<Installed>,
    installed_sizes: HashMap<PathBuf, u64>,
    size_scan_pending: bool,
    install_pick: String,
    base_pick: Option<String>,
    last_target: String,
    job: Option<InstallJob>,
    running: Option<Running>,
    next_id: u64,
    play_status: String,
    log: String,
    protons: Vec<ProtonInstall>,
    proton_custom: bool,
    picking: bool,
    dialog: Option<Dialog>,
    allow_close: bool,
    umu_found: bool,
    umu_checked: Instant,
    gpu: GpuInfo,
    game_settings_text: String,
    game_settings_target: String,
    game_settings_saved_text: String,
    game_settings_status: String,
    game_settings_warning: String,
    save_load_target: String,
    launcher_update: Option<LauncherUpdate>,
    launcher_update_status: String,
    launcher_install_status: String,
    launcher_checking: bool,
    launcher_updating: bool,
    repository_warning: String,
    release_source: String,
    existing_import: Option<ExistingImportDraft>,
    achievement_progress: BTreeMap<u32, AchievementProgress>,
    achievement_next_scan: Instant,
    achievement_quiet_until: Option<Instant>,
    achievement_toast: Option<AchievementToast>,
    achievement_status: String,
    achievement_icon_paths: HashMap<u32, Option<PathBuf>>,
    achievement_textures: HashMap<(u32, bool), egui::TextureHandle>,
    fluxer_logo_texture: Option<egui::TextureHandle>,
    github_logo_texture: Option<egui::TextureHandle>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fmt_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "calculating…".into();
    }
    let seconds = seconds.round() as u64;
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, (seconds / 60) % 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

fn fmt_playtime(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, (seconds / 60) % 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

fn read_achievement_progress(path: &PathBuf) -> BTreeMap<u32, AchievementProgress> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let mut progress = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some((id_text, percent_text)) = fields.get(0).zip(fields.get(1)) else {
            continue;
        };
        let (Ok(id), Ok(percent)) = (id_text.parse::<u32>(), percent_text.parse::<u16>()) else {
            continue;
        };
        if id == 0 || id > 4096 {
            continue;
        }
        let unlocked_at = fields
            .get(2)
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        progress.insert(
            id,
            AchievementProgress {
                percent: percent.min(100) as u8,
                unlocked_at,
            },
        );
    }
    progress
}

fn is_managed_achievement_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("achievements.dll")
        || name.eq_ignore_ascii_case("achievements.dll.disabled")
}

fn achievement_medal(ui: &mut egui::Ui, size: f32, unlocked: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = size * 0.34;
    let gold = if unlocked {
        Color32::from_rgb(0xf0, 0xb9, 0x4f)
    } else {
        MUTED.gamma_multiply(0.55)
    };
    painter.circle_filled(center, radius, gold);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.5_f32, TEXT.gamma_multiply(0.75)),
    );
    painter.text(
        center + Vec2::new(0.0, 1.0),
        Align2::CENTER_CENTER,
        "★",
        FontId::proportional(size * 0.34),
        if unlocked { PANEL } else { SIDE },
    );
}

fn achievement_lock(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let lock_color = MUTED.gamma_multiply(0.72);
    let shackle_center = center + Vec2::new(0.0, -size * 0.08);
    let shackle_radius = size * 0.22;
    let shackle_points = (0..=20)
        .map(|step| {
            let angle = std::f32::consts::PI - std::f32::consts::PI * (step as f32 / 20.0);
            shackle_center + Vec2::new(shackle_radius * angle.cos(), -shackle_radius * angle.sin())
        })
        .collect();
    painter.add(egui::Shape::line(
        shackle_points,
        Stroke::new((size * 0.07).max(2.0), lock_color),
    ));
    let body = egui::Rect::from_center_size(
        center + Vec2::new(0.0, size * 0.14),
        Vec2::new(size * 0.58, size * 0.44),
    );
    painter.rect_filled(
        body,
        CornerRadius::same((size * 0.08).round() as u8),
        lock_color,
    );
    let keyhole = center + Vec2::new(0.0, size * 0.14);
    painter.circle_filled(keyhole, size * 0.045, SIDE);
    painter.line_segment(
        [
            keyhole + Vec2::new(0.0, size * 0.035),
            keyhole + Vec2::new(0.0, size * 0.11),
        ],
        Stroke::new((size * 0.045).max(1.0), SIDE),
    );
}

fn show_achievement_icon(
    ui: &mut egui::Ui,
    texture: Option<egui::TextureHandle>,
    size: f32,
    unlocked: bool,
) {
    if let Some(texture) = texture {
        ui.add(
            egui::Image::from_texture(&texture)
                .fit_to_exact_size(Vec2::splat(size))
                .corner_radius(6),
        );
    } else {
        achievement_medal(ui, size, unlocked);
    }
}

fn take_utf8(pending: &mut Vec<u8>, last: bool) -> String {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let s = s.to_string();
            pending.clear();
            s
        }
        Err(e) if e.error_len().is_none() && !last => {
            let valid = e.valid_up_to();
            let s = String::from_utf8_lossy(&pending[..valid]).into_owned();
            pending.drain(..valid);
            s
        }
        Err(_) => {
            let s = String::from_utf8_lossy(pending).into_owned();
            pending.clear();
            s
        }
    }
}

fn setup_style(ctx: &egui::Context, neo: bool, modern: bool) {
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(26.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.5, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.5, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();
    style.spacing.item_spacing = if modern {
        Vec2::new(10.0, 9.0)
    } else {
        Vec2::new(8.0, 8.0)
    };
    style.spacing.button_padding = if modern {
        Vec2::new(15.0, 8.0)
    } else {
        Vec2::new(14.0, 7.0)
    };
    style.spacing.interact_size.y = if modern { 32.0 } else { 30.0 };
    let v = &mut style.visuals;
    v.panel_fill = if modern { MODERN_BG } else { BG };
    v.window_fill = if modern { MODERN_PANEL } else { PANEL };
    v.extreme_bg_color = if modern { MODERN_PANEL } else { PANEL };
    v.faint_bg_color = if modern { MODERN_PANEL } else { PANEL };
    v.window_stroke = Stroke::new(1.0_f32, if modern { MODERN_BORDER } else { BORDER });
    let accent = if neo {
        BLUE
    } else if modern {
        MINT
    } else {
        GREEN
    };
    let selection = if neo {
        Color32::from_rgb(0x1e, 0x4f, 0x78)
    } else if modern {
        Color32::from_rgb(0x1d, 0x4b, 0x46)
    } else {
        SEL
    };
    let status = if neo {
        Color32::from_rgb(0x6f, 0xb7, 0xff)
    } else if modern {
        MINT
    } else {
        OK
    };
    v.selection.bg_fill = selection;
    v.selection.stroke = Stroke::new(1.0_f32, status);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0_f32, if modern { MODERN_BORDER } else { BORDER });
    let r = CornerRadius::same(if modern { 5 } else { 3 });
    for (w, fill, text) in [
        (
            &mut v.widgets.inactive,
            if modern { MODERN_PANEL2 } else { PANEL2 },
            TEXT,
        ),
        (
            &mut v.widgets.hovered,
            if modern { MODERN_BORDER } else { BORDER },
            Color32::WHITE,
        ),
        (&mut v.widgets.active, selection, Color32::WHITE),
        (
            &mut v.widgets.open,
            if modern { MODERN_PANEL2 } else { PANEL2 },
            TEXT,
        ),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = r;
        w.fg_stroke = Stroke::new(1.0_f32, text);
    }
    v.widgets.inactive.bg_stroke =
        Stroke::new(1.0_f32, if modern { MODERN_BORDER } else { BORDER });
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    ctx.set_style(style);
}

fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text))
}

fn color_button(
    ui: &mut egui::Ui,
    text: RichText,
    fill: Color32,
    enabled: bool,
    min: Vec2,
) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(text.color(Color32::WHITE))
            .fill(fill)
            .min_size(min),
    )
}

fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(MUTED).size(12.5)
}

fn setting_entry(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(['#', ';', '[']) {
        return None;
    }
    let (left, right) = trimmed.split_once('=')?;
    let key = left
        .trim()
        .strip_prefix("export ")
        .unwrap_or(left.trim())
        .trim();
    let value = right.split([';', '#']).next()?.trim();
    (!key.is_empty()).then_some((key, value))
}

/// Render a value for the Linux environment file.  That file is sourced by
/// bash, so a space after `=` turns `KEY= value` into an assignment followed
/// by a command.  Values that contain whitespace are quoted instead.
fn linux_env_value(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | ':'))
    {
        value.to_owned()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn card_frame(modern: bool) -> egui::Frame {
    egui::Frame::NONE
        .fill(if modern { MODERN_PANEL } else { PANEL })
        .stroke(if modern {
            Stroke::new(1.0_f32, MODERN_BORDER)
        } else {
            Stroke::NONE
        })
        .inner_margin(if modern { 16 } else { 12 })
        .corner_radius(if modern { 8 } else { 4 })
}

fn page_heading(ui: &mut egui::Ui, title: &str, subtitle: &str, accent: Color32, modern: bool) {
    if modern {
        ui.horizontal(|ui| {
            let (bar, _) = ui.allocate_exact_size(Vec2::new(4.0, 40.0), Sense::hover());
            ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(27.0).strong());
                ui.label(muted(subtitle));
            });
        });
    } else {
        ui.label(RichText::new(title).size(26.0).strong());
        ui.label(muted(subtitle));
    }
    ui.add_space(14.0);
}

fn badge(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    ui.label(
        RichText::new(text.into())
            .color(color)
            .strong()
            .background_color(color.gamma_multiply(0.16))
            .text_style(TextStyle::Small),
    );
}

fn runtime_row(
    ui: &mut egui::Ui,
    title: &str,
    badge_text: &str,
    status_color: Color32,
    summary: &str,
    requirements: &str,
    project_url: &str,
    enabled: Option<&mut bool>,
    enable_allowed: bool,
    install_action: Option<Act>,
    install_allowed: bool,
    acts: &mut Vec<Act>,
) {
    let disabled_row = enabled.is_none();
    let modern = ui.style().visuals.panel_fill == MODERN_BG;
    egui::Frame::NONE
        .fill(if disabled_row {
            if modern {
                MODERN_SIDE
            } else {
                SIDE
            }
        } else if modern {
            MODERN_PANEL
        } else {
            PANEL
        })
        .stroke(Stroke::new(
            1.0_f32,
            if disabled_row {
                if modern {
                    MODERN_BORDER.gamma_multiply(0.55)
                } else {
                    BORDER.gamma_multiply(0.55)
                }
            } else if modern {
                MODERN_BORDER
            } else {
                BORDER
            },
        ))
        .inner_margin(if modern {
            Margin::symmetric(14, 12)
        } else {
            Margin::symmetric(12, 10)
        })
        .corner_radius(if modern { 12 } else { 8 })
        .show(ui, |ui| {
            // Keep system/unavailable rows aligned with selectable rows. A
            // disabled checkbox is intentional: it preserves the same left
            // gutter while making it clear that the entry cannot be enabled.
            ui.set_min_height(70.0);
            ui.horizontal(|ui| {
                let selectable = !disabled_row;
                if let Some(value) = enabled {
                    ui.add_enabled(enable_allowed, egui::Checkbox::without_text(value));
                } else {
                    let mut placeholder = false;
                    ui.add_enabled(false, egui::Checkbox::without_text(&mut placeholder));
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let title = RichText::new(title)
                            .size(16.0)
                            .strong()
                            .color(if selectable {
                                TEXT
                            } else {
                                MUTED.gamma_multiply(0.72)
                            });
                        ui.label(title);
                        badge(
                            ui,
                            badge_text,
                            if disabled_row {
                                MUTED.gamma_multiply(0.72)
                            } else {
                                status_color
                            },
                        );
                    });
                    if selectable {
                        ui.label(summary);
                    } else {
                        ui.label(RichText::new(summary).color(MUTED.gamma_multiply(0.72)));
                    }
                    ui.label(if disabled_row {
                        RichText::new(requirements).color(MUTED.gamma_multiply(0.58))
                    } else {
                        muted(requirements)
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(action) = install_action {
                        if ui
                            .add_enabled(install_allowed, egui::Button::new("Install"))
                            .clicked()
                        {
                            acts.push(action);
                        }
                    }
                    if !project_url.is_empty() && button(ui, "Source").clicked() {
                        acts.push(Act::OpenUrl(project_url.to_owned()));
                    }
                });
            });
        });
    ui.add_space(8.0);
}

// Kept for the legacy page implementation below while the modern runtime
// list uses `runtime_row` with per-runtime controls.
fn runtime_card(
    ui: &mut egui::Ui,
    title: &str,
    status: &str,
    status_color: Color32,
    summary: &str,
    requirements: &str,
    project_url: &str,
    acts: &mut Vec<Act>,
) {
    runtime_row(
        ui,
        title,
        status,
        status_color,
        summary,
        requirements,
        project_url,
        None,
        false,
        None,
        false,
        acts,
    );
}

fn page_frame(bottom: i8, modern: bool) -> egui::Frame {
    egui::Frame::NONE
        .fill(if modern { MODERN_BG } else { BG })
        .inner_margin(Margin {
            left: if modern { 32 } else { 36 },
            right: if modern { 32 } else { 36 },
            top: if modern { 24 } else { 28 },
            bottom,
        })
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        let cfg = load_config();
        let achievement_progress = read_achievement_progress(&achievements_progress_path());
        setup_style(&cc.egui_ctx, cfg.neo_enabled, cfg.modern_ui);
        cleanup_partials_for_path(&cfg.versions_path);
        let mut app = App {
            ctx: cc.egui_ctx.clone(),
            tx,
            rx,
            saved: cfg.clone(),
            proton_custom: false,
            cfg,
            page: Page::Play,
            releases: Vec::new(),
            rel_status: (String::new(), false),
            fetching: false,
            installed: Vec::new(),
            installed_sizes: HashMap::new(),
            size_scan_pending: false,
            install_pick: String::new(),
            base_pick: None,
            last_target: String::new(),
            job: None,
            running: None,
            next_id: 1,
            play_status: String::new(),
            log: String::new(),
            protons: Vec::new(),
            picking: false,
            dialog: None,
            allow_close: false,
            umu_found: true,
            umu_checked: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
            gpu: detect_gpu(),
            game_settings_text: String::new(),
            game_settings_target: String::new(),
            game_settings_saved_text: String::new(),
            game_settings_status: String::new(),
            game_settings_warning: String::new(),
            save_load_target: String::new(),
            launcher_update: None,
            launcher_update_status: "Checking for launcher updates…".into(),
            launcher_install_status: String::new(),
            launcher_checking: false,
            launcher_updating: false,
            repository_warning: String::new(),
            release_source: String::new(),
            existing_import: None,
            achievement_progress,
            achievement_next_scan: Instant::now(),
            achievement_quiet_until: None,
            achievement_toast: None,
            achievement_status: String::new(),
            achievement_icon_paths: HashMap::new(),
            achievement_textures: HashMap::new(),
            fluxer_logo_texture: None,
            github_logo_texture: None,
        };
        if let Ok(text) = std::fs::read_to_string(releases_cache()) {
            if let Ok(c) = serde_json::from_str::<ReleaseCache>(&text) {
                if c.repo == app.active_repo()
                    && c.platform == platform_label()
                    && (c.gpu.is_empty() || c.gpu == app.gpu.vendor)
                {
                    app.releases = c.releases;
                    app.release_source = c.source;
                    if c.repo != app.active_repo() {
                        app.repository_warning = format!(
                            "The release repository changed since the saved release list was downloaded. Refresh before installing."
                        );
                    }
                    app.rel_status = ("Saved list. Checking for new releases…".into(), false);
                }
            }
        }
        app.refresh_installed();
        app.rescan_protons();
        app.refresh_releases();
        app.check_launcher_update();
        if !app.cfg.setup_completed {
            app.dialog = Some(Dialog::FirstRunSetup);
        }
        app
    }

    // ---------------------------------------------------------------- data

    fn save(&mut self) {
        if self.cfg != self.saved {
            if let Err(e) = save_config(&self.cfg) {
                self.log_line(&format!("[launcher] Could not save settings: {e}\n"));
            }
            self.saved = self.cfg.clone();
        }
    }

    fn active_repo(&self) -> String {
        if self.cfg.neo_enabled {
            self.cfg.neo_repo.trim().to_string()
        } else {
            self.cfg.repo.trim().to_string()
        }
    }

    fn is_neo(&self) -> bool {
        self.cfg.neo_enabled
    }

    fn mods_supported(&self) -> bool {
        !(cfg!(windows) && self.is_neo())
    }

    fn achievements_supported(&self) -> bool {
        !self.is_neo()
    }

    fn achievement_dll_for(&self, installed: &Installed) -> PathBuf {
        mods_dir_for(&installed.root_dir).join("achievements.dll")
    }

    fn achievement_disabled_dll_for(&self, installed: &Installed) -> PathBuf {
        mods_dir_for(&installed.root_dir).join("achievements.dll.disabled")
    }

    fn achievements_installed_for(&self, installed: &Installed) -> bool {
        self.achievement_dll_for(installed).is_file()
            || self.achievement_disabled_dll_for(installed).is_file()
    }

    fn achievements_active_for(&self, installed: &Installed) -> bool {
        self.achievements_supported()
            && self.cfg.achievements_enabled
            && self.achievement_dll_for(installed).is_file()
    }

    fn achievement_icon_path(&mut self, id: u32) -> Option<PathBuf> {
        if let Some(path) = self.achievement_icon_paths.get(&id) {
            return path.clone();
        }
        let mut directories = vec![
            achievements_dir().join("pack").join("icons"),
            achievements_dir().join("icons"),
        ];
        // Older Linux achievement installs use LARP_DATA_DIR rather than the
        // launcher's shared ACH_DIR. Keep their local content pack visible.
        let legacy_data = data_home().join("larp").join("data").join("achievements");
        directories.push(legacy_data.join("pack").join("icons"));
        directories.push(legacy_data.join("icons"));
        for installed in &self.installed {
            let mods = mods_dir_for(&installed.root_dir);
            directories.push(mods.join("achievements").join("icons"));
            directories.push(mods.join("icons"));
        }
        let path = directories.into_iter().find_map(|directory| {
            ["png", "jpg", "jpeg", "webp", "bmp"]
                .into_iter()
                .map(|extension| directory.join(format!("{id}.{extension}")))
                .find(|candidate| candidate.is_file())
        });
        if let Some(path) = &path {
            self.achievement_icon_paths.insert(id, Some(path.clone()));
        }
        path
    }

    fn achievement_icon_available(&mut self, id: u32) -> bool {
        self.achievement_icon_path(id).is_some() || achievement_icons::bytes(id).is_some()
    }

    fn achievement_texture(
        &mut self,
        ctx: &egui::Context,
        id: u32,
        unlocked: bool,
    ) -> Option<egui::TextureHandle> {
        let cache_key = (id, unlocked);
        if let Some(texture) = self.achievement_textures.get(&cache_key) {
            return Some(texture.clone());
        }
        let bytes = self
            .achievement_icon_path(id)
            .and_then(|path| fs::read(path).ok())
            .or_else(|| achievement_icons::bytes(id).map(ToOwned::to_owned))?;
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut decoded = reader.decode().ok()?.to_rgba8();
        let (width, height) = (decoded.width(), decoded.height());
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            return None;
        }
        if !unlocked {
            for pixel in decoded.chunks_exact_mut(4) {
                let gray = (u16::from(pixel[0]) * 299
                    + u16::from(pixel[1]) * 587
                    + u16::from(pixel[2]) * 114)
                    / 1000;
                let gray = gray as u8;
                pixel[0] = gray;
                pixel[1] = gray;
                pixel[2] = gray;
            }
        }
        let color_image =
            ColorImage::from_rgba_unmultiplied([width as usize, height as usize], decoded.as_raw());
        let texture = ctx.load_texture(
            format!(
                "achievement-icon-{id}-{}",
                if unlocked { "color" } else { "grayscale" }
            ),
            color_image,
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
        );
        self.achievement_textures.insert(cache_key, texture.clone());
        Some(texture)
    }

    fn install_achievements(&mut self) {
        if !self.achievements_supported() {
            self.alert(
                "Achievements unavailable",
                "Achievements are available for regular LARP Windows and Linux/Proton builds. LARP Neo is not supported.",
            );
            return;
        }
        let versions = installed_versions_for_path(false, &self.cfg.versions_path);
        if versions.is_empty() {
            self.alert(
                "No regular LARP versions",
                "Install or register a regular LARP version before installing achievements.",
            );
            return;
        }
        let mut installed_count = 0usize;
        let mut errors = Vec::new();
        for installed in versions {
            let mods = mods_dir_for(&installed.root_dir);
            if let Err(error) = fs::create_dir_all(&mods) {
                errors.push(format!("{}: {error}", installed.meta.tag));
                continue;
            }
            let target = self.achievement_dll_for(&installed);
            if target.is_file() {
                let backup_dir = mods.join(".larp-launcher-backup");
                let _ = fs::create_dir_all(&backup_dir);
                let backup = backup_dir.join(format!("achievements.dll.{}.bak", now_secs()));
                let _ = fs::copy(&target, backup);
            }
            let disabled = mods.join("achievements.dll.disabled");
            if disabled.is_file() {
                let _ = fs::remove_file(disabled);
            }
            let result = fs::write(&target, BUNDLED_ACHIEVEMENTS_DLL);
            match result {
                Ok(_) => installed_count += 1,
                Err(error) => errors.push(format!("{}: {error}", installed.meta.tag)),
            }
        }
        self.sync_achievements_state();
        let source_name = "the bundled achievements.dll";
        self.achievement_status =
            format!("Installed {source_name} for {installed_count} regular LARP version(s).");
        self.log_line(&format!(
            "[launcher] Installed {source_name} for {installed_count} regular LARP version(s).\n"
        ));
        if errors.is_empty() {
            self.alert(
                "Achievements installed",
                format!(
                    "Installed {source_name} for {installed_count} version(s).\n\nAll versions use the shared progress folder:\n{}",
                    achievements_dir().display()
                ),
            );
        } else {
            self.alert(
                "Achievements partly installed",
                format!(
                    "Installed for {installed_count} version(s), but some versions failed:\n{}",
                    errors.join("\n")
                ),
            );
        }
    }

    /// The managed DLL must not remain loadable when the Achievements toggle
    /// is off, even if the user has enabled other mods. Rename it to a
    /// reversible `.disabled` name at launch time instead of relying on the
    /// global LARP_NO_MODS switch.
    fn sync_achievements_state(&mut self) {
        if !self.achievements_supported() {
            return;
        }
        let enabled = self.cfg.achievements_enabled;
        let mut errors = Vec::new();
        for installed in &self.installed {
            let active = self.achievement_dll_for(installed);
            let disabled = self.achievement_disabled_dll_for(installed);
            let result = if enabled && !active.exists() && disabled.exists() {
                fs::rename(disabled, active)
            } else if !enabled && active.exists() && !disabled.exists() {
                fs::rename(active, disabled)
            } else {
                Ok(())
            };
            if let Err(error) = result {
                errors.push(format!(
                    "[launcher] Could not sync achievements.dll for {}: {error}\n",
                    installed.meta.tag
                ));
            }
        }
        for error in errors {
            self.log_line(&error);
        }
    }

    fn open_achievements_dir(&mut self) {
        self.open_dir(achievements_dir());
    }

    fn begin_achievement_session(&mut self) {
        self.achievement_progress = read_achievement_progress(&achievements_progress_path());
        self.achievement_quiet_until = Some(Instant::now() + Duration::from_secs(10));
    }

    fn poll_achievements(&mut self) {
        if !self.achievements_supported() {
            return;
        }
        if !self.cfg.achievements_enabled {
            self.achievement_progress = read_achievement_progress(&achievements_progress_path());
            return;
        }
        if Instant::now() < self.achievement_next_scan {
            return;
        }
        self.achievement_next_scan = Instant::now() + Duration::from_millis(400);
        let current = read_achievement_progress(&achievements_progress_path());
        if let Some(until) = self.achievement_quiet_until {
            self.achievement_progress = current;
            if Instant::now() >= until {
                self.achievement_quiet_until = None;
            }
            return;
        }
        let unlocked = current.iter().find_map(|(id, entry)| {
            let before = self
                .achievement_progress
                .get(id)
                .copied()
                .unwrap_or_default();
            (entry.percent >= 100 && before.percent < 100).then_some(*id)
        });
        self.achievement_progress = current;
        if let Some(id) = unlocked {
            self.achievement_toast = Some(AchievementToast {
                id,
                until: Instant::now() + Duration::from_secs(7),
            });
        }
    }

    fn achievement_toast_ui(&mut self, ctx: &egui::Context) {
        let Some((id, until)) = self
            .achievement_toast
            .as_ref()
            .map(|toast| (toast.id, toast.until))
        else {
            return;
        };
        if Instant::now() >= until {
            self.achievement_toast = None;
            return;
        }
        let definition = achievements::definition(id);
        let icon = self.achievement_texture(ctx, id, true);
        egui::Area::new(egui::Id::new("achievement_unlock_toast"))
            .anchor(Align2::RIGHT_TOP, egui::vec2(-24.0, 24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0_f32, WARN))
                    .inner_margin(Margin::symmetric(14, 12))
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_min_width(330.0);
                        ui.horizontal(|ui| {
                            show_achievement_icon(ui, icon, 48.0, true);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Achievement unlocked").strong().color(WARN),
                                );
                                ui.label(
                                    RichText::new(
                                        definition.map(|item| item.name).unwrap_or("Achievement"),
                                    )
                                    .strong(),
                                );
                                if let Some(definition) = definition {
                                    ui.label(muted(definition.description));
                                    ui.label(muted(format!("{}G", definition.gamerscore)));
                                } else {
                                    ui.label(muted(format!("Achievement {id}")));
                                }
                            });
                        });
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn accent(&self) -> Color32 {
        if self.is_neo() {
            BLUE
        } else if self.cfg.modern_ui {
            MINT
        } else {
            GREEN
        }
    }

    /// The platform file that the installed LARP package reads before launch.
    /// Windows keeps this beside the selected build; Linux keeps it in the
    /// user's config directory and uses KEY=value lines.
    fn game_settings_path(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            self.installed_by_tag(&self.cfg.selected_version)
                .map(|installed| installed.root_dir.join("options.ini"))
        } else {
            Some(config_home().join("larp").join("linux.env"))
        }
    }

    fn game_settings_target(&self) -> String {
        self.game_settings_path()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| "<select an installed LARP version>".into())
    }

    fn game_setting_value(&self, windows_key: &str, linux_key: &str) -> Option<String> {
        let wanted = if cfg!(windows) {
            windows_key
        } else {
            linux_key
        };
        self.game_settings_text
            .lines()
            .rev()
            .filter_map(setting_entry)
            .find(|(key, _)| key.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.trim_matches(['"', '\'']).to_string())
    }

    fn set_game_setting_value(&mut self, windows_key: &str, linux_key: &str, value: &str) {
        let wanted = if cfg!(windows) {
            windows_key
        } else {
            linux_key
        };
        let had_trailing_newline = self.game_settings_text.ends_with('\n');
        let mut found = false;
        let mut lines = Vec::new();
        for line in self.game_settings_text.lines() {
            let matches =
                setting_entry(line).is_some_and(|(key, _)| key.eq_ignore_ascii_case(wanted));
            if !matches {
                lines.push(line.to_owned());
                continue;
            }
            found = true;
            if value != "default" {
                let equals = line.find('=').unwrap_or(line.len());
                let comment = line[equals + usize::from(equals < line.len())..]
                    .find([';', '#'])
                    .map(|at| line[equals + 1 + at..].trim());
                let key = line[..equals].trim_end();
                let rendered_value = if cfg!(windows) {
                    value.to_owned()
                } else {
                    linux_env_value(value)
                };
                let mut replaced = if cfg!(windows) {
                    format!("{key} = {rendered_value}")
                } else {
                    format!("{key}={rendered_value}")
                };
                if let Some(comment) = comment {
                    replaced.push(' ');
                    replaced.push_str(comment);
                }
                lines.push(replaced);
            }
        }
        if !found && value != "default" {
            let line = if cfg!(windows) {
                format!("{wanted} = {value}")
            } else {
                format!("{wanted}={}", linux_env_value(value))
            };
            lines.push(line);
        }
        let mut text = lines.join("\n");
        if had_trailing_newline && !text.is_empty() {
            text.push('\n');
        }
        self.game_settings_text = text;
    }

    /// Native DLSS is an NVIDIA runtime.  LARP's Linux AMD path uses its
    /// FidelityFX/FSR runtime instead; leaving `dlss` in linux.env makes the
    /// script select a backend for which AMD has no DLL.  Convert old launcher
    /// selections before launch so an existing config does not silently do
    /// nothing.
    fn repair_amd_linux_game_settings(&mut self) -> bool {
        if cfg!(windows) || self.gpu.vendor != "amd" {
            return true;
        }
        self.ensure_game_settings_loaded();
        let mut changed = false;
        if self
            .game_setting_value("upscaler", "LARP_UPSCALER")
            .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "dlss" | "fsr4"))
        {
            self.set_game_setting_value("upscaler", "LARP_UPSCALER", "fsr");
            changed = true;
        }
        if self
            .game_setting_value("frame_generator", "LARP_FRAME_GENERATOR")
            .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "dlss" | "fsr4"))
        {
            self.set_game_setting_value("frame_generator", "LARP_FRAME_GENERATOR", "fsr");
            changed = true;
        }
        if !changed {
            return true;
        }
        let Some(path) = self.game_settings_path() else {
            return true;
        };
        match fs::write(&path, &self.game_settings_text) {
            Ok(()) => {
                self.game_settings_saved_text = self.game_settings_text.clone();
                self.game_settings_status = format!(
                    "Native DLSS is unavailable on AMD; changed the Linux settings to FSR and saved {}.",
                    path.display()
                );
                self.log_line(&format!(
                    "[launcher] AMD GPU: changed native DLSS selectors to FSR in {}.\n",
                    path.display()
                ));
                true
            }
            Err(error) => {
                self.alert(
                    "Could not repair AMD upscaler settings",
                    format!(
                        "Native DLSS is unavailable on AMD, but the Linux settings file could not be updated:\n{}\n\n{error}",
                        path.display()
                    ),
                );
                false
            }
        }
    }

    fn frame_generation_limited(&self) -> bool {
        let generator = self
            .game_setting_value("frame_generator", "LARP_FRAME_GENERATOR")
            .unwrap_or_default()
            .to_ascii_lowercase();
        matches!(generator.as_str(), "fsr" | "fsr4" | "xess")
    }

    fn enforce_frame_generation_limit(&mut self) {
        if !self.frame_generation_limited() {
            self.game_settings_warning.clear();
            return;
        }
        let current = self
            .game_setting_value("frame_generation", "LARP_FRAME_GENERATION")
            .unwrap_or_default()
            .trim_end_matches('x')
            .parse::<u32>()
            .unwrap_or(0);
        let backend = self
            .game_setting_value("frame_generator", "LARP_FRAME_GENERATOR")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let label = if backend == "xess" {
            "Intel XeFG"
        } else {
            "AMD FSR"
        };
        if current > 2 {
            self.set_game_setting_value("frame_generation", "LARP_FRAME_GENERATION", "2x");
            self.game_settings_warning = format!(
                "{label} supports only 2× frame generation; the value was changed back to 2×."
            );
        } else {
            self.game_settings_warning = format!("{label} supports only 2× frame generation.");
        }
    }

    fn game_setting_combo(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        label: &str,
        windows_key: &str,
        linux_key: &str,
        choices: &[(&str, &str)],
    ) {
        let current = self
            .game_setting_value(windows_key, linux_key)
            .unwrap_or_else(|| "default".into());
        let mut selected = choices
            .iter()
            .find(|(value, _)| *value == current)
            .map(|(value, _)| (*value).to_owned())
            .unwrap_or_else(|| current.clone());
        ui.horizontal(|ui| {
            // Reserve the same label column for every setting so all
            // dropdowns begin at the same x-position in both grid columns.
            ui.add_sized(
                Vec2::new(170.0, ui.spacing().interact_size.y),
                egui::Label::new(label),
            );
            egui::ComboBox::from_id_salt(id)
                .width(190.0)
                .selected_text(
                    choices
                        .iter()
                        .find(|(value, _)| *value == selected)
                        .map(|(_, label)| *label)
                        .unwrap_or(selected.as_str()),
                )
                .show_ui(ui, |ui| {
                    for (value, label) in choices {
                        ui.selectable_value(&mut selected, (*value).to_owned(), *label);
                    }
                });
        });
        if selected != current {
            self.set_game_setting_value(windows_key, linux_key, &selected);
        }
    }

    fn extra_env_value(&self, key: &str) -> Option<String> {
        parse_env(&self.cfg.extra_env)
            .0
            .into_iter()
            .rev()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    fn remove_extra_env_key(&mut self, key: &str) {
        let had_trailing_newline = self.cfg.extra_env.ends_with('\n');
        let lines: Vec<String> = self
            .cfg
            .extra_env
            .lines()
            .filter(|line| {
                setting_entry(line).is_none_or(|(name, _)| !name.eq_ignore_ascii_case(key))
            })
            .map(str::to_owned)
            .collect();
        let mut text = lines.join("\n");
        if had_trailing_newline && !text.is_empty() {
            text.push('\n');
        }
        self.cfg.extra_env = text;
    }

    fn configured_game_path(&self) -> String {
        if !self.cfg.game_path.trim().is_empty() {
            self.cfg.game_path.trim().to_owned()
        } else {
            self.extra_env_value("LARP_GAME_EXE").unwrap_or_default()
        }
    }

    fn ensure_game_settings_loaded(&mut self) {
        let target = self.game_settings_target();
        if target == self.game_settings_target {
            return;
        }
        self.game_settings_target = target;
        let Some(path) = self.game_settings_path() else {
            self.game_settings_text.clear();
            self.game_settings_saved_text.clear();
            self.game_settings_status = "Install and select a version to edit options.ini.".into();
            return;
        };
        match fs::read_to_string(&path) {
            Ok(text) => {
                self.game_settings_text = text.clone();
                self.game_settings_saved_text = text;
                self.game_settings_status = format!("Loaded {}.", path.display());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.game_settings_text.clear();
                self.game_settings_saved_text.clear();
                self.game_settings_status = format!(
                    "{} does not exist yet. Save will create it.",
                    path.display()
                );
            }
            Err(error) => {
                self.game_settings_text.clear();
                self.game_settings_saved_text.clear();
                self.game_settings_status = format!("Could not read {}: {error}", path.display());
            }
        }
    }

    fn reload_game_settings(&mut self) {
        self.game_settings_target.clear();
        self.ensure_game_settings_loaded();
    }

    fn save_game_settings(&mut self) {
        if self.running.is_some() {
            self.alert(
                "Game is running",
                "Stop the game before saving game settings so the next launch reads the new file.",
            );
            return;
        }
        self.ensure_game_settings_loaded();
        let Some(path) = self.game_settings_path() else {
            self.alert(
                "No LARP version selected",
                "Install and select a LARP version before saving options.ini.",
            );
            return;
        };
        if let Some(parent) = path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                self.alert("Could not create settings folder", error.to_string());
                return;
            }
        }
        match fs::write(&path, &self.game_settings_text) {
            Ok(()) => {
                self.game_settings_saved_text = self.game_settings_text.clone();
                self.game_settings_status = format!("Saved {}.", path.display());
                self.log_line(&format!(
                    "[launcher] Saved game settings to {}.\n",
                    path.display()
                ));
            }
            Err(error) => self.alert(
                "Could not save game settings",
                format!("{}\n\n{error}", path.display()),
            ),
        }
    }

    fn open_game_settings(&mut self) {
        self.ensure_game_settings_loaded();
        let Some(path) = self.game_settings_path() else {
            self.alert(
                "No LARP version selected",
                "Install and select a LARP version before opening options.ini.",
            );
            return;
        };
        if path.is_file() {
            if !open_with_xdg(&path.to_string_lossy()) {
                self.alert("Could not open settings file", path.display().to_string());
            }
        } else if let Some(parent) = path.parent() {
            self.open_dir(parent.to_path_buf());
        }
    }

    fn switch_channel(&mut self, neo: bool) {
        if !cfg!(windows) && neo {
            self.alert(
                "Neo is Windows-only",
                "LarpCity Neo packages are available for Windows only.",
            );
            return;
        }
        self.cfg.neo_enabled = neo;
        setup_style(&self.ctx, neo, self.cfg.modern_ui);
        self.releases.clear();
        self.install_pick.clear();
        self.base_pick = None;
        self.refresh_installed();
        self.rescan_protons();
        self.refresh_releases();
    }

    fn refresh_installed(&mut self) {
        self.installed = installed_versions_for_path(self.is_neo(), &self.cfg.versions_path);
        self.installed_sizes
            .retain(|path, _| self.installed.iter().any(|i| &i.root_dir == path));
        for installed in &self.installed {
            if installed.meta.size > 0 {
                self.installed_sizes
                    .insert(installed.root_dir.clone(), installed.meta.size);
            }
        }
        if !self
            .installed
            .iter()
            .any(|i| i.meta.tag == self.cfg.selected_version)
        {
            self.cfg.selected_version = self
                .installed
                .first()
                .map(|i| i.meta.tag.clone())
                .unwrap_or_default();
        }
        if !self
            .installed
            .iter()
            .any(|i| i.meta.tag == self.save_load_target)
        {
            self.save_load_target = self.cfg.selected_version.clone();
        }
        self.last_target.clear(); // recompute the suggested base
        self.start_installed_size_scan();
    }

    /// Older imported or manually registered versions may not have a stored
    /// size.  Never calculate that recursively during a paint pass: opening a
    /// dropdown can trigger several repaints and would otherwise rescan the
    /// entire game directory on every one of them.
    fn start_installed_size_scan(&mut self) {
        if self.size_scan_pending {
            return;
        }
        let roots: Vec<PathBuf> = self
            .installed
            .iter()
            .filter(|installed| {
                installed.meta.size == 0 && !self.installed_sizes.contains_key(&installed.root_dir)
            })
            .map(|installed| installed.root_dir.clone())
            .collect();
        if roots.is_empty() {
            return;
        }
        self.size_scan_pending = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let sizes = roots
                .into_iter()
                .map(|root| {
                    let size = dir_size(&root);
                    (root, size)
                })
                .collect();
            let _ = tx.send(Msg::InstalledSizes(sizes));
            ctx.request_repaint();
        });
    }

    fn installed_size(&self, installed: &Installed) -> Option<u64> {
        if installed.meta.size > 0 {
            Some(installed.meta.size)
        } else {
            self.installed_sizes.get(&installed.root_dir).copied()
        }
    }

    fn rescan_protons(&mut self) {
        if cfg!(windows) {
            self.protons.clear();
            self.cfg.proton_path.clear();
            self.proton_custom = false;
            return;
        }
        self.protons = detect_protons();
        let p = self.cfg.proton_path.trim();
        self.proton_custom =
            !p.is_empty() && !self.protons.iter().any(|x| x.path.to_string_lossy() == p);
    }

    fn refresh_releases(&mut self) {
        if self.fetching {
            return;
        }
        self.fetching = true;
        let repo = self.active_repo();
        let neo = self.is_neo();
        let sources = release_sources(&repo, neo);
        self.rel_status = if sources.len() > 1 {
            (
                format!(
                    "Checking {} first; backup source will be tried automatically if needed…",
                    sources[0]
                ),
                false,
            )
        } else {
            (format!("Checking {repo} for releases…"), false)
        };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = fetch_releases_with_fallback(&repo, neo);
            let _ = tx.send(Msg::Releases(repo, r));
            ctx.request_repaint();
        });
    }

    fn check_launcher_update(&mut self) {
        if self.launcher_checking || self.launcher_updating {
            return;
        }
        self.launcher_checking = true;
        self.launcher_update_status = "Checking for launcher updates…".into();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = fetch_launcher_update();
            let _ = tx.send(Msg::LauncherCheck(result));
            ctx.request_repaint();
        });
    }

    fn start_launcher_update(&mut self) {
        if self.launcher_updating {
            return;
        }
        if self.running.is_some() || self.job.is_some() {
            self.alert(
                "Launcher is busy",
                "Stop the game and wait for any version install to finish before updating the launcher.",
            );
            return;
        }
        let Some(update) = self.launcher_update.clone() else {
            self.check_launcher_update();
            return;
        };
        self.launcher_updating = true;
        self.launcher_update_status = format!("Downloading launcher {}…", update.version);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = install_launcher_update(&update);
            let _ = tx.send(Msg::LauncherUpdated(result));
            ctx.request_repaint();
        });
    }

    fn release(&self, tag: &str) -> Option<&Release> {
        self.releases.iter().find(|r| r.tag == tag)
    }

    fn session_play_seconds(&self, tag: &str) -> u64 {
        self.running
            .as_ref()
            .filter(|running| running.kind == Kind::Play && running.tag == tag)
            .map(|running| running.started.elapsed().as_secs())
            .unwrap_or(0)
    }

    fn installed_play_seconds(&self, installed: &Installed) -> u64 {
        installed
            .meta
            .play_seconds
            .saturating_add(self.session_play_seconds(&installed.meta.tag))
    }

    fn total_play_seconds(&self) -> u64 {
        let current = self
            .installed
            .iter()
            .map(|installed| self.installed_play_seconds(installed))
            .fold(0, u64::saturating_add);
        if !cfg!(windows) {
            return current;
        }
        let other_channel = installed_versions_for_path(!self.is_neo(), &self.cfg.versions_path);
        current.saturating_add(
            other_channel
                .iter()
                .map(|installed| installed.meta.play_seconds)
                .fold(0, u64::saturating_add),
        )
    }

    fn installed_by_tag(&self, tag: &str) -> Option<&Installed> {
        self.installed.iter().find(|i| i.meta.tag == tag)
    }

    fn mods_installation(&self) -> Option<Installed> {
        if !self.mods_supported() {
            return None;
        }
        let tag = if self.cfg.mods_version.trim().is_empty() {
            self.cfg.selected_version.trim()
        } else {
            self.cfg.mods_version.trim()
        };
        (!tag.is_empty())
            .then(|| self.installed_by_tag(tag).cloned())
            .flatten()
    }

    fn install_mod_from_path(&mut self, source: &PathBuf) {
        if self.running.is_some() || self.job.is_some() {
            self.alert(
                "Launcher is busy",
                "Stop the game and wait for any install to finish before changing mods.",
            );
            return;
        }
        let Some(inst) = self.mods_installation() else {
            self.alert(
                "No mod target selected",
                "Install a LARP version first, then choose it in the Mods tab.",
            );
            return;
        };
        if !source.is_file() {
            self.alert(
                "Mod file not found",
                format!("The selected file does not exist:\n{}", source.display()),
            );
            return;
        }
        let supported = source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi"));
        if !supported {
            self.alert(
                "Unsupported mod file",
                "Choose a LARP mod with a .dll or .asi extension.",
            );
            return;
        }
        let Some(name) = source.file_name() else {
            return;
        };
        if is_managed_achievement_name(&name.to_string_lossy()) {
            self.alert(
                "Managed integration",
                "Use the Achievements tab to install or enable achievements.dll. It is hidden from the normal Mods list.",
            );
            return;
        }
        let target_dir = mods_dir_for(&inst.root_dir);
        let target = target_dir.join(name);
        if source.canonicalize().ok() == target.canonicalize().ok() {
            self.alert(
                "Mod already installed",
                format!(
                    "{} is already in this version's mods folder.",
                    name.to_string_lossy()
                ),
            );
            return;
        }
        match fs::create_dir_all(&target_dir).and_then(|_| fs::copy(source, &target)) {
            Ok(_) => {
                self.log_line(&format!(
                    "[launcher] Installed mod {} for {}.\n",
                    target.display(),
                    inst.meta.tag
                ));
                self.alert(
                    "Mod installed",
                    format!(
                        "Copied the mod to:\n{}\n\nMods remain disabled until you enable them for {}.",
                        target.display(),
                        inst.meta.tag
                    ),
                );
            }
            Err(error) => self.alert("Could not install mod", error.to_string()),
        }
    }

    fn toggle_mod(&mut self, path: &PathBuf) {
        if self.running.is_some() || self.job.is_some() {
            self.alert(
                "Launcher is busy",
                "Stop the game and wait for any install to finish before changing mods.",
            );
            return;
        }
        if path
            .file_name()
            .map(|name| is_managed_achievement_name(&name.to_string_lossy()))
            .unwrap_or(false)
        {
            self.alert(
                "Managed integration",
                "Use the Achievements tab to enable or disable achievements.dll.",
            );
            return;
        }
        let Some(inst) = self.mods_installation() else {
            return;
        };
        let mods_dir = mods_dir_for(&inst.root_dir);
        let Ok(mods_dir) = mods_dir.canonicalize() else {
            return;
        };
        let Ok(candidate) = path.canonicalize() else {
            return;
        };
        if candidate.parent() != Some(mods_dir.as_path()) {
            self.alert(
                "Invalid mod path",
                "Only files directly inside the selected mods folder can be changed.",
            );
            return;
        }
        let Some(file_name) = path.file_name() else {
            return;
        };
        let enabled = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi"));
        let disabled = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("disabled"));
        let target = if enabled {
            path.with_file_name(format!("{}.disabled", file_name.to_string_lossy()))
        } else if disabled {
            path.with_file_name(path.file_stem().unwrap_or(file_name))
        } else {
            self.alert(
                "Unsupported mod file",
                "Only .dll and .asi mods can be toggled.",
            );
            return;
        };
        if target.exists() {
            self.alert(
                "Mod filename conflict",
                format!(
                    "Cannot toggle {} because {} already exists.",
                    file_name.to_string_lossy(),
                    target.display()
                ),
            );
            return;
        }
        match fs::rename(path, &target) {
            Ok(()) => self.log_line(&format!(
                "[launcher] {} mod {} for {}.\n",
                if enabled { "Disabled" } else { "Enabled" },
                file_name.to_string_lossy(),
                inst.meta.tag
            )),
            Err(error) => self.alert("Could not change mod state", error.to_string()),
        }
    }

    fn remove_mod(&mut self, path: &PathBuf) {
        if self.running.is_some() || self.job.is_some() {
            self.alert(
                "Launcher is busy",
                "Stop the game and wait for any install to finish before changing mods.",
            );
            return;
        }
        if path
            .file_name()
            .map(|name| is_managed_achievement_name(&name.to_string_lossy()))
            .unwrap_or(false)
        {
            self.alert(
                "Managed integration",
                "Use the Achievements tab to manage achievements.dll. It is kept separate from user mods.",
            );
            return;
        }
        let Some(inst) = self.mods_installation() else {
            return;
        };
        let mods_dir = mods_dir_for(&inst.root_dir);
        let Ok(mods_dir) = mods_dir.canonicalize() else {
            return;
        };
        let Ok(candidate) = path.canonicalize() else {
            return;
        };
        if candidate.parent() != Some(mods_dir.as_path()) {
            self.alert(
                "Invalid mod path",
                "Only files directly inside the selected mods folder can be removed.",
            );
            return;
        }
        match fs::remove_file(path) {
            Ok(()) => self.log_line(&format!(
                "[launcher] Removed mod {} from {}.\n",
                path.display(),
                inst.meta.tag
            )),
            Err(error) => self.alert("Could not remove mod", error.to_string()),
        }
    }

    fn open_mods_folder(&mut self) {
        let Some(inst) = self.mods_installation() else {
            self.alert(
                "No mod target selected",
                "Install a LARP version first, then choose it in the Mods tab.",
            );
            return;
        };
        self.open_dir(mods_dir_for(&inst.root_dir));
    }

    fn is_installed(&self, tag: &str) -> bool {
        self.installed_by_tag(tag).is_some()
    }

    fn running_play(&self) -> bool {
        matches!(&self.running, Some(r) if r.kind == Kind::Play)
    }

    fn alert(&mut self, title: &str, text: impl Into<String>) {
        self.dialog = Some(Dialog::Alert(title.into(), text.into()));
    }

    fn prepare_existing_import(&mut self, selected_path: &str) {
        let info = match inspect_existing_installation(PathBuf::from(selected_path).as_path()) {
            Ok(info) => info,
            Err(error) => {
                self.alert("Cannot add installation", error);
                return;
            }
        };
        if info.neo != self.is_neo() {
            let found = if info.neo { "Neo" } else { "regular" };
            let active = if self.is_neo() { "Neo" } else { "regular" };
            self.alert(
                "Wrong channel",
                format!(
                    "This is a {found} LARP installation. Switch the launcher to the {found} channel before adding it; the current channel is {active}."
                ),
            );
            return;
        }

        let mut candidates = Vec::new();
        if let Some(tag) = &info.build_version {
            candidates.push(ImportCandidate {
                label: format!("Larp/build.txt — {tag}"),
                tag: tag.clone(),
            });
        }
        if let Some(tag) = &info.git_version {
            if !candidates.iter().any(|candidate| candidate.tag == *tag) {
                candidates.push(ImportCandidate {
                    label: format!("Git metadata — {tag}"),
                    tag: tag.clone(),
                });
            }
        }
        let detected_metadata = !candidates.is_empty();
        let release_tags: Vec<(String, String)> = self
            .releases
            .iter()
            .filter(|release| release.neo == info.neo)
            .map(|release| {
                (
                    release.tag.clone(),
                    format!("Release metadata — {}", release.tag),
                )
            })
            .collect();
        for (tag, label) in release_tags {
            if !candidates.iter().any(|candidate| candidate.tag == tag) {
                candidates.push(ImportCandidate { label, tag });
            }
        }
        candidates.push(ImportCandidate {
            label: "Custom version".into(),
            tag: String::new(),
        });
        let selected = if detected_metadata {
            0
        } else {
            candidates.len() - 1
        };
        let tag = candidates[selected].tag.clone();
        let name = self
            .release(&tag)
            .map(|release| release.name.clone())
            .unwrap_or_else(|| tag.clone());
        self.existing_import = Some(ExistingImportDraft {
            info,
            candidates,
            selected,
            tag,
            name,
        });
        self.dialog = Some(Dialog::ImportExisting);
    }

    fn import_existing_installation(&mut self) {
        let Some(draft) = self.existing_import.as_ref() else {
            return;
        };
        let info = draft.info.clone();
        let tag = draft.tag.trim().to_string();
        let name = if draft.name.trim().is_empty() {
            tag.clone()
        } else {
            draft.name.trim().to_string()
        };
        if tag.is_empty() {
            self.alert(
                "Version is required",
                "Enter a version or select the detected build/Git metadata.",
            );
            return;
        }
        if self.is_installed(&tag) {
            self.alert(
                "Version already registered",
                format!(
                    "{tag} is already in this channel. Enter a different custom label if this is another installation."
                ),
            );
            return;
        }

        let release = self.release(&tag).cloned();
        let versions_dir = versions_dir_for_setting(&self.cfg.versions_path, info.neo);
        if let Err(error) = fs::create_dir_all(&versions_dir) {
            self.alert("Cannot add installation", error.to_string());
            return;
        }
        let marker_base = format!("imported-{}-{}", safe_dir_name(&tag), now_secs());
        let mut marker_dir = versions_dir.join(marker_base);
        let mut suffix = 2;
        while marker_dir.exists() {
            marker_dir = versions_dir.join(format!("imported-{}-{suffix}", safe_dir_name(&tag)));
            suffix += 1;
        }
        if let Err(error) = fs::create_dir_all(&marker_dir) {
            self.alert("Cannot add installation", error.to_string());
            return;
        }
        let meta = VersionMeta {
            tag: tag.clone(),
            name,
            prerelease: release.as_ref().map(|r| r.prerelease).unwrap_or(false),
            published: release
                .as_ref()
                .map(|r| r.published.clone())
                .filter(|value| !value.is_empty())
                .or(info.git_date.clone())
                .unwrap_or_default(),
            body: release.as_ref().map(|r| r.body.clone()).unwrap_or_default(),
            url: release.as_ref().map(|r| r.url.clone()).unwrap_or_default(),
            root: if info.neo { "LarpNeo" } else { "Larp" }.into(),
            copied_from: String::new(),
            package: "User-managed installation".into(),
            installed_at: now_secs(),
            last_used: 0,
            play_seconds: 0,
            size: dir_size(&info.root_dir),
            external_path: info.root_dir.to_string_lossy().into_owned(),
        };
        if let Err(error) = write_json(&marker_dir.join("version.json"), &meta) {
            let _ = fs::remove_dir_all(&marker_dir);
            self.alert("Cannot add installation", error.to_string());
            return;
        }
        self.existing_import = None;
        self.cfg.selected_version = tag.clone();
        self.refresh_installed();
        self.save();
        self.log_line(&format!(
            "[launcher] Registered existing {} installation {tag} from {}.\n",
            if info.neo { "Neo" } else { "regular" },
            info.root_dir.display()
        ));
        self.alert(
            "Installation added",
            format!(
                "{tag} is now available in Versions and Play. The original files remain at {}.",
                info.root_dir.display()
            ),
        );
    }

    fn log_line(&mut self, text: &str) {
        self.log.push_str(text);
        if self.log.len() > 400_000 {
            let mut cut = self.log.len() - 300_000;
            while !self.log.is_char_boundary(cut) {
                cut += 1;
            }
            if let Some(nl) = self.log[cut..].find('\n') {
                cut += nl + 1;
            }
            self.log.drain(..cut);
        }
    }

    /// The installed version closest in time to `target`: the newest older one, else the oldest newer one.
    fn suggest_base(&self, target: &Release) -> Option<String> {
        let older = self
            .installed
            .iter()
            .find(|i| i.meta.published < target.published && i.meta.tag != target.tag);
        let newer = self
            .installed
            .iter()
            .rev()
            .find(|i| i.meta.published > target.published && i.meta.tag != target.tag);
        older.or(newer).map(|i| i.meta.tag.clone())
    }

    fn visible_releases(&self) -> Vec<&Release> {
        self.releases
            .iter()
            .filter(|r| !r.prerelease || self.cfg.show_test_builds || r.tag == self.install_pick)
            .collect()
    }

    // ---------------------------------------------------------------- messages

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::LauncherCheck(result) => {
                self.launcher_checking = false;
                match result {
                    Ok(Some(update)) => {
                        self.launcher_update_status = format!(
                            "Launcher {} is available. The launcher will restart after updating.",
                            update.version
                        );
                        self.launcher_update = Some(update);
                    }
                    Ok(None) => {
                        self.launcher_update_status =
                            format!("Launcher is up to date ({APP_VERSION}).");
                        self.launcher_update = None;
                    }
                    Err(error) => {
                        self.launcher_update_status =
                            format!("Launcher update check failed: {error}");
                    }
                }
            }
            Msg::LauncherUpdated(result) => {
                self.launcher_updating = false;
                match result {
                    Ok(()) => {
                        self.log_line("[launcher] Update staged. Restarting launcher…\n");
                        self.allow_close = true;
                        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        self.launcher_update_status = format!("Launcher update failed: {error}");
                        self.alert("Launcher update failed", error);
                    }
                }
            }
            Msg::Releases(repo, res) => {
                self.fetching = false;
                match res {
                    Ok((rels, source)) => {
                        let stable = rels.iter().filter(|r| !r.prerelease).count();
                        let source_note = if source == repo {
                            format!("from {repo}")
                        } else {
                            format!("from backup {source}")
                        };
                        self.rel_status = (
                            format!(
                                "{} {} builds {source_note} ({stable} stable, {} test). Up to date.",
                                rels.len(),
                                platform_label(),
                                rels.len() - stable
                            ),
                            false,
                        );
                        self.release_source = source.clone();
                        self.repository_warning = if source != repo {
                            format!(
                                "The primary repository was unavailable; releases came from backup: {source}. Verify the source before installing."
                            )
                        } else if release_sources(&repo, self.is_neo()).len() == 1 {
                            format!(
                                "You are using a custom release repository: {source}. Only install builds you trust."
                            )
                        } else {
                            String::new()
                        };
                        let _ = write_json(
                            &releases_cache(),
                            &ReleaseCache {
                                repo,
                                fetched: now_secs(),
                                releases: rels.clone(),
                                platform: platform_label().into(),
                                gpu: detect_gpu().vendor,
                                source,
                            },
                        );
                        self.releases = rels;
                    }
                    Err(e) => self.rel_status = (e, true),
                }
            }
            Msg::InstalledSizes(sizes) => {
                self.size_scan_pending = false;
                for (path, size) in sizes {
                    if self
                        .installed
                        .iter()
                        .any(|installed| installed.root_dir == path)
                    {
                        self.installed_sizes.insert(path, size);
                    }
                }
                self.start_installed_size_scan();
            }
            Msg::InstallDone(tag, res) => {
                self.job = None;
                match res {
                    Ok(()) => {
                        self.log_line(&format!("[launcher] Installed {tag}.\n"));
                        self.refresh_installed();
                    }
                    Err(None) => {
                        self.log_line(&format!("[launcher] Install of {tag} cancelled.\n"))
                    }
                    Err(Some(e)) => {
                        self.log_line(&format!("[launcher] Install of {tag} failed: {e}\n"));
                        self.alert("Install failed", e);
                    }
                }
            }
            Msg::IntegrationsDone(res) => {
                self.job = None;
                match res {
                    Ok(()) => {
                        self.log_line("[launcher] Optional integrations installed and enabled.\n");
                        self.alert(
                            "Integrations installed",
                            "The selected runtime files are ready for the next launch. Existing files were backed up under .larp-launcher-backup.",
                        );
                    }
                    Err(None) => {
                        self.log_line("[launcher] Optional integration install cancelled.\n")
                    }
                    Err(Some(error)) => {
                        self.log_line(&format!(
                            "[launcher] Optional integration install failed: {error}\n"
                        ));
                        self.alert("Integration install failed", error);
                    }
                }
            }
            Msg::Log(s) => self.log_line(&s),
            Msg::ProcExit { id, code, signal } => {
                if self.running.as_ref().map(|r| r.id) != Some(id) {
                    return;
                }
                let Some(r) = self.running.take() else { return };
                let what = if r.kind == Kind::Play {
                    "Game"
                } else {
                    "Proton setup"
                };
                let how = match (code, signal) {
                    (Some(c), _) => format!("exit code {c}"),
                    (None, Some(s)) => format!("signal {s}"),
                    _ => "an unknown status".into(),
                };
                self.log_line(&format!("[launcher] {what} finished with {how}.\n"));
                if r.kind == Kind::Play {
                    let played = r.started.elapsed().as_secs();
                    if let Some(installed) = self.installed_by_tag(&r.tag).cloned() {
                        match record_playtime(&installed, played) {
                            Ok(total) => {
                                if let Some(current) = self
                                    .installed
                                    .iter_mut()
                                    .find(|installed| installed.meta.tag == r.tag)
                                {
                                    current.meta.play_seconds = total;
                                }
                                self.log_line(&format!(
                                    "[launcher] Recorded {} of playtime for {} (total {}).\n",
                                    fmt_playtime(played),
                                    r.tag,
                                    fmt_playtime(total)
                                ));
                            }
                            Err(error) => self.log_line(&format!(
                                "[launcher] Could not record playtime for {}: {error}\n",
                                r.tag
                            )),
                        }
                    }
                    self.play_status = match code {
                        Some(0) => "Game closed".into(),
                        Some(78) => {
                            "This GPU has no DirectX ray tracing (code 78). See Logs.".into()
                        }
                        Some(c) => format!("Exited with code {c}. See Logs."),
                        None => "Game stopped".into(),
                    };
                    if self.cfg.minimize_on_play {
                        self.ctx
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
            }
            Msg::Picked(target, res) => {
                self.picking = false;
                match res {
                    Ok(Some(p)) => match target {
                        PickTarget::GameDir | PickTarget::GameFile => self.cfg.game_path = p,
                        PickTarget::MfgFile => self.cfg.mfg_dll_path = p,
                        PickTarget::VersionsPath => {
                            self.cfg.versions_path = p;
                            self.refresh_installed();
                        }
                        PickTarget::ExistingInstall => self.prepare_existing_import(&p),
                        PickTarget::ConfigImport => match fs::read_to_string(&p)
                            .ok()
                            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
                        {
                            Some(imported) => {
                                if let Err(e) = write_json(&config_file(), &imported) {
                                    self.alert("Import failed", e.to_string());
                                    return;
                                }
                                self.cfg = load_config();
                                self.saved = self.cfg.clone();
                                self.refresh_installed();
                                self.refresh_releases();
                                self.log_line("[launcher] Imported settings.\n");
                            }
                            None => self.alert(
                                "Import failed",
                                "The selected file is not a valid launcher settings JSON file.",
                            ),
                        },
                        PickTarget::SavesImport => {
                            self.import_saves_from(&PathBuf::from(p));
                        }
                        PickTarget::SavesImportTo => {
                            let target = self.save_load_target.clone();
                            self.import_saves_to_version(&PathBuf::from(p), &target);
                        }
                        PickTarget::ModFile => {
                            self.install_mod_from_path(&PathBuf::from(p));
                        }
                        PickTarget::Proton => {
                            self.cfg.proton_path = p;
                            self.proton_custom = true;
                        }
                    },
                    Ok(None) => {}
                    Err(e) => self.alert("No file chooser", e),
                }
            }
        }
    }

    // ---------------------------------------------------------------- actions

    fn browse(&mut self, target: PickTarget) {
        if self.picking {
            return;
        }
        self.picking = true;
        let (folder, title, start) = match target {
            PickTarget::GameDir => (
                true,
                format!("Folder with {GAME_EXE_NAME}"),
                self.configured_game_path(),
            ),
            PickTarget::GameFile => (
                false,
                "Game executable".to_string(),
                self.configured_game_path(),
            ),
            PickTarget::MfgFile => (
                false,
                "MFG Unlocker DLL".to_string(),
                self.cfg.mfg_dll_path.clone(),
            ),
            PickTarget::VersionsPath => (
                true,
                "LARP versions folder".to_string(),
                versions_storage_root(&self.cfg.versions_path)
                    .to_string_lossy()
                    .into_owned(),
            ),
            PickTarget::ExistingInstall => (
                true,
                "Add existing LARP installation".to_string(),
                self.configured_game_path(),
            ),
            PickTarget::ConfigImport => (
                false,
                "Import launcher settings".to_string(),
                config_file().to_string_lossy().into_owned(),
            ),
            PickTarget::SavesImport => (
                false,
                "Import save archive".to_string(),
                data_home()
                    .join("larp-launcher")
                    .join("saves")
                    .to_string_lossy()
                    .into_owned(),
            ),
            PickTarget::SavesImportTo => (
                false,
                "Load saves into selected version".to_string(),
                self.save_exports_dir().to_string_lossy().into_owned(),
            ),
            PickTarget::ModFile => (
                false,
                "Select a LARP mod DLL or ASI".to_string(),
                self.mods_installation()
                    .map(|installed| mods_dir_for(&installed.root_dir))
                    .unwrap_or_else(|| data_home().join("larp-launcher"))
                    .to_string_lossy()
                    .into_owned(),
            ),
            PickTarget::Proton => {
                let steam = home().join(".steam/steam/compatibilitytools.d");
                let start = if self.cfg.proton_path.is_empty() {
                    steam.to_string_lossy().into_owned()
                } else {
                    self.cfg.proton_path.clone()
                };
                (true, "Proton folder".to_string(), start)
            }
        };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = pick_path(folder, &title, &start);
            let _ = tx.send(Msg::Picked(target, r));
            ctx.request_repaint();
        });
    }

    fn start_install(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(rel) = self.release(&self.install_pick).cloned() else {
            return;
        };
        if self.is_installed(&rel.tag) {
            return;
        }
        let base = self
            .base_pick
            .as_ref()
            .and_then(|t| self.installed_by_tag(t))
            .cloned();
        let install_dir = versions_dir_for_setting(&self.cfg.versions_path, rel.neo);
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(("Starting".to_string(), 0u64, 0u64)));
        self.job = Some(InstallJob {
            tag: rel.tag.clone(),
            cancel: cancel.clone(),
            progress: progress.clone(),
            started: Instant::now(),
        });
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let report = |stage: &str, done: u64, total: u64| {
                if let Ok(mut p) = progress.lock() {
                    *p = (stage.to_string(), done, total);
                }
            };
            let res = match install_in(&rel, base.as_ref(), &install_dir, &report, &cancel) {
                Ok(()) => Ok(()),
                Err(InstallError::Cancelled) => Err(None),
                Err(InstallError::Failed(e)) => Err(Some(e)),
            };
            let _ = tx.send(Msg::InstallDone(rel.tag.clone(), res));
            ctx.request_repaint();
        });
    }

    fn integration_selection(&self) -> IntegrationSelection {
        if !self.cfg.third_party_integrations {
            return IntegrationSelection::default();
        }
        let windows = cfg!(windows);
        IntegrationSelection {
            streamline: windows && self.cfg.streamline_enabled,
            optiscaler: windows && self.cfg.optiscaler_enabled,
            mfg_unlocker: windows && self.cfg.mfg_enabled,
            dittosr: self.cfg.dittosr_enabled,
        }
    }

    fn install_runtime(&mut self, runtime: RuntimeKind) {
        match runtime {
            RuntimeKind::OptiScaler => {
                if !cfg!(windows) {
                    self.alert(
                        "Linux unsupported",
                        "OptiScaler is not supported by the current Linux/Proton LARP build. Use LARP's built-in FSR/FSR4 or MVFG runtimes instead.",
                    );
                    return;
                }
                self.cfg.third_party_integrations = true;
                self.cfg.optiscaler_enabled = true;
                self.start_integration_install();
            }
            RuntimeKind::Streamline => {
                if !cfg!(windows) {
                    self.alert(
                        "Windows only",
                        "NVIDIA Streamline is available only in the Windows launcher build.",
                    );
                    return;
                }
                self.cfg.third_party_integrations = true;
                self.cfg.streamline_enabled = true;
                self.start_integration_install();
            }
            RuntimeKind::MfgUnlocker => {
                if !cfg!(windows) {
                    self.alert(
                        "Windows only",
                        "MFG Unlocker is available only in the Windows launcher build.",
                    );
                    return;
                }
                self.cfg.third_party_integrations = true;
                self.cfg.mfg_enabled = true;
                self.start_integration_install();
            }
            RuntimeKind::Fsr4 => {
                self.cfg.third_party_integrations = true;
                self.cfg.fsr4_enabled = true;
                if cfg!(windows) {
                    self.alert(
                        "FSR4 setup",
                        "FSR4 is selected through the game and its installed driver/runtime. Use the game settings page to choose FSR4.",
                    );
                } else {
                    self.run_setup(false);
                }
            }
            RuntimeKind::XeSs => {
                if !cfg!(windows) {
                    self.alert(
                        "Linux runtime limit",
                        "XeSS/XeFG integration is not supported by the current Linux/Proton LARP build. Use the built-in FSR/FSR4 or MVFG runtimes instead.",
                    );
                    return;
                }
                self.cfg.third_party_integrations = true;
                self.cfg.xess_enabled = true;
                self.cfg.optiscaler_enabled = true;
                self.start_integration_install();
            }
            RuntimeKind::DittoSr => {
                self.cfg.third_party_integrations = true;
                self.cfg.dittosr_enabled = true;
                self.start_integration_install();
            }
            RuntimeKind::Dlss => {
                self.alert(
                    "DLSS is not bundled",
                    "DLSS is available only with an NVIDIA GPU. NVIDIA runtime DLLs must come from the game, driver, or an official/licensed distribution; the launcher does not redistribute them.",
                );
            }
        }
        let _ = save_config(&self.cfg);
    }

    fn start_integration_install(&mut self) {
        let windows = cfg!(windows);
        if windows && self.is_neo() {
            self.alert(
                "Regular LARP only",
                "These integrations target the regular Windows LARP package. Neo uses its own native build and DLL layout.",
            );
            return;
        }
        if self.running.is_some() {
            self.alert(
                "Game is running",
                "Stop the game before installing or updating optional integrations.",
            );
            return;
        }
        if self.job.is_some() {
            return;
        }
        let selection = self.integration_selection();
        if !selection.any() {
            self.alert(
                "Select an integration",
                if windows {
                    "Enable Streamline, OptiScaler, MFG Unlocker, or DittoSR first."
                } else {
                    "Enable DittoSR first. It is the installable third-party DLL runtime for Linux Proton."
                },
            );
            return;
        }
        if !windows && (selection.streamline || selection.mfg_unlocker || selection.optiscaler) {
            self.alert(
                "Linux runtime limit",
                "Streamline, MFG Unlocker, and OptiScaler are unavailable in the current Linux LARP build. DittoSR can be installed for Linux Proton.",
            );
            return;
        }
        let root = if windows {
            let Some(inst) = self.installed_by_tag(&self.cfg.selected_version).cloned() else {
                self.alert(
                    "No version selected",
                    "Install and select a regular Windows LARP version first.",
                );
                return;
            };
            inst.root_dir
        } else if selection.dittosr {
            let Some(inst) = self.installed_by_tag(&self.cfg.selected_version).cloned() else {
                self.alert(
                    "No version selected",
                    "Install and select a Linux LARP version first so DittoSR can be placed in its bin/dittosr folder.",
                );
                return;
            };
            inst.root_dir
        } else {
            let Some(game) = resolve_game(&self.configured_game_path()) else {
                self.alert(
                    "Choose your game first",
                    "Select the Windows game executable in Settings before installing OptiScaler for Proton.",
                );
                return;
            };
            let Some(parent) = game.parent() else {
                self.alert(
                    "Invalid game path",
                    "The selected game executable has no parent folder.",
                );
                return;
            };
            parent.to_path_buf()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(("Starting".to_string(), 0u64, 0u64)));
        self.job = Some(InstallJob {
            tag: "optional integrations".into(),
            cancel: cancel.clone(),
            progress: progress.clone(),
            started: Instant::now(),
        });
        self.log_line(&format!(
            "[launcher] Installing optional integrations into {}.\n",
            root.display()
        ));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let report = |stage: &str, done: u64, total: u64| {
                if let Ok(mut current) = progress.lock() {
                    *current = (stage.to_string(), done, total);
                }
            };
            let result = match install_integrations(&root, selection, &report, &cancel, windows) {
                Ok(()) => Ok(()),
                Err(InstallError::Cancelled) => Err(None),
                Err(InstallError::Failed(error)) => Err(Some(error)),
            };
            let _ = tx.send(Msg::IntegrationsDone(result));
            ctx.request_repaint();
        });
    }

    fn sync_integration_settings(&mut self, root: &std::path::Path) -> bool {
        if !cfg!(windows) || self.is_neo() {
            return true;
        }
        match sync_windows_integrations(root, self.integration_selection()) {
            Ok(()) => true,
            Err(InstallError::Cancelled) => {
                self.alert(
                    "Could not save integration settings",
                    "The integration settings update was cancelled.\n\nThe game was not started.",
                );
                false
            }
            Err(InstallError::Failed(error)) => {
                self.alert(
                    "Could not save integration settings",
                    format!("{}\n\nThe game was not started.", error),
                );
                false
            }
        }
    }

    fn install_mfg(&mut self) {
        if !cfg!(windows) {
            self.alert(
                "Windows only",
                "MFG Unlocker integration is available in the Windows build.",
            );
            return;
        }
        let Some(source) = (!self.cfg.mfg_dll_path.trim().is_empty())
            .then(|| PathBuf::from(self.cfg.mfg_dll_path.trim()))
        else {
            self.alert(
                "Choose an MFG DLL",
                "Select your own MFGUnlocker.dll or winmm.dll first.",
            );
            return;
        };
        if !source.is_file() {
            self.alert(
                "MFG DLL not found",
                format!("The selected file does not exist:\n{}", source.display()),
            );
            return;
        }
        let Some(inst) = self.installed_by_tag(&self.cfg.selected_version).cloned() else {
            self.alert(
                "No version installed",
                "Install and select a Windows LARP version first.",
            );
            return;
        };
        let Some(name) = source.file_name() else {
            return;
        };
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if lower != "mfgunlocker.dll" && lower != "winmm.dll" {
            self.alert("Unsupported file", "Choose MFGUnlocker.dll or winmm.dll.");
            return;
        }
        let target_dir = inst.root_dir.join("mfg");
        let target = target_dir.join(name);
        match std::fs::create_dir_all(&target_dir).and_then(|_| std::fs::copy(&source, &target)) {
            Ok(_) => {
                self.cfg.mfg_enabled = true;
                self.cfg.third_party_integrations = true;
                self.log_line(&format!(
                    "[launcher] Installed MFG Unlocker as {} and enabled LARP_MFG_UNLOCKER.\n",
                    target.display()
                ));
                self.alert(
                    "MFG Unlocker enabled",
                    format!(
                        "Copied the DLL to:\n{}\n\nIt will be loaded for {} on the next launch.",
                        target.display(),
                        inst.meta.tag
                    ),
                );
            }
            Err(e) => self.alert("Could not install MFG DLL", e.to_string()),
        }
    }

    fn prepare(&mut self, need_umu: bool) -> Option<(Installed, Vec<(String, String)>)> {
        let Some(inst) = self.installed_by_tag(&self.cfg.selected_version).cloned() else {
            self.page = Page::Versions;
            self.alert(
                "No version installed",
                "Pick a build on the Versions page and press Install first.",
            );
            return None;
        };
        if !self.repair_amd_linux_game_settings() {
            return None;
        }
        self.sync_achievements_state();
        let (mut env, errors) = build_env(&self.cfg);
        if !errors.is_empty() {
            self.page = Page::Settings;
            self.alert("Fix the environment settings", errors.join("\n"));
            return None;
        }
        if !cfg!(windows) && self.cfg.third_party_integrations && self.cfg.dittosr_enabled {
            // Linux runs the package script from Larp/linux, while DittoSR is
            // installed beside larp.exe in Larp/bin/dittosr. Use an absolute
            // path so Proton does not depend on the script's working folder.
            env.retain(|(key, _)| key != "LARP_DITTOSR_PATH");
            env.push((
                "LARP_DITTOSR_PATH".into(),
                inst.root_dir
                    .join("bin")
                    .join("dittosr")
                    .to_string_lossy()
                    .into_owned(),
            ));
        }
        // LARP's native loader uses this switch to disable user plugins. Keep
        // it explicit so a copied DLL can never become active accidentally,
        // and only enable mods for the build selected on the Mods page.
        let mods_target = if self.cfg.mods_version.trim().is_empty() {
            self.cfg.selected_version.trim()
        } else {
            self.cfg.mods_version.trim()
        };
        let achievements_active = self.achievements_active_for(&inst);
        let mods_active =
            (self.mods_supported() && self.cfg.mods_enabled && mods_target == inst.meta.tag)
                || achievements_active;
        env.retain(|(key, _)| key != "LARP_NO_MODS");
        if !mods_active {
            env.push(("LARP_NO_MODS".into(), "1".into()));
        }
        env.retain(|(key, _)| key != "ACH_DIR");
        if achievements_active {
            env.push((
                "ACH_DIR".into(),
                achievements_dir().to_string_lossy().into_owned(),
            ));
        }
        if cfg!(windows) {
            return Some((inst, env));
        }
        let proton = self.cfg.proton_path.trim().to_string();
        if !proton.is_empty() {
            let p = env_get(&env, "PROTONPATH").unwrap_or_default();
            if !PathBuf::from(&p).join("proton").is_file() {
                let msg = format!("The Proton folder in Settings has no “proton” file:\n{proton}\n\nChoose another Proton, or switch to Automatic.");
                self.page = Page::Settings;
                self.alert("Proton folder is not valid", msg);
                return None;
            }
        }
        if need_umu && !command_exists("umu-run", &env) {
            self.alert("umu-run was not found", "Install umu-launcher from your distribution's packages or from\nhttps://github.com/Open-Wine-Components/umu-launcher\nthen try again.");
            return None;
        }
        Some((inst, env))
    }

    fn on_play(&mut self) {
        if let Some(r) = &self.running {
            if r.kind == Kind::Play {
                self.dialog = Some(Dialog::ConfirmStop);
            }
            return;
        }
        let Some((_, env)) = self.prepare(true) else {
            return;
        };
        if self.is_neo() {
            self.launch_game();
            return;
        }
        if resolve_game(&self.configured_game_path()).is_none() {
            self.page = Page::Settings;
            self.alert(
                "Choose your game first",
                format!("Set the folder that contains {GAME_EXE_NAME} in Settings."),
            );
            return;
        }
        if !prefix_ready(&env) {
            self.dialog = Some(Dialog::SetupFirst);
            return;
        }
        self.launch_game();
    }

    fn launch_game(&mut self) {
        let Some((inst, env)) = self.prepare(true) else {
            return;
        };
        let achievements_active = self.achievements_active_for(&inst);
        if achievements_active {
            self.begin_achievement_session();
        }
        if let Err(error) = mark_version_used(&inst) {
            self.log_line(&format!(
                "[launcher] Could not record last-used time for {}: {error}\n",
                inst.meta.tag
            ));
        }
        if self.is_neo() {
            let script = inst.root_dir.join(if self.cfg.console == "series-s" {
                "series-s.cmd"
            } else {
                "series-x.cmd"
            });
            if !script.is_file() {
                self.alert(
                    "Neo launcher script missing",
                    format!("Could not find {}.", script.display()),
                );
                return;
            }
            let cmd = windows_script_command(&script, &[]);
            if self.start_process(Kind::Play, &inst.meta.tag, cmd, inst.root_dir, env) {
                self.play_status = format!("Running Neo {}", inst.meta.tag);
            }
            return;
        }
        let Some(game) = resolve_game(&self.configured_game_path()) else {
            return;
        };
        let script = if cfg!(windows) {
            inst.root_dir.join(if self.cfg.console == "series-s" {
                "series-s.cmd"
            } else {
                "series-x.cmd"
            })
        } else {
            inst.root_dir
                .join(runtime_dir_name())
                .join(run_script_name())
        };
        if !script.is_file() {
            self.alert(
                "Launcher script missing",
                format!("Could not find {}.", script.display()),
            );
            return;
        }
        if cfg!(windows) {
            // Windows LARP packages read the game folder from game-dir.txt.
            // Passing the executable as an extra argument makes launch.ps1
            // reject the call because its only supported parameter is
            // -SeriesS, so keep the package's file-based contract here.
            let Some(game_dir) = game.parent() else {
                self.alert(
                    "Invalid game path",
                    format!(
                        "Could not determine the folder containing {}.",
                        GAME_EXE_NAME
                    ),
                );
                return;
            };
            let game_dir_file = inst.root_dir.join("game-dir.txt");
            if let Err(error) = fs::write(&game_dir_file, format!("{}\r\n", game_dir.display())) {
                self.alert(
                    "Could not save game folder",
                    format!("{}\n\n{error}", game_dir_file.display()),
                );
                return;
            }
            self.log_line(&format!(
                "[launcher] Windows game folder: {}\n",
                game_dir.display()
            ));
            if !self.sync_integration_settings(&inst.root_dir) {
                return;
            }
        }
        let mut cmd = if cfg!(windows) {
            windows_script_command(&script, &[])
        } else {
            vec![
                "bash".to_string(),
                script.to_string_lossy().into_owned(),
                game.to_string_lossy().into_owned(),
            ]
        };
        if self.cfg.console == "series-s" && !cfg!(windows) {
            cmd.push("--console".into());
            cmd.push("series-s".into());
        }
        if self.start_process(
            Kind::Play,
            &inst.meta.tag,
            cmd,
            if cfg!(windows) {
                inst.root_dir.clone()
            } else {
                inst.root_dir.join(runtime_dir_name())
            },
            env,
        ) {
            self.play_status = format!("Running {}", inst.meta.tag);
            if self.cfg.minimize_on_play {
                self.ctx
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
    }

    fn run_setup(&mut self, check_only: bool) {
        if self.running.is_some() {
            return;
        }
        if cfg!(windows) {
            self.alert(
                "Proton setup unavailable",
                "This is the native Windows build. Proton setup is only available on Linux.",
            );
            return;
        }
        if self.is_neo() {
            self.alert("Neo setup", "Neo packages include their own configure.cmd and copy-from-larp.cmd tools. Use those from the installed LarpNeo folder.");
            return;
        }
        let Some((inst, env)) = self.prepare(!check_only) else {
            return;
        };
        let script = inst
            .root_dir
            .join(runtime_dir_name())
            .join(setup_script_name());
        let mut cmd = if cfg!(windows) {
            vec![
                "cmd.exe".to_string(),
                "/C".to_string(),
                script.to_string_lossy().into_owned(),
            ]
        } else {
            vec!["bash".to_string(), script.to_string_lossy().into_owned()]
        };
        if check_only {
            cmd.push("--check".into());
        }
        if self.start_process(
            Kind::Setup,
            &inst.meta.tag,
            cmd,
            inst.root_dir.join(runtime_dir_name()),
            env,
        ) {
            self.page = Page::Logs;
        }
    }

    fn start_process(
        &mut self,
        kind: Kind,
        tag: &str,
        cmd: Vec<String>,
        cwd: PathBuf,
        env: Vec<(String, String)>,
    ) -> bool {
        let spawned = (|| -> std::io::Result<std::process::Child> {
            std::fs::create_dir_all(cache_dir())?;
            let out = File::create(run_log())?;
            let err = out.try_clone()?;
            let mut command = Command::new(&cmd[0]);
            command
                .args(&cmd[1..])
                .current_dir(&cwd)
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .stdin(Stdio::null())
                .stdout(out)
                .stderr(err);
            #[cfg(unix)]
            command.process_group(0);
            command.spawn()
        })();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                self.alert("Could not start", e.to_string());
                return false;
            }
        };
        let id = self.next_id;
        self.next_id += 1;
        let pid = child.id() as i32;
        let stop_at = Arc::new(AtomicU64::new(0));
        let what = if kind == Kind::Play {
            "game"
        } else {
            "Proton setup"
        };
        self.log_line(&format!(
            "\n[launcher] Starting {what} with {tag}: {}\n",
            cmd.join(" ")
        ));
        self.running = Some(Running {
            id,
            pid,
            kind,
            tag: tag.to_string(),
            started: Instant::now(),
            stop_at: stop_at.clone(),
        });

        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut file = File::open(run_log()).ok();
            let mut buf = vec![0u8; 65536];
            let mut pending: Vec<u8> = Vec::new();
            let mut escalated = false;
            let send = |s: String| {
                if !s.is_empty() {
                    let _ = tx.send(Msg::Log(s));
                    ctx.request_repaint();
                }
            };
            let status = loop {
                let mut got = false;
                if let Some(f) = file.as_mut() {
                    while let Ok(n) = f.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        pending.extend_from_slice(&buf[..n]);
                        got = true;
                    }
                }
                if got {
                    send(take_utf8(&mut pending, false));
                }
                match child.try_wait() {
                    Ok(Some(st)) => break Some(st),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                let req = stop_at.load(Ordering::Relaxed);
                if req != 0 && !escalated && now_ms() > req + 6000 {
                    escalated = true;
                    #[cfg(unix)]
                    unsafe {
                        libc::killpg(pid, libc::SIGKILL)
                    };
                }
                if !got {
                    std::thread::sleep(Duration::from_millis(150));
                }
            };
            if let Some(f) = file.as_mut() {
                let _ = f.read_to_end(&mut pending);
            }
            send(take_utf8(&mut pending, true));
            let (code, signal) = status
                .map(|s| {
                    #[cfg(unix)]
                    {
                        (s.code(), s.signal())
                    }
                    #[cfg(not(unix))]
                    {
                        (s.code(), None)
                    }
                })
                .unwrap_or((None, None));
            let _ = tx.send(Msg::ProcExit { id, code, signal });
            ctx.request_repaint();
        });
        true
    }

    fn stop_process(&mut self) {
        if let Some(r) = &self.running {
            r.stop_at.store(now_ms(), Ordering::Relaxed);
            #[cfg(unix)]
            unsafe {
                libc::killpg(r.pid, libc::SIGTERM)
            };
            self.log_line("[launcher] Stopping…\n");
        }
    }

    fn open_dir(&mut self, p: PathBuf) {
        let _ = std::fs::create_dir_all(&p);
        if !open_with_xdg(&p.to_string_lossy()) {
            self.alert(
                "Could not open",
                format!("No file manager was found. The folder is:\n{}", p.display()),
            );
        }
    }

    fn data_dir(&self) -> PathBuf {
        larp_data_dir(&build_env(&self.cfg).0)
    }

    fn selected_saves_dir(&self) -> Option<PathBuf> {
        self.installed_by_tag(&self.cfg.selected_version)
            .map(|i| saves_dir_for(&i.root_dir))
    }

    fn save_exports_dir(&self) -> PathBuf {
        data_home().join("larp-launcher").join("saves")
    }

    fn create_save_snapshot(&mut self) {
        let Some(source) = self.selected_saves_dir() else {
            self.alert(
                "No version selected",
                "Install and select a version before creating a save snapshot.",
            );
            return;
        };
        match snapshot_saves(
            &source,
            if self.is_neo() { "neo" } else { "regular" },
            &self.cfg.selected_version,
            "manual",
        ) {
            Ok(snapshot) => self.alert(
                "Save snapshot created",
                format!(
                    "Saved {} file(s), {}.\n\n{}",
                    snapshot.files,
                    fmt_size(snapshot.size),
                    snapshot.path.display()
                ),
            ),
            Err(error) => self.alert("Snapshot failed", error),
        }
    }

    fn export_saves_now(&mut self) {
        let Some(source) = self.selected_saves_dir() else {
            self.alert(
                "No version selected",
                "Install and select a version before managing saves.",
            );
            return;
        };
        let tag = safe_dir_name(&self.cfg.selected_version);
        let archive = self
            .save_exports_dir()
            .join(format!("{tag}-{}.zip", now_secs()));
        match export_saves(&source, &archive) {
            Ok(count) => self.alert(
                "Saves exported",
                format!("Exported {count} file(s) to:\n{}", archive.display()),
            ),
            Err(e) => self.alert("Save export failed", e.to_string()),
        }
    }

    fn import_saves_from(&mut self, archive: &PathBuf) {
        let target = self.cfg.selected_version.clone();
        self.import_saves_to_version(archive, &target);
    }

    fn import_saves_to_version(&mut self, archive: &PathBuf, target_tag: &str) {
        let Some(destination_version) = self.installed_by_tag(target_tag).cloned() else {
            self.alert(
                "Version not found",
                format!("Install and select a target version before loading saves:\n{target_tag}"),
            );
            return;
        };
        let destination = saves_dir_for(&destination_version.root_dir);
        if destination.is_dir() {
            let backup = snapshot_saves(
                &destination,
                if self.is_neo() { "neo" } else { "regular" },
                target_tag,
                "before-import",
            );
            if let Err(error) = backup {
                self.alert(
                    "Save import stopped",
                    format!("Could not create the automatic backup:\n{error}"),
                );
                return;
            }
        }
        match import_saves(archive, &destination) {
            Ok(count) => {
                self.alert(
                    "Saves loaded",
                    format!(
                        "Loaded {count} file(s) into {target_tag}:\n{}\n\nA backup of the previous saves was created first.",
                        destination.display()
                    ),
                );
                self.log_line(&format!(
                    "[launcher] Loaded saves from {} into {}.\n",
                    archive.display(),
                    target_tag
                ));
            }
            Err(e) => self.alert("Save load failed", e),
        }
    }

    fn restore_save_snapshot(&mut self, archive: &PathBuf) {
        let Some(_destination) = self.selected_saves_dir() else {
            self.alert(
                "No version selected",
                "Install and select a version before restoring saves.",
            );
            return;
        };
        if !archive.is_file() {
            self.alert(
                "Snapshot not found",
                format!(
                    "The selected snapshot no longer exists:\n{}",
                    archive.display()
                ),
            );
            return;
        }
        self.dialog = Some(Dialog::ConfirmRestoreSave(archive.clone()));
    }

    fn restore_save_snapshot_now(&mut self, archive: &PathBuf, create_backup: bool) {
        let Some(destination) = self.selected_saves_dir() else {
            self.alert(
                "No version selected",
                "Install and select a version before restoring saves.",
            );
            return;
        };
        if destination.is_dir() {
            if create_backup {
                let backup = snapshot_saves(
                    &destination,
                    if self.is_neo() { "neo" } else { "regular" },
                    &self.cfg.selected_version,
                    "before-restore",
                );
                if let Err(error) = backup {
                    self.alert(
                        "Restore stopped",
                        format!("Could not create the backup:\n{error}"),
                    );
                    return;
                }
            }
        }
        match restore_saves(archive, &destination) {
            Ok(count) => {
                self.log_line(&format!(
                    "[launcher] Restored {count} save file(s) from {}.\n",
                    archive.display()
                ));
                self.alert(
                    "Save restored",
                    if create_backup {
                        format!(
                            "Restored {count} file(s) from:\n{}\n\nA backup of the previous saves was created first.",
                            archive.display()
                        )
                    } else {
                        format!(
                            "Restored {count} file(s) from:\n{}\n\nThe previous saves were overwritten.",
                            archive.display()
                        )
                    },
                );
            }
            Err(error) => self.alert("Save restore failed", error),
        }
    }

    fn send_save_snapshot(&mut self, archive: &PathBuf, destination_tag: &str) {
        if self.running.is_some() {
            self.alert(
                "Game is running",
                "Stop the game before sending a save snapshot to another version.",
            );
            return;
        }
        let Some(destination_version) = self.installed_by_tag(destination_tag).cloned() else {
            self.alert(
                "Version not found",
                format!("The destination version is no longer installed:\n{destination_tag}"),
            );
            return;
        };
        let destination = saves_dir_for(&destination_version.root_dir);
        let channel = if self.is_neo() { "neo" } else { "regular" };
        if destination.is_dir() {
            if let Err(error) = snapshot_saves(
                &destination,
                channel,
                destination_tag,
                "before-snapshot-transfer",
            ) {
                self.alert(
                    "Snapshot transfer stopped",
                    format!("Could not back up the destination saves first:\n{error}"),
                );
                return;
            }
        }
        match restore_saves(archive, &destination) {
            Ok(count) => {
                self.log_line(&format!(
                    "[launcher] Sent save snapshot {} to {}.\n",
                    archive.display(),
                    destination_tag
                ));
                self.alert(
                    "Snapshot sent",
                    format!(
                        "Restored {count} file(s) from the snapshot into {destination_tag}.\n\nA backup of the previous destination saves was created first."
                    ),
                );
            }
            Err(error) => self.alert("Snapshot transfer failed", error),
        }
    }

    fn apply(&mut self, act: Act) {
        match act {
            Act::Goto(p) => self.page = p,
            Act::Play => self.on_play(),
            Act::RunSetup(c) => self.run_setup(c),
            Act::Refresh => self.refresh_releases(),
            Act::Install => self.start_install(),
            Act::InstallIntegrations => self.start_integration_install(),
            Act::InstallRuntime(runtime) => self.install_runtime(runtime),
            Act::CancelInstall => {
                if let Some(j) = &self.job {
                    j.cancel.store(true, Ordering::Relaxed);
                }
            }
            Act::UseVersion(t) => {
                self.cfg.selected_version = t;
                self.page = Page::Play;
            }
            Act::LaunchVersion(t) => {
                self.cfg.selected_version = t;
                self.on_play();
            }
            Act::Uninstall(t) => {
                if matches!(&self.running, Some(r) if r.tag == t) {
                    self.alert(
                        "Version is running",
                        format!("{t} is running right now. Stop it first."),
                    );
                } else {
                    self.dialog = Some(Dialog::ConfirmUninstall(t));
                }
            }
            Act::OpenVersion(t) => {
                if let Some(i) = self.installed_by_tag(&t) {
                    let p = i.root_dir.clone();
                    self.open_dir(p);
                }
            }
            Act::ReleasePage(t) => {
                let url = self
                    .release(&t)
                    .map(|r| r.url.clone())
                    .or_else(|| self.installed_by_tag(&t).map(|i| i.meta.url.clone()))
                    .unwrap_or_default();
                if !url.is_empty() {
                    open_with_xdg(&url);
                }
            }
            Act::Browse(t) => self.browse(t),
            Act::Rescan => self.rescan_protons(),
            Act::ClearLog => self.log.clear(),
            Act::CopyLog => self.ctx.copy_text(self.log.clone()),
            Act::OpenPlayLog => {
                let p = self.data_dir().join("play.log");
                if p.is_file() {
                    open_with_xdg(&p.to_string_lossy());
                } else {
                    self.alert(
                        "No play.log yet",
                        format!("{} is created when the game runs.", p.display()),
                    );
                }
            }
            Act::OpenDataDir => {
                let p = self.data_dir();
                self.open_dir(p);
            }
            Act::OpenVersionsDir => self.open_dir(versions_dir_for_setting(
                &self.cfg.versions_path,
                self.is_neo(),
            )),
            Act::ReloadGameSettings => self.reload_game_settings(),
            Act::SaveGameSettings => self.save_game_settings(),
            Act::OpenGameSettings => self.open_game_settings(),
            Act::ExportConfig => {
                let path = data_home().join("larp-launcher").join("config-export.json");
                match write_json(&path, &self.cfg) {
                    Ok(()) => self.alert(
                        "Settings exported",
                        format!("Saved to:\n{}", path.display()),
                    ),
                    Err(e) => self.alert("Export failed", e.to_string()),
                }
            }
            Act::ExportSaves => self.export_saves_now(),
            Act::ImportSaves => self.browse(PickTarget::SavesImport),
            Act::LoadSavesTo => self.browse(PickTarget::SavesImportTo),
            Act::CreateSaveSnapshot => self.create_save_snapshot(),
            Act::RestoreSave(path) => self.restore_save_snapshot(&path),
            Act::DeleteSaveSnapshot(path) => match fs::remove_file(&path) {
                Ok(()) => self.log_line(&format!(
                    "[launcher] Deleted save snapshot {}.\n",
                    path.display()
                )),
                Err(error) => self.alert("Snapshot delete failed", error.to_string()),
            },
            Act::SendSaveSnapshot {
                archive,
                destination_tag,
            } => self.send_save_snapshot(&archive, &destination_tag),
            Act::SelectSaveVersion(tag) => {
                self.cfg.selected_version = tag;
                self.page = Page::Saves;
            }
            Act::OpenSaves => {
                if let Some(path) = self.selected_saves_dir() {
                    self.open_dir(path);
                }
            }
            Act::OpenSaveExports => self.open_dir(self.save_exports_dir()),
            Act::ToggleMod(path) => self.toggle_mod(&path),
            Act::RemoveMod(path) => self.remove_mod(&path),
            Act::OpenMods => self.open_mods_folder(),
            Act::InstallAchievements => self.install_achievements(),
            Act::OpenAchievementsDir => self.open_achievements_dir(),
            Act::OpenUrl(url) => {
                open_with_xdg(&url);
            }
            Act::InstallMfg => self.install_mfg(),
            Act::SetNeo(neo) => self.switch_channel(neo),
            Act::CheckLauncherUpdate => self.check_launcher_update(),
            Act::ApplyLauncherUpdate => self.start_launcher_update(),
            Act::InstallLauncherToLocalBin => match install_launcher_to_local_bin() {
                Ok(path) => {
                    self.launcher_install_status = format!("Installed to {}.", path.display());
                    self.log_line(&format!(
                        "[launcher] Installed launcher to {}.\n",
                        path.display()
                    ));
                }
                Err(error) => {
                    self.launcher_install_status = format!("Install failed: {error}");
                    self.alert("Launcher install failed", error);
                }
            },
        }
    }

    // ---------------------------------------------------------------- pages

    fn sidebar(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        egui::SidePanel::left("side")
            .exact_width(if self.cfg.modern_ui { 244.0 } else { 220.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(if self.cfg.modern_ui { MODERN_SIDE } else { SIDE }).stroke(Stroke::new(
                1.0_f32,
                if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
            )))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(16.0);
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if self.is_neo() { "LARP NEO" } else { "LARP" })
                                .size(24.0)
                                .strong(),
                        );
                        if self.is_neo() {
                            ui.small_button("?").on_hover_text("LarpCity Neo is the experimental Windows C++ edition. It installs separately in LarpNeo and does not replace regular LarpCity.");
                        }
                    });
                    ui.label(muted("LarpCity desktop launcher"));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        badge(ui, if self.is_neo() { "NEO" } else { "NORMAL" }, self.accent());
                        ui.label(muted(format!("v{APP_VERSION}")));
                    });
                    });
                ui.add_space(18.0);
                ui.label(muted(if self.cfg.modern_ui { "WORKSPACE" } else { "NAVIGATION" }).strong());
                ui.add_space(6.0);
                for (page, label) in [
                    (Page::Play, "Play"),
                    (Page::Versions, "Versions"),
                    (Page::Saves, "Saves"),
                    (Page::Runtimes, "Runtimes"),
                    (Page::Mods, "Mods"),
                    (Page::Achievements, "Achievements"),
                    (Page::Settings, "Settings"),
                    (Page::Logs, "Logs"),
                    (Page::Info, "Info"),
                ] {
                    let active = self.page == page
                        || (page == Page::Settings && self.page == Page::GameSettings);
                    let selectable = match page {
                        Page::Mods => self.mods_supported(),
                        Page::Achievements => self.achievements_supported(),
                        _ => true,
                    };
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), if self.cfg.modern_ui { 48.0 } else { 44.0 }),
                        Sense::click(),
                    );
                    if active || (selectable && resp.hovered()) {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(if self.cfg.modern_ui { 10 } else { 6 }),
                            if active {
                                if selectable {
                                    if self.cfg.modern_ui { MODERN_PANEL2 } else { PANEL }
                                } else if self.cfg.modern_ui {
                                    MODERN_PANEL2.gamma_multiply(0.65)
                                } else {
                                    PANEL.gamma_multiply(0.65)
                                }
                            } else {
                                if self.cfg.modern_ui {
                                    Color32::from_rgb(0x16, 0x25, 0x2d)
                                } else {
                                    Color32::from_rgb(0x22, 0x23, 0x25)
                                }
                            },
                        );
                    }
                    if active && selectable {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                rect.min + Vec2::new(2.0, if self.cfg.modern_ui { 7.0 } else { 5.0 }),
                                Vec2::new(4.0, rect.height() - if self.cfg.modern_ui { 14.0 } else { 10.0 }),
                            ),
                            CornerRadius::same(2),
                            self.accent(),
                        );
                    }
                    ui.painter().text(
                        egui::pos2(rect.min.x + 16.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(if self.cfg.modern_ui { 15.5 } else { 16.0 }),
                        if !selectable {
                            MUTED.gamma_multiply(0.55)
                        } else if active || resp.hovered() {
                            TEXT
                        } else {
                            MUTED
                        },
                    );
                    let resp = resp.on_hover_cursor(if selectable {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::NotAllowed
                    });
                    let resp = if selectable {
                        resp
                    } else if page == Page::Achievements {
                        resp.on_hover_text("Achievements are available for regular LARP Windows and Linux/Proton builds, but not Neo.")
                    } else {
                        resp.on_hover_text("Mods are disabled for Windows Neo builds.")
                    };
                    if selectable && resp.clicked() {
                        acts.push(Act::Goto(page));
                    }
                }
                if !self.umu_found {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width(180.0);
                            ui.label(
                                RichText::new("umu-run is missing. Install umu-launcher to play.")
                                    .color(WARN)
                                    .size(12.5),
                            );
                        });
                    });
                }

                // Keep the footer at the bottom without giving its card the full
                // remaining sidebar height. The frame itself is content-sized;
                // only the spacer expands to fill the unused area.
                let footer_height = if self.cfg.modern_ui { 96.0 } else { 92.0 };
                let remaining = (ui.available_height() - footer_height).max(0.0);
                if remaining > 0.0 {
                    ui.add_space(remaining);
                }
                egui::Frame::NONE
                    .fill(if self.cfg.modern_ui {
                        MODERN_PANEL.gamma_multiply(0.78)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if self.cfg.modern_ui {
                        Stroke::new(1.0_f32, MODERN_BORDER)
                    } else {
                        Stroke::NONE
                    })
                    .inner_margin(if self.cfg.modern_ui {
                        Margin::symmetric(10, 8)
                    } else {
                        Margin::symmetric(8, 6)
                    })
                    .corner_radius(if self.cfg.modern_ui { 12 } else { 0 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(if self.cfg.modern_ui {
                            RichText::new("BUILD CHANNEL").color(MINT).strong()
                        } else {
                            muted("BUILD CHANNEL").strong()
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                        let before = self.cfg.neo_enabled;
                        ui.add_enabled_ui(cfg!(windows), |ui| {
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut self.cfg.neo_enabled, false, "Normal");
                                ui.selectable_value(&mut self.cfg.neo_enabled, true, "Neo");
                            });
                        });
                        if before != self.cfg.neo_enabled {
                            acts.push(Act::SetNeo(self.cfg.neo_enabled));
                        }
                        ui.add_space(4.0);
                        ui.label(muted(format!("{} · GPU: {}", platform_label(), self.gpu.vendor)));
                    });
            });
    }

    fn page_play(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let running_play = self.running_play();
        let busy_setup = self.running.is_some() && !running_play;

        egui::TopBottomPanel::bottom("playbar")
            .exact_height(104.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(if self.cfg.modern_ui {
                        MODERN_PANEL
                    } else {
                        PANEL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if self.cfg.modern_ui {
                            MODERN_BORDER
                        } else {
                            BORDER
                        },
                    )),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let left = egui::Rect::from_min_size(
                    rect.min + Vec2::new(28.0, 18.0),
                    Vec2::new(300.0, 70.0),
                );
                ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(muted("Version"));
                            let tags: Vec<String> =
                                self.installed.iter().map(|i| i.meta.tag.clone()).collect();
                            let shown = if self.cfg.selected_version.is_empty() {
                                "None installed".to_string()
                            } else {
                                self.cfg.selected_version.clone()
                            };
                            egui::ComboBox::from_id_salt("play_version")
                                .width(170.0)
                                .height(300.0)
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    for t in &tags {
                                        ui.selectable_value(
                                            &mut self.cfg.selected_version,
                                            t.clone(),
                                            t,
                                        );
                                    }
                                });
                        });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(muted("Console"));
                            let shown = if self.cfg.console == "series-s" {
                                "Series S"
                            } else {
                                "Series X"
                            };
                            egui::ComboBox::from_id_salt("play_console")
                                .width(96.0)
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.cfg.console,
                                        "series-x".to_string(),
                                        "Series X",
                                    );
                                    ui.selectable_value(
                                        &mut self.cfg.console,
                                        "series-s".to_string(),
                                        "Series S",
                                    );
                                });
                        });
                    });
                });

                // Centre the button in the space between the dropdowns and the game info.
                let gap_l = rect.min.x + 28.0 + 300.0 + 12.0;
                let gap_r = rect.max.x - 28.0 - 200.0 - 12.0;
                let center = egui::Rect::from_center_size(
                    egui::pos2((gap_l + gap_r) / 2.0, rect.center().y),
                    Vec2::new(230.0, 84.0),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(center)
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let (text, fill) = if running_play {
                            ("Stop", RED)
                        } else if busy_setup {
                            ("Setting up…", self.accent())
                        } else {
                            ("Play", self.accent())
                        };
                        if color_button(
                            ui,
                            RichText::new(text).size(22.0).strong(),
                            fill,
                            !busy_setup,
                            Vec2::new(210.0, 54.0),
                        )
                        .clicked()
                        {
                            acts.push(Act::Play);
                        }
                        ui.label(muted(self.play_status.clone()));
                        ui.label(
                            RichText::new(format!(
                                "Total playtime: {}",
                                fmt_playtime(self.total_play_seconds())
                            ))
                            .size(11.5)
                            .color(MUTED),
                        );
                    },
                );

                let right = egui::Rect::from_min_max(
                    egui::pos2(rect.max.x - 28.0 - 200.0, rect.min.y + 18.0),
                    egui::pos2(rect.max.x - 28.0, rect.max.y - 10.0),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(right)
                        .layout(egui::Layout::top_down(egui::Align::Max)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(muted("Game"));
                        let path = self.configured_game_path();
                        let count = path.chars().count();
                        let (text, color) = if path.is_empty() {
                            ("Not set".to_string(), WARN)
                        } else if resolve_game(&path).is_none() {
                            ("Game not found".to_string(), WARN)
                        } else if count > 26 {
                            (
                                format!("…{}", path.chars().skip(count - 25).collect::<String>()),
                                TEXT,
                            )
                        } else {
                            (path, TEXT)
                        };
                        ui.label(RichText::new(text).color(color));
                        let link = ui.add(
                            egui::Label::new(
                                RichText::new("Change game folder")
                                    .color(if self.is_neo() { BLUE } else { OK })
                                    .size(12.5),
                            )
                            .sense(Sense::click()),
                        );
                        if link
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            acts.push(Act::Goto(Page::Settings));
                        }
                    },
                );
            });

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Play",
                    if running_play {
                        "LARP is running — the launcher will stay available in the background."
                    } else {
                        "Choose an installed build, then launch LARP with one click."
                    },
                    self.accent(),
                    self.cfg.modern_ui,
                );
                let update_notice = self
                    .launcher_update
                    .as_ref()
                    .map(|update| (update.version.clone(), update.release_url.clone()));
                let can_update = update_notice.is_some()
                    && !self.launcher_checking
                    && !self.launcher_updating
                    && self.running.is_none()
                    && self.job.is_none();
                if let Some((version, release_url)) = update_notice {
                    egui::Frame::NONE
                        .fill(if self.cfg.modern_ui {
                            Color32::from_rgb(0x3a, 0x32, 0x20)
                        } else {
                            Color32::from_rgb(0x4a, 0x3d, 0x20)
                        })
                        .stroke(Stroke::new(1.0_f32, WARN))
                        .inner_margin(if self.cfg.modern_ui { 14 } else { 12 })
                        .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Launcher update {version} is available."
                                    ))
                                    .color(WARN)
                                    .strong(),
                                );
                                if ui
                                    .add_enabled(can_update, egui::Button::new("Update now"))
                                    .clicked()
                                {
                                    acts.push(Act::ApplyLauncherUpdate);
                                }
                                if !release_url.is_empty() && button(ui, "Release notes").clicked()
                                {
                                    acts.push(Act::OpenUrl(release_url.clone()));
                                }
                            });
                        });
                    ui.add_space(10.0);
                }
                if self.cfg.modern_ui {
                    self.modern_play_banner(
                        ui,
                        self.installed_by_tag(&self.cfg.selected_version).is_some(),
                    );
                    ui.add_space(12.0);
                }
                let sel = self
                    .installed_by_tag(&self.cfg.selected_version)
                    .map(|i| i.meta.clone());
                let (title, sub, notes) = match &sel {
                    Some(meta) => {
                        let (name, pre, date, body) = match self.release(&meta.tag) {
                            Some(r) => (
                                r.name.clone(),
                                r.prerelease,
                                r.published.clone(),
                                r.body.clone(),
                            ),
                            None => (
                                meta.name.clone(),
                                meta.prerelease,
                                meta.published.clone(),
                                meta.body.clone(),
                            ),
                        };
                        let name = if name.trim().is_empty() {
                            meta.tag.clone()
                        } else {
                            name
                        };
                        let kind = if pre { "Test build" } else { "Stable build" };
                        let mut sub = if date.is_empty() {
                            kind.to_string()
                        } else {
                            format!("{kind}, released {}", fmt_date(&date))
                        };
                        if !meta.copied_from.is_empty() {
                            sub.push_str(&format!(", built from a copy of {}", meta.copied_from));
                        }
                        let notes = clean_notes(&body);
                        (
                            name,
                            sub,
                            if notes.is_empty() {
                                "No release notes.".to_string()
                            } else {
                                notes
                            },
                        )
                    }
                    None => (
                        "No version installed".into(),
                        "Open Versions, pick a build and press Install.".into(),
                        String::new(),
                    ),
                };
                card_frame(self.cfg.modern_ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title.clone()).size(20.0).strong());
                            ui.label(muted(sub.clone()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if let Some(meta) = &sel {
                                badge(
                                    ui,
                                    if meta.prerelease {
                                        "TEST BUILD"
                                    } else {
                                        "STABLE"
                                    },
                                    if meta.prerelease { WARN } else { OK },
                                );
                            } else {
                                badge(ui, "NOT INSTALLED", WARN);
                            }
                        });
                    });
                });

                if let Some(s) = self.releases.iter().find(|r| !r.prerelease) {
                    let newest = self
                        .installed
                        .iter()
                        .map(|i| i.meta.published.as_str())
                        .max()
                        .unwrap_or("");
                    if !self.is_installed(&s.tag) && s.published.as_str() > newest {
                        let r = ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} is available. Open Versions to install it.",
                                    s.tag
                                ))
                                .color(WARN),
                            )
                            .sense(Sense::click()),
                        );
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            acts.push(Act::Goto(Page::Versions));
                        }
                    }
                }
                ui.add_space(6.0);
                if sel.is_none() {
                    card_frame(self.cfg.modern_ui).show(ui, |ui| {
                        ui.label(
                            RichText::new("Welcome to LARP Launcher")
                                .size(17.0)
                                .strong(),
                        );
                        ui.label(muted("Follow these three steps to get started:"));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (number, text) in [
                                ("1", "Open Versions"),
                                ("2", "Install a build"),
                                ("3", "Return here and press Play"),
                            ] {
                                ui.horizontal(|ui| {
                                    badge(ui, number, self.accent());
                                    ui.label(text);
                                });
                            }
                        });
                        ui.add_space(8.0);
                        if color_button(
                            ui,
                            RichText::new("Browse available versions").strong(),
                            self.accent(),
                            true,
                            Vec2::new(220.0, 34.0),
                        )
                        .clicked()
                        {
                            acts.push(Act::Goto(Page::Versions));
                        }
                    });
                    ui.add_space(10.0);
                }
                let h = (ui.available_height() - 28.0).max(60.0);
                egui::Frame::NONE
                    .fill(if self.cfg.modern_ui {
                        MODERN_PANEL
                    } else {
                        PANEL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if self.cfg.modern_ui {
                            MODERN_BORDER
                        } else {
                            BORDER
                        },
                    ))
                    .inner_margin(if self.cfg.modern_ui { 16 } else { 14 })
                    .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(ui.available_width(), h));
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(h)
                            .show(ui, |ui| {
                                ui.label(muted("Release notes"));
                                ui.add_space(4.0);
                                ui.label(notes);
                            });
                    });
            });
    }

    fn page_versions(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        // Keep the dropdown selection valid and suggest a base to copy.
        let visible_tags: Vec<String> = self
            .visible_releases()
            .iter()
            .map(|r| r.tag.clone())
            .collect();
        if !visible_tags.contains(&self.install_pick) {
            self.install_pick = visible_tags
                .iter()
                .find(|t| !self.is_installed(t))
                .or(visible_tags.first())
                .cloned()
                .unwrap_or_default();
        }
        if self.last_target != self.install_pick {
            self.last_target = self.install_pick.clone();
            self.base_pick = if self.is_neo() {
                None
            } else {
                self.release(&self.install_pick)
                    .cloned()
                    .and_then(|r| self.suggest_base(&r))
            };
        }
        if let Some(b) = self.base_pick.clone() {
            if !self.is_installed(&b) {
                self.base_pick = None;
            }
        }

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
            page_heading(
                ui,
                "Versions",
                if self.is_neo() {
                    "Experimental Neo builds, kept separate from regular LARP versions."
                } else {
                    "Install, update, and choose the LARP build used by Play."
                },
                self.accent(),
                self.cfg.modern_ui,
            );
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.fetching, egui::Button::new("Refresh")).clicked() {
                        acts.push(Act::Refresh);
                    }
                    ui.checkbox(&mut self.cfg.show_test_builds, "Show test builds");
                });
            });
            let (status, warn) = self.rel_status.clone();
            ui.horizontal_wrapped(|ui| {
                badge(ui, platform_label(), self.accent());
                if cfg!(windows) {
                    badge(ui, self.gpu.vendor.clone(), MUTED);
                }
                ui.label(RichText::new(status).color(if warn { WARN } else { MUTED }).size(12.5));
            });
            if !self.repository_warning.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(self.repository_warning.clone()).color(WARN).size(12.5));
            }
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Have a LARP folder already?" ).strong());
                ui.label(muted("Register it here and choose its build metadata."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "Add existing installation").clicked() {
                        acts.push(Act::Browse(PickTarget::ExistingInstall));
                    }
                });
            });
            ui.add_space(6.0);

            card_frame(self.cfg.modern_ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Install or update a version").size(17.0).strong());
                ui.label(muted("Fresh downloads are safest. Installs are transactional: a failed update is rolled back automatically, partial files are removed, and the previous installed version stays untouched."));
                ui.add_space(4.0);
                let target = self.release(&self.install_pick).cloned();
                let installed_already = target.as_ref().map(|r| self.is_installed(&r.tag)).unwrap_or(false);

                let rows: Vec<(String, String)> = self
                    .visible_releases()
                    .iter()
                    .map(|r| {
                        let kind = if r.prerelease { "TEST BUILD" } else { "stable" };
                        let mark = if self.is_installed(&r.tag) { "  (installed)" } else { "" };
                        (r.tag.clone(), format!("{}   {kind}, {}{mark}", r.tag, fmt_date(&r.published)))
                    })
                    .collect();
                let base_rows: Vec<(String, String)> = self
                    .installed
                    .iter()
                    .filter(|_| !self.is_neo())
                    .filter(|i| i.meta.tag != self.install_pick)
                    .map(|i| (i.meta.tag.clone(), format!("Copy {}", i.meta.tag)))
                    .collect();

                egui::Grid::new("install_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                    ui.label("Version");
                    let shown = rows.iter().find(|(t, _)| *t == self.install_pick).map(|(_, l)| l.clone()).unwrap_or_else(|| "No releases yet".into());
                    egui::ComboBox::from_id_salt("install_target").width(440.0).height(360.0).selected_text(shown).show_ui(ui, |ui| {
                        for (tag, label) in &rows {
                            ui.selectable_value(&mut self.install_pick, tag.clone(), label);
                        }
                    });
                    ui.end_row();

                    ui.label("Start from");
                    let shown = match &self.base_pick {
                        Some(t) => format!("Copy {t}"),
                        None => "Fresh download (full package)".into(),
                    };
                    egui::ComboBox::from_id_salt("install_base").width(440.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.base_pick, None, "Fresh download (full package)");
                        for (tag, label) in &base_rows {
                            ui.selectable_value(&mut self.base_pick, Some(tag.clone()), label);
                        }
                    });
                    ui.end_row();
                });

                if let Some(rel) = &target {
                    let base = self.base_pick.as_ref().and_then(|t| self.installed_by_tag(t));
                    let explain = match (base, &rel.update) {
                        (Some(b), Some(u)) => format!(
                            "Copies {} ({}), downloads the update package ({}) and replaces the copied files with the files from {}. Your options.ini and controls.ini are kept.",
                            b.meta.tag,
                            self.installed_size(b)
                                .map(fmt_size)
                                .unwrap_or_else(|| "calculating…".into()),
                            fmt_size(u.size),
                            rel.tag
                        ),
                        (Some(b), None) => format!(
                            "Copies {}, then downloads the full package ({}) and replaces the copied files with the files from {} (this release has no small update package).",
                            b.meta.tag,
                            fmt_size(rel.full.size),
                            rel.tag
                        ),
                        (None, _) => format!("Downloads the full package ({}).", fmt_size(rel.full.size)),
                    };
                    ui.label(muted(if installed_already { format!("{} is already installed.", rel.tag) } else { explain }));
                    if !installed_already {
                        let pkg = if self.base_pick.is_some() {
                            rel.update.as_ref().unwrap_or(&rel.full)
                        } else {
                            &rel.full
                        };
                        let checksum = if !pkg.sha256.is_empty() {
                            "SHA-256 supplied by the release"
                        } else if !pkg.checksum_url.is_empty() {
                            "SHA-256 sidecar will be downloaded and verified"
                        } else {
                            "No SHA-256 checksum published — install will be blocked"
                        };
                        ui.label(RichText::new(checksum).color(if pkg.sha256.is_empty() && pkg.checksum_url.is_empty() { WARN } else { OK }).size(12.5));
                        if let Some(free) = free_space(&versions_dir_for_setting(&self.cfg.versions_path, rel.neo)) {
                            ui.label(muted(format!("Disk space before download: {} free.", fmt_size(free))));
                        }
                    }
                }
                ui.add_space(4.0);

                match &self.job {
                    None => {
                        let can = target.is_some() && !installed_already;
                        if color_button(ui, RichText::new("Install").strong(), self.accent(), can, Vec2::new(120.0, 32.0)).clicked() {
                            acts.push(Act::Install);
                        }
                    }
                    Some(job) => {
                        let (stage, done, total) = job.progress.lock().map(|p| p.clone()).unwrap_or_default();
                        let frac = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
                        let remaining = total.saturating_sub(done);
                        let eta = if done > 0 && total > done {
                            fmt_duration(remaining as f64 * job.started.elapsed().as_secs_f64() / done as f64)
                        } else {
                            "calculating…".into()
                        };
                        let detail = if total > 0 {
                            format!("{stage} {}: {} / {} • {} remaining • ETA {}", job.tag, fmt_size(done), fmt_size(total), fmt_size(remaining), eta)
                        } else {
                            format!("{stage} {}…", job.tag)
                        };
                        ui.horizontal(|ui| {
                            ui.add(egui::ProgressBar::new(frac).desired_width((ui.available_width() - 110.0).max(100.0)).fill(self.accent()).text(detail));
                            if button(ui, "Cancel").clicked() {
                                acts.push(Act::CancelInstall);
                            }
                        });
                    }
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Installed versions").size(18.0).strong());
                ui.label(muted(format!("{} available locally", self.installed.len())));
            });
            if self.installed.is_empty() {
                card_frame(self.cfg.modern_ui).show(ui, |ui| {
                    ui.label(RichText::new("Nothing installed yet").strong());
                    ui.label(muted("Choose a release above and press Install. Your saves and launcher settings stay separate from the version files."));
                });
            }
            let rows: Vec<(String, String, String, String, Option<u64>, u64, u64, bool, bool, bool)> = self
                .installed
                .iter()
                .map(|i| {
                    let name = self.release(&i.meta.tag).map(|r| r.name.clone()).unwrap_or_else(|| i.meta.name.clone());
                    let external = !i.meta.external_path.is_empty();
                    let from = if external {
                        format!("imported from {}", i.root_dir.display())
                    } else if i.meta.copied_from.is_empty() {
                        String::new()
                    } else {
                        format!("copied from {}", i.meta.copied_from)
                    };
                    let has_url = self
                        .release(&i.meta.tag)
                        .map(|release| !release.url.is_empty())
                        .unwrap_or(!i.meta.url.is_empty());
                    (
                        i.meta.tag.clone(),
                        name,
                        fmt_date(&i.meta.published),
                        from,
                        self.installed_size(i),
                        self.installed_play_seconds(i),
                        i.meta.last_used,
                        i.meta.prerelease,
                        external,
                        has_url,
                    )
                })
                .collect();
            let selected = self.cfg.selected_version.clone();
            let running_tag = self.running.as_ref().map(|r| r.tag.clone());
            egui::ScrollArea::vertical()
                .id_salt("settings_page_scroll")
                .max_height(ui.available_height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                for (tag, name, date, from, size, play_seconds, last_used, is_test, external, has_url) in rows {
                    egui::Frame::NONE
                        .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                        ))
                        .inner_margin(if self.cfg.modern_ui {
                            Margin::symmetric(16, 12)
                        } else {
                            Margin::symmetric(14, 10)
                        })
                        .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                        .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&tag).strong().color(OK));
                            if external {
                                badge(ui, "IMPORTED", WARN);
                            } else if is_test {
                                badge(ui, "TEST BUILD", WARN);
                            } else {
                                badge(ui, "STABLE", OK);
                            }
                            if tag == selected {
                                ui.label(muted("selected for Play"));
                            }
                        });
                        let mut line = name.clone();
                        if !date.is_empty() {
                            line.push_str(&format!("   {date}"));
                        }
                        if !from.is_empty() {
                            line.push_str(&format!("   {from}"));
                        }
                        ui.label(muted(line));
                        ui.label(muted(format!(
                            "Installed size: {} • Playtime: {} • Last used: {}",
                            size.map(fmt_size).unwrap_or_else(|| "calculating…".into()),
                            fmt_playtime(play_seconds),
                            fmt_timestamp(last_used)
                        )));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            let in_use = running_tag.as_deref() == Some(tag.as_str());
                            if ui
                                .add_enabled(!in_use, egui::Button::new("Launch this version"))
                                .clicked()
                            {
                                acts.push(Act::LaunchVersion(tag.clone()));
                            }
                            if ui
                                .add_enabled(tag != selected, egui::Button::new("Set as default"))
                                .clicked()
                            {
                                acts.push(Act::UseVersion(tag.clone()));
                            }
                            if button(ui, "Open folder").clicked() {
                                acts.push(Act::OpenVersion(tag.clone()));
                            }
                            if has_url && button(ui, "Release page").clicked() {
                                acts.push(Act::ReleasePage(tag.clone()));
                            }
                            let remove_label = if external { "Remove" } else { "Uninstall" };
                            if ui
                                .add_enabled(!in_use, egui::Button::new(remove_label))
                                .clicked()
                            {
                                acts.push(Act::Uninstall(tag.clone()));
                            }
                        });
                    });
                }
            });
        });
    }

    fn page_saves(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let channel = if self.is_neo() { "neo" } else { "regular" };
        let selected = self.cfg.selected_version.clone();
        let installed = self.installed.clone();
        let installed_tags: Vec<String> = installed
            .iter()
            .map(|version| version.meta.tag.clone())
            .collect();

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Saves",
                    "Back up, import, and restore LARP saves for each installed version.",
                    self.accent(),
                    self.cfg.modern_ui,
                );

                if installed.is_empty() {
                    card_frame(self.cfg.modern_ui).show(ui, |ui| {
                        ui.label(RichText::new("No installed versions").strong());
                        ui.label(muted(
                            "Install a LARP version first. Save snapshots are kept separately from version files.",
                        ));
                    });
                    return;
                }

                card_frame(self.cfg.modern_ui).show(ui, |ui| {
                    ui.label(RichText::new("Global save manager").size(17.0).strong());
                    ui.label(muted(
                        "Load an exported save archive into any installed version. A backup is created before the existing saves are changed.",
                    ));
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Load to:");
                        egui::ComboBox::from_id_salt("global_save_load_target")
                            .width(220.0)
                            .selected_text(if self.save_load_target.is_empty() {
                                "Choose a version"
                            } else {
                                self.save_load_target.as_str()
                            })
                            .show_ui(ui, |ui| {
                                for tag in &installed_tags {
                                    ui.selectable_value(
                                        &mut self.save_load_target,
                                        tag.clone(),
                                        tag,
                                    );
                                }
                            });
                        if button(ui, "Load save archive…").clicked() {
                            acts.push(Act::LoadSavesTo);
                        }
                    });
                    ui.label(muted(
                        "Save archives use the same LARP save format, so they can be moved between compatible versions.",
                    ));
                });
                ui.add_space(12.0);

                if let Some(current) = self.installed_by_tag(&selected) {
                    card_frame(self.cfg.modern_ui).show(ui, |ui| {
                        ui.label(RichText::new("Save tools").size(17.0).strong());
                        ui.label(muted(format!(
                            "Managing saves for {}: {}",
                            current.meta.tag,
                            saves_dir_for(&current.root_dir).display()
                        )));
                        ui.horizontal_wrapped(|ui| {
                            if button(ui, "Create snapshot").clicked() {
                                acts.push(Act::CreateSaveSnapshot);
                            }
                            if button(ui, "Export saves").clicked() {
                                acts.push(Act::ExportSaves);
                            }
                            if button(ui, "Import saves…").clicked() {
                                acts.push(Act::ImportSaves);
                            }
                            if button(ui, "Open save folder").clicked() {
                                acts.push(Act::OpenSaves);
                            }
                            if button(ui, "Open exports folder").clicked() {
                                acts.push(Act::OpenSaveExports);
                            }
                        });
                        ui.label(muted(
                            "Imports create a dated backup automatically. Restoring a snapshot asks whether to overwrite directly or create a backup first.",
                        ));
                    });
                    ui.add_space(12.0);
                }

                egui::ScrollArea::vertical()
                    .id_salt("saves_page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for installed_version in installed {
                            let tag = installed_version.meta.tag.clone();
                            let is_selected = tag == selected;
                            let snapshots = list_save_snapshots(channel, &tag);
                            let name = self
                                .release(&tag)
                                .map(|release| release.name.clone())
                                .unwrap_or_else(|| installed_version.meta.name.clone());
                            let size = self.installed_size(&installed_version);

                            egui::Frame::NONE
                                .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                                ))
                                .inner_margin(if self.cfg.modern_ui {
                                    Margin::symmetric(16, 12)
                                } else {
                                    Margin::symmetric(14, 10)
                                })
                                .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&tag).strong().color(OK));
                                        if installed_version.meta.prerelease {
                                            badge(ui, "TEST BUILD", WARN);
                                        } else {
                                            badge(ui, "STABLE", OK);
                                        }
                                        if is_selected {
                                            ui.label(muted("selected for Play"));
                                        }
                                    });
                                    ui.label(muted(name));
                                    ui.label(muted(format!(
                                        "Installed size: {} • Last used: {}",
                                        size.map(fmt_size)
                                            .unwrap_or_else(|| "calculating…".into()),
                                        fmt_timestamp(installed_version.meta.last_used)
                                    )));
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if !is_selected && button(ui, "Manage saves").clicked() {
                                            acts.push(Act::SelectSaveVersion(tag.clone()));
                                        }
                                        if is_selected && button(ui, "Create snapshot").clicked() {
                                            acts.push(Act::CreateSaveSnapshot);
                                        }
                                        if snapshots.is_empty() {
                                            ui.label(muted("No snapshots yet."));
                                        } else {
                                            ui.label(muted(format!(
                                                "{} snapshot(s)",
                                                snapshots.len()
                                            )));
                                        }
                                    });

                                    for snapshot in snapshots {
                                        let label = format!("Save — {}", fmt_timestamp(snapshot.created));
                                        egui::Frame::NONE
                                            .fill(if self.cfg.modern_ui { MODERN_PANEL2 } else { PANEL2 })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                                            ))
                                            .inner_margin(if self.cfg.modern_ui {
                                                Margin::symmetric(12, 9)
                                            } else {
                                                Margin::symmetric(10, 7)
                                            })
                                            .corner_radius(if self.cfg.modern_ui { 10 } else { 6 })
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    badge(ui, "SNAPSHOT", self.accent());
                                                    ui.label(RichText::new(label).strong());
                                                });
                                                ui.label(muted(format!(
                                                    "Created: {} • Size: {}",
                                                    fmt_timestamp(snapshot.created),
                                                    fmt_size(snapshot.size)
                                                )));
                                                ui.horizontal_wrapped(|ui| {
                                                    if button(ui, "Restore save").clicked() {
                                                        if !is_selected {
                                                            acts.push(Act::SelectSaveVersion(tag.clone()));
                                                        }
                                                        acts.push(Act::RestoreSave(snapshot.path.clone()));
                                                    }
                                                    if installed_tags.len() > 1 {
                                                        egui::ComboBox::from_id_salt(format!(
                                                            "send_snapshot_to_{}",
                                                            snapshot.path.display()
                                                        ))
                                                        .width(165.0)
                                                        .selected_text("Send to version…")
                                                        .show_ui(ui, |ui| {
                                                            for destination_tag in &installed_tags {
                                                                if destination_tag == &tag {
                                                                    continue;
                                                                }
                                                                if ui
                                                                    .selectable_label(false, destination_tag)
                                                                    .clicked()
                                                                {
                                                                    acts.push(Act::SendSaveSnapshot {
                                                                        archive: snapshot.path.clone(),
                                                                        destination_tag: destination_tag.clone(),
                                                                    });
                                                                }
                                                            }
                                                        });
                                                    }
                                                    if button(ui, "Delete snapshot").clicked() {
                                                        acts.push(Act::DeleteSaveSnapshot(snapshot.path.clone()));
                                                    }
                                                });
                                            });
                                        ui.add_space(6.0);
                                    }
                                });
                            ui.add_space(10.0);
                        }
                    });
            });
    }

    fn page_mods(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if !self.mods_supported() {
            egui::CentralPanel::default()
                .frame(page_frame(18, self.cfg.modern_ui))
                .show(ctx, |ui| {
                    page_heading(
                        ui,
                        "Mods",
                        "User mods are not available for LARP Neo builds.",
                        self.accent(),
                        self.cfg.modern_ui,
                    );
                    card_frame(self.cfg.modern_ui).show(ui, |ui| {
                        ui.label(
                            RichText::new("Mods disabled for LARP Neo")
                                .size(18.0)
                                .strong()
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        ui.label(muted(
                            "Windows Neo uses a separate native C++ build layout. The launcher will not install, enable, or load user DLL/ASI mods for Neo.",
                        ));
                        ui.add_space(5.0);
                        ui.label(
                            RichText::new(
                                "Switch the build channel to Normal to manage mods for regular LARP versions.",
                            )
                            .color(WARN),
                        );
                    });
                });
            return;
        }
        let installed = self.installed.clone();
        let mut target_tag = if self.cfg.mods_version.trim().is_empty() {
            self.cfg.selected_version.clone()
        } else {
            self.cfg.mods_version.clone()
        };
        if !installed
            .iter()
            .any(|installed| installed.meta.tag == target_tag)
        {
            target_tag = installed
                .iter()
                .find(|installed| installed.meta.tag == self.cfg.selected_version)
                .or_else(|| installed.first())
                .map(|installed| installed.meta.tag.clone())
                .unwrap_or_default();
        }
        let target = installed
            .iter()
            .find(|installed| installed.meta.tag == target_tag)
            .cloned();
        let mods = target
            .as_ref()
            .map(|installed| {
                list_mod_files(&installed.root_dir)
                    .into_iter()
                    .filter(|mod_file| !is_managed_achievement_name(&mod_file.name))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let idle = self.running.is_none() && self.job.is_none();

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Mods",
                    "Install trusted user plugins into one selected LARP version.",
                    self.accent(),
                    self.cfg.modern_ui,
                );
                egui::ScrollArea::vertical()
                    .id_salt("mods_page_scroll")
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.label(RichText::new("Safety warning").size(17.0).strong());
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(
                                    "Mods can cause crashes, instability, or save problems. User-provided mods are not verified to be safe by the launcher. Only install files you trust and keep a backup of your saves.",
                                )
                                .color(WARN),
                            );
                            ui.add_space(5.0);
                            ui.checkbox(
                                &mut self.cfg.mods_enabled,
                                "Enable mods when launching the selected version",
                            );
                            ui.label(muted(
                                "Mods are opt-in. When disabled, the launcher tells LARP not to load user plugins.",
                            ));
                        });

                        ui.add_space(10.0);
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.label(RichText::new("Mod target").size(17.0).strong());
                            ui.label(muted(
                                "Choose which installed version receives the mod files and loads them when enabled.",
                            ));
                            ui.add_space(5.0);
                            ui.horizontal(|ui| {
                                ui.label("Version");
                                egui::ComboBox::from_id_salt("mods_target_version")
                                    .width(420.0)
                                    .selected_text(if target_tag.is_empty() {
                                        "No installed versions"
                                    } else {
                                        target_tag.as_str()
                                    })
                                    .show_ui(ui, |ui| {
                                        for installed in &installed {
                                            ui.selectable_value(
                                                &mut target_tag,
                                                installed.meta.tag.clone(),
                                                installed.meta.tag.clone(),
                                            );
                                        }
                                    });
                            });
                            if let Some(installed) = &target {
                                ui.label(muted(format!(
                                    "Mods folder: {}",
                                    mods_dir_for(&installed.root_dir).display()
                                )));
                            } else {
                                ui.label(
                                    RichText::new("Install a LARP version before adding mods.")
                                        .color(WARN),
                                );
                            }
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(idle && target.is_some(), egui::Button::new("Install mod DLL/ASI…"))
                                    .clicked()
                                {
                                    acts.push(Act::Browse(PickTarget::ModFile));
                                }
                                if ui
                                    .add_enabled(target.is_some(), egui::Button::new("Open mods folder"))
                                    .clicked()
                                {
                                    acts.push(Act::OpenMods);
                                }
                            });
                            if !idle {
                                ui.label(muted(
                                    "Stop the game and wait for installations to finish before changing mods.",
                                ));
                            }
                        });

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.heading("Installed mods");
                            if self.cfg.mods_enabled && target.is_some() {
                                badge(ui, "MODS ENABLED", OK);
                            } else {
                                badge(ui, "MODS DISABLED", MUTED);
                            }
                        });
                        ui.label(muted(
                            "Toggle each plugin independently. Disabled plugins remain in the mods folder with a .disabled suffix.",
                        ));
                        ui.add_space(6.0);
                        if mods.is_empty() {
                            card_frame(self.cfg.modern_ui).show(ui, |ui| {
                                ui.label(muted(
                                    "No direct .dll or .asi mods are installed for this version.",
                                ));
                            });
                        } else {
                            for mod_file in &mods {
                                egui::Frame::NONE
                                    .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                                    ))
                                    .inner_margin(if self.cfg.modern_ui {
                                        Margin::symmetric(14, 12)
                                    } else {
                                        Margin::symmetric(12, 10)
                                    })
                                    .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let mut enabled = mod_file.enabled;
                                            if ui
                                                .add_enabled(
                                                    idle,
                                                    egui::Checkbox::without_text(&mut enabled),
                                                )
                                                .changed()
                                            {
                                                acts.push(Act::ToggleMod(mod_file.path.clone()));
                                            }
                                            ui.vertical(|ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new(&mod_file.name)
                                                            .size(16.0)
                                                            .strong(),
                                                    );
                                                    badge(
                                                        ui,
                                                        if mod_file.enabled {
                                                            "ENABLED"
                                                        } else {
                                                            "DISABLED"
                                                        },
                                                        if mod_file.enabled { OK } else { MUTED },
                                                    );
                                                });
                                                ui.label(muted(if mod_file.enabled {
                                                    "This plugin will be loaded for the selected LARP version."
                                                } else {
                                                    "This plugin is kept on disk but will not be loaded."
                                                }));
                                                ui.label(muted(format!(
                                                    "{}",
                                                    mod_file.path.display()
                                                )));
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add_enabled(
                                                            idle,
                                                            egui::Button::new("Remove"),
                                                        )
                                                        .clicked()
                                                    {
                                                        acts.push(Act::RemoveMod(
                                                            mod_file.path.clone(),
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(8.0);
                            }
                        }
                    });
            });

        if self.cfg.mods_version != target_tag {
            self.cfg.mods_version = target_tag;
        }
    }

    fn achievement_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        definition: &'static achievements::Definition,
        icon_size: f32,
    ) {
        let progress = self
            .achievement_progress
            .get(&definition.id)
            .copied()
            .unwrap_or_default();
        let unlocked = progress.percent >= 100;
        let hidden_locked = definition.hidden && !unlocked;
        let icon = if hidden_locked {
            None
        } else {
            self.achievement_texture(ctx, definition.id, unlocked)
        };

        egui::Frame::NONE
            .fill(if unlocked {
                if self.cfg.modern_ui {
                    MODERN_PANEL
                } else {
                    PANEL
                }
            } else if self.cfg.modern_ui {
                MODERN_SIDE
            } else {
                SIDE
            })
            .stroke(Stroke::new(
                1.0_f32,
                if self.cfg.modern_ui {
                    MODERN_BORDER
                } else {
                    BORDER
                },
            ))
            .inner_margin(if self.cfg.modern_ui {
                Margin::symmetric(14, 11)
            } else {
                Margin::symmetric(12, 9)
            })
            .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if hidden_locked {
                        achievement_lock(ui, icon_size);
                    } else {
                        show_achievement_icon(ui, icon, icon_size, unlocked);
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(if hidden_locked {
                                    "Hidden achievement"
                                } else {
                                    definition.name
                                })
                                .strong(),
                            );
                            badge(
                                ui,
                                if unlocked { "UNLOCKED" } else { "LOCKED" },
                                if unlocked { OK } else { MUTED },
                            );
                            ui.label(muted(format!("{}G", definition.gamerscore)));
                        });
                        ui.label(muted(if hidden_locked {
                            "Unlock this achievement to reveal its details."
                        } else {
                            definition.description
                        }));
                        ui.add(
                            egui::ProgressBar::new(f32::from(progress.percent) / 100.0)
                                .desired_width(ui.available_width())
                                .desired_height(if self.cfg.modern_ui { 16.0 } else { 14.0 })
                                .text(format!("{}%", progress.percent))
                                .fill(if unlocked { self.accent() } else { BORDER }),
                        );
                        if unlocked && progress.unlocked_at > 0 {
                            ui.label(muted(format!(
                                "Detected {}",
                                fmt_timestamp(progress.unlocked_at)
                            )));
                        }
                    });
                });
            });
        ui.add_space(7.0);
    }

    fn page_achievements(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let installed = self.installed.clone();
        let idle = self.running.is_none() && self.job.is_none();
        let installed_dlls = installed
            .iter()
            .filter(|version| self.achievements_installed_for(version))
            .count();
        let unlocked = achievements::DEFINITIONS
            .iter()
            .filter(|definition| {
                self.achievement_progress
                    .get(&definition.id)
                    .is_some_and(|entry| entry.percent >= 100)
            })
            .count();
        let gamerscore: u32 = achievements::DEFINITIONS
            .iter()
            .filter(|definition| {
                self.achievement_progress
                    .get(&definition.id)
                    .is_some_and(|entry| entry.percent >= 100)
            })
            .map(|definition| u32::from(definition.gamerscore))
            .sum();
        let aggregate_unlocked = achievements::DEFINITIONS.iter().all(|definition| {
            self.achievement_progress
                .get(&definition.id)
                .is_some_and(|entry| entry.percent >= 100)
        });
        let artwork_available = achievements::DEFINITIONS
            .iter()
            .any(|definition| self.achievement_icon_available(definition.id));

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Achievements",
                    "Track one shared achievement pool across every regular LARP version.",
                    self.accent(),
                    self.cfg.modern_ui,
                );
                if !self.achievements_supported() {
                    card_frame(self.cfg.modern_ui).show(ui, |ui| {
                        ui.label(
                            RichText::new("Achievements are unavailable for this build")
                                .size(18.0)
                                .strong()
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        ui.label(muted(
                            "Achievements are available for regular LARP Windows and Linux/Proton builds. LARP Neo is not supported.",
                        ));
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .id_salt("achievements_page_scroll")
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                achievement_medal(ui, 48.0, unlocked > 0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("LARP Achievements").size(18.0).strong());
                                    ui.label(muted(format!(
                                        "{unlocked}/{} unlocked • {gamerscore}G earned",
                                        achievements::DEFINITIONS.len()
                                    )));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        badge(
                                            ui,
                                            if self.cfg.achievements_enabled {
                                                "ENABLED"
                                            } else {
                                                "DISABLED"
                                            },
                                            if self.cfg.achievements_enabled { OK } else { MUTED },
                                        );
                                    },
                                );
                            });
                            ui.add_space(8.0);
                            ui.checkbox(
                                &mut self.cfg.achievements_enabled,
                                "Enable achievements when launching regular LARP",
                            );
                            ui.label(muted(
                                "The launcher sets ACH_DIR to the same folder for every version, so progress is never tied to a single build.",
                            ));
                            ui.label(muted(format!(
                                "Shared progress folder: {}",
                                achievements_dir().display()
                            )));
                            ui.label(muted(
                                "Bundled achievement artwork is included; a local achievements/icons/<id> pack can override it.",
                            ));
                            if artwork_available {
                                ui.label(muted(
                                    format!(
                                        "{} bundled matching achievement images are available, and local artwork packs take priority.",
                                        achievement_icons::BUNDLED_ICON_COUNT
                                    ),
                                ));
                            } else {
                                ui.label(
                                    RichText::new(
                                        "No achievement artwork pack was found. The DLL currently has no local icon files, so the launcher is using medal fallbacks.",
                                    )
                                    .color(WARN),
                                );
                            }
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        idle && !installed.is_empty(),
                                        egui::Button::new("Install/update achievements.dll"),
                                    )
                                    .clicked()
                                {
                                    acts.push(Act::InstallAchievements);
                                }
                                if button(ui, "Open achievement data").clicked() {
                                    acts.push(Act::OpenAchievementsDir);
                                }
                            });
                            ui.label(muted(
                                "The launcher includes and manages the regular-LARP achievements.dll.",
                            ));
                            if installed_dlls < installed.len() {
                                ui.label(
                                    RichText::new(format!(
                                        "Installed for {installed_dlls}/{} version(s). Install/update it after adding a new version.",
                                        installed.len()
                                    ))
                                    .color(WARN),
                                );
                            } else if !installed.is_empty() {
                                ui.label(muted(format!(
                                    "Installed for all {} regular LARP version(s).",
                                    installed.len()
                                )));
                            }
                            if !self.achievement_status.is_empty() {
                                ui.label(muted(self.achievement_status.clone()));
                            }
                        });

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.heading("Achievement list");
                            ui.label(muted("Progress is read from the shared DLL store."));
                        });
                        ui.add_space(5.0);
                        for definition in achievements::DEFINITIONS
                            .iter()
                            .filter(|definition| !definition.hidden)
                        {
                            self.achievement_card(ctx, ui, definition, 56.0);
                        }
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.heading("Hidden achievements");
                            ui.label(muted(
                                "Hidden achievements stay locked until they are unlocked.",
                            ));
                        });
                        ui.add_space(5.0);
                        for definition in achievements::DEFINITIONS
                            .iter()
                            .filter(|definition| definition.hidden)
                        {
                            self.achievement_card(ctx, ui, definition, 56.0);
                        }
                        let aggregate_icon =
                            self.achievement_texture(ctx, achievements::AGGREGATE_ID, aggregate_unlocked);
                        egui::Frame::NONE
                            .fill(if aggregate_unlocked {
                                if self.cfg.modern_ui { MODERN_PANEL } else { PANEL }
                            } else if self.cfg.modern_ui {
                                MODERN_SIDE
                            } else {
                                SIDE
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                            ))
                            .inner_margin(if self.cfg.modern_ui {
                                Margin::symmetric(14, 11)
                            } else {
                                Margin::symmetric(12, 9)
                            })
                            .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    show_achievement_icon(
                                        ui,
                                        aggregate_icon,
                                        56.0,
                                        aggregate_unlocked,
                                    );
                                    ui.vertical(|ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(achievements::AGGREGATE.name)
                                                    .strong(),
                                            );
                                            badge(
                                                ui,
                                                if aggregate_unlocked {
                                                    "UNLOCKED"
                                                } else {
                                                    "LOCKED"
                                                },
                                                if aggregate_unlocked { OK } else { MUTED },
                                            );
                                            ui.label(muted("0G"));
                                        });
                                        ui.label(muted(achievements::AGGREGATE.description));
                                        ui.label(muted(if aggregate_unlocked {
                                            "All 54 title achievements are complete."
                                        } else {
                                            "Unlock all 54 title achievements to complete this row."
                                        }));
                                    });
                                });
                            });
                        ui.add_space(7.0);
                        let unknown: Vec<(u32, AchievementProgress)> = self
                            .achievement_progress
                            .iter()
                            .filter(|(id, _)| achievements::definition(**id).is_none())
                            .map(|(id, progress)| (*id, *progress))
                            .collect();
                        for (id, progress) in unknown {
                            let icon = self.achievement_texture(ctx, id, progress.percent >= 100);
                            egui::Frame::NONE
                                .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                                ))
                                .inner_margin(if self.cfg.modern_ui {
                                    Margin::symmetric(14, 11)
                                } else {
                                    Margin::symmetric(12, 9)
                                })
                                .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        show_achievement_icon(
                                            ui,
                                            icon,
                                            56.0,
                                            progress.percent >= 100,
                                        );
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(format!("Achievement {id}")).strong());
                                            ui.label(muted("Reported by the game; launcher metadata is not available yet."));
                                            ui.label(muted(format!("{}%", progress.percent)));
                                        });
                                    });
                                });
                            ui.add_space(7.0);
                        }
                        ui.label(muted(
                            "Achievement names and numeric mappings are community metadata. The launcher preserves unknown reports instead of discarding them.",
                        ));
                    });
            });
    }

    fn settings_tabs(ui: &mut egui::Ui, acts: &mut Vec<Act>, game_selected: bool) {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!game_selected, RichText::new("Launcher").strong())
                .clicked()
                && game_selected
            {
                acts.push(Act::Goto(Page::Settings));
            }
            if ui
                .selectable_label(game_selected, RichText::new("Game").strong())
                .clicked()
                && !game_selected
            {
                acts.push(Act::Goto(Page::GameSettings));
            }
        });
    }

    fn settings_heading(
        ui: &mut egui::Ui,
        title: &str,
        subtitle: &str,
        accent: Color32,
        modern: bool,
        acts: &mut Vec<Act>,
        game_selected: bool,
    ) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                if modern {
                    ui.horizontal(|ui| {
                        let (bar, _) = ui.allocate_exact_size(Vec2::new(4.0, 40.0), Sense::hover());
                        ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
                        ui.add_space(8.0);
                        ui.label(RichText::new(title).size(27.0).strong());
                    });
                } else {
                    ui.label(RichText::new(title).size(26.0).strong());
                }
                ui.label(muted(subtitle));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                Self::settings_tabs(ui, acts, game_selected)
            });
        });
        ui.add_space(14.0);
    }

    fn page_settings(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let neo_before = self.cfg.neo_enabled;
        let style_before = self.cfg.modern_ui;
        let versions_path_before = self.cfg.versions_path.clone();
        let repo_before = self.active_repo();
        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
            Self::settings_heading(
                ui,
                "Settings",
                "Configure where builds live, how updates work, and how the launcher starts LARP.",
                self.accent(),
                self.cfg.modern_ui,
                acts,
                false,
            );
            card_frame(self.cfg.modern_ui).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("settings_grid").num_columns(2).spacing([20.0, 14.0]).show(ui, |ui| {
                    ui.label("Platform");
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("{} build", platform_label())).color(OK));
                        ui.label(muted(format!("GPU: {}", self.gpu.name)));
                        ui.label(muted("Only releases matching this platform and GPU are shown."));
                    });
                    ui.end_row();

                    ui.label("Interface style");
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.cfg.modern_ui, false, "Classic");
                            ui.selectable_value(&mut self.cfg.modern_ui, true, "Modern");
                        });
                        ui.label(muted(if self.cfg.modern_ui {
                            "Modern uses a spacious dashboard layout with soft panels and an abstract LARP accent."
                        } else {
                            "Classic keeps the current compact launcher layout."
                        }));
                    });
                    ui.end_row();

                    ui.label("Launcher updates");
                    let update_version = self
                        .launcher_update
                        .as_ref()
                        .map(|update| update.version.clone());
                    let release_url = self
                        .launcher_update
                        .as_ref()
                        .map(|update| update.release_url.clone());
                    let can_update = update_version.is_some()
                        && !self.launcher_checking
                        && !self.launcher_updating
                        && self.running.is_none()
                        && self.job.is_none();
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !self.launcher_checking && !self.launcher_updating,
                                    egui::Button::new("Check for updates"),
                                )
                                .clicked()
                            {
                                acts.push(Act::CheckLauncherUpdate);
                            }
                            if let Some(version) = &update_version {
                                if ui
                                    .add_enabled(
                                        can_update,
                                        egui::Button::new(format!("Update to {version}")),
                                    )
                                    .clicked()
                                {
                                    acts.push(Act::ApplyLauncherUpdate);
                                }
                            }
                            if let Some(url) = &release_url {
                                if button(ui, "Release notes").clicked() {
                                    acts.push(Act::OpenUrl(url.clone()));
                                }
                            }
                        });
                        ui.label(muted(self.launcher_update_status.clone()));
                        if self.launcher_updating {
                            ui.label(muted("The launcher will restart automatically when the update is ready."));
                        }
                        if cfg!(not(windows)) {
                            if ui
                                .add_enabled(
                                    !self.launcher_updating,
                                    egui::Button::new("Install launcher to ~/.local/bin"),
                                )
                                .clicked()
                            {
                                acts.push(Act::InstallLauncherToLocalBin);
                            }
                            if !self.launcher_install_status.is_empty() {
                                ui.label(muted(self.launcher_install_status.clone()));
                            }
                            ui.label(muted("Copies the current Linux launcher to ~/.local/bin/larp-launcher."));
                        } else {
                            ui.label(muted("Installing to ~/.local/bin is available on Linux only."));
                        }
                    });
                    ui.end_row();

                    ui.label("Build channel");
                    ui.vertical(|ui| {
                        let mut neo = self.cfg.neo_enabled;
                        let response = ui.add_enabled(
                            cfg!(windows),
                            egui::Checkbox::new(&mut neo, "Use LarpCity Neo (experimental C++ build)"),
                        );
                        if response.changed() {
                            self.cfg.neo_enabled = neo;
                        }
                        if self.cfg.neo_enabled {
                            ui.label(RichText::new("Neo versions are Windows-only and install into a separate LarpNeo store.").color(WARN).size(12.5));
                            ui.label(muted(format!("Repository: {}", self.cfg.neo_repo)));
                        } else {
                            ui.label(muted("Regular LarpCity builds use the Rust launcher and the regular Larp folder."));
                        }
                    });
                    ui.end_row();

                    ui.label("Version storage");
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.cfg.versions_path)
                                    .desired_width(420.0)
                                    .hint_text("Default launcher data folder"),
                            );
                            if button(ui, "Folder…").clicked() {
                                acts.push(Act::Browse(PickTarget::VersionsPath));
                            }
                            if button(ui, "Reset").clicked() {
                                self.cfg.versions_path.clear();
                            }
                        });
                        let raw = self.cfg.versions_path.trim();
                        if raw.is_empty() {
                            ui.label(muted(format!(
                                "Default: {} (regular/ and neo/ are added automatically).",
                                versions_dir().display()
                            )));
                        } else if !PathBuf::from(raw).is_absolute() {
                            ui.label(RichText::new("Choose an absolute folder path, such as D:\\LARP or /mnt/games/LARP.").color(WARN).size(12.5));
                        } else {
                            ui.label(muted(format!(
                                "New installs use {} (regular/ and neo/ are added automatically).",
                                versions_storage_root(raw).display()
                            )));
                            ui.label(muted("Existing versions in the previous/default folder remain discoverable; new installs use this folder."));
                        }
                    });
                    ui.end_row();

                    ui.label("Game");
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.cfg.game_path).desired_width(480.0));
                            if button(ui, "Folder…").clicked() {
                                acts.push(Act::Browse(PickTarget::GameDir));
                            }
                            if button(ui, "File…").clicked() {
                                acts.push(Act::Browse(PickTarget::GameFile));
                            }
                        });
                        let path = self.cfg.game_path.trim();
                        if path.is_empty() && self.extra_env_value("LARP_GAME_EXE").is_some() {
                            ui.label(muted(format!(
                                "Using LARP_GAME_EXE from Environment: {}",
                                self.extra_env_value("LARP_GAME_EXE").unwrap_or_default()
                            )));
                        } else if path.is_empty() {
                            ui.label(muted(format!("Choose the folder that contains {GAME_EXE_NAME}.")));
                        } else if let Some(exe) = resolve_game(path) {
                            ui.label(RichText::new(format!("Found {}", exe.display())).color(OK).size(12.5));
                        } else {
                            ui.label(RichText::new(format!("{GAME_EXE_NAME} is not in this folder.")).color(WARN).size(12.5));
                        }
                    });
                    ui.end_row();

                    ui.label(if cfg!(windows) { "Compatibility" } else { "Proton version" });
                    ui.vertical(|ui| {
                        if cfg!(windows) {
                            ui.label(RichText::new("Not used on Windows").color(MUTED));
                            ui.label(muted("Windows builds use the native launcher and GPU-specific package."));
                        } else {
                        let current = self.cfg.proton_path.trim().to_string();
                        let detected = self.protons.iter().find(|p| p.path.to_string_lossy() == current).cloned();
                        let shown = if self.proton_custom {
                            "Custom folder…".to_string()
                        } else if let Some(d) = &detected {
                            d.name.clone()
                        } else {
                            "Automatic (recommended)".to_string()
                        };
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("proton_pick").width(360.0).height(320.0).selected_text(shown).show_ui(ui, |ui| {
                                if ui.selectable_label(!self.proton_custom && current.is_empty(), "Automatic (recommended)").clicked() {
                                    self.cfg.proton_path.clear();
                                    self.proton_custom = false;
                                }
                                for p in &self.protons {
                                    let label = if p.recommended { format!("{}  (recommended)", p.name) } else { p.name.clone() };
                                    let sel = !self.proton_custom && current == p.path.to_string_lossy();
                                    if ui.selectable_label(sel, label).clicked() {
                                        self.cfg.proton_path = p.path.to_string_lossy().into_owned();
                                        self.proton_custom = false;
                                    }
                                }
                                if ui.selectable_label(self.proton_custom, "Custom folder…").clicked() {
                                    self.proton_custom = true;
                                }
                            });
                            if button(ui, "Rescan").clicked() {
                                acts.push(Act::Rescan);
                            }
                        });
                        if self.proton_custom {
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.cfg.proton_path).hint_text("Folder that contains the “proton” file").desired_width(360.0));
                                if button(ui, "Folder…").clicked() {
                                    acts.push(Act::Browse(PickTarget::Proton));
                                }
                            });
                            let p = self.cfg.proton_path.trim();
                            if p.is_empty() {
                                ui.label(muted("Empty means Automatic."));
                            } else if PathBuf::from(p).join("proton").is_file() {
                                ui.label(RichText::new("Found a proton file in this folder.").color(OK).size(12.5));
                            } else {
                                ui.label(RichText::new("There is no “proton” file in this folder.").color(WARN).size(12.5));
                            }
                        } else if let Some(d) = &detected {
                            if d.recommended {
                                ui.label(muted(d.path.display().to_string()));
                            } else {
                                ui.label(RichText::new("larp recommends Proton Experimental or GE-Proton 11-16 and later. Other versions can crash on some shaders.").color(WARN).size(12.5));
                            }
                        } else if self.protons.is_empty() {
                            ui.label(muted("No Proton found in your Steam folders. Install Proton Experimental in Steam or a GE-Proton build, then press Rescan."));
                        } else {
                            ui.label(muted("larp picks Proton Experimental or GE-Proton 11-16 and later on its own."));
                        }
                        }
                    });
                    ui.end_row();

                    ui.label("Environment");
                    let has_saved_proton = !self.cfg.proton_path.trim().is_empty()
                        || self.extra_env_value("PROTONPATH").is_some();
                    let has_saved_game_exe = !self.cfg.game_path.trim().is_empty()
                        || self.extra_env_value("LARP_GAME_EXE").is_some();
                    ui.vertical(|ui| {
                        ui.add(egui::TextEdit::multiline(&mut self.cfg.extra_env).font(TextStyle::Monospace).desired_rows(4).desired_width(560.0));
                        ui.label(muted("One KEY=value per line, passed to larp. Example: LARP_SKIP_INTRO=1"));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(has_saved_proton, egui::Button::new("Delete PROTONPATH"))
                                .clicked()
                            {
                                self.cfg.proton_path.clear();
                                self.remove_extra_env_key("PROTONPATH");
                            }
                            if ui
                                .add_enabled(has_saved_game_exe, egui::Button::new("Delete LARP_GAME_EXE"))
                                .clicked()
                            {
                                self.cfg.game_path.clear();
                                self.remove_extra_env_key("LARP_GAME_EXE");
                            }
                        });
                        ui.label(muted("These buttons remove the saved Proton path and game executable from launcher settings and the environment list above."));
                    });
                    ui.end_row();

                    ui.label("Releases from");
                    ui.vertical(|ui| {
                        let default_primary = if self.cfg.neo_enabled {
                            DEFAULT_NEO_REPO
                        } else {
                            DEFAULT_REPO
                        };
                        let default_backup = if self.cfg.neo_enabled {
                            BACKUP_NEO_REPO
                        } else {
                            BACKUP_REPO
                        };
                        ui.horizontal(|ui| {
                            let repo = if self.cfg.neo_enabled { &mut self.cfg.neo_repo } else { &mut self.cfg.repo };
                            ui.add(egui::TextEdit::singleline(repo).desired_width(300.0));
                            if button(ui, "Reset").clicked() {
                                if self.cfg.neo_enabled {
                                    self.cfg.neo_repo = DEFAULT_NEO_REPO.to_string();
                                } else {
                                    self.cfg.repo = DEFAULT_REPO.to_string();
                                }
                            }
                        });
                        ui.label(muted(format!(
                            "Default primary: {default_primary}"
                        )));
                        ui.label(muted(format!(
                            "Default backup: {default_backup} (used automatically if primary is unavailable)."
                        )));
                        ui.label(muted("Release repository URL for the active build channel. Press Refresh on Versions after changing it."));
                    });
                    ui.end_row();

                    ui.label("");
                    ui.checkbox(&mut self.cfg.minimize_on_play, "Minimize the launcher while the game runs");
                    ui.end_row();

                    ui.label("Settings files");
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, "Export settings").clicked() {
                            acts.push(Act::ExportConfig);
                        }
                        if button(ui, "Import settings…").clicked() {
                            acts.push(Act::Browse(PickTarget::ConfigImport));
                        }
                        ui.label(muted("JSON format; includes the active channel, paths, and log preferences."));
                    });
                    ui.end_row();

                    ui.label("Logs");
                    ui.vertical(|ui| {
                        egui::ComboBox::from_id_salt("log_level").selected_text(format!("Log level: {}", self.cfg.log_level)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.log_level, "quiet".into(), "Quiet");
                            ui.selectable_value(&mut self.cfg.log_level, "info".into(), "Info");
                            ui.selectable_value(&mut self.cfg.log_level, "debug".into(), "Debug");
                        });
                        ui.checkbox(&mut self.cfg.log_to_file, "Keep game output in last-run.log");
                    });
                    ui.end_row();

                    if !cfg!(windows) {
                        ui.label("Proton setup");
                        ui.vertical(|ui| {
                            let idle = self.running.is_none();
                            ui.horizontal_wrapped(|ui| {
                                if ui.add_enabled(idle, egui::Button::new("Run setup")).clicked() {
                                    acts.push(Act::RunSetup(false));
                                }
                                if ui.add_enabled(idle, egui::Button::new("Check setup")).clicked() {
                                    acts.push(Act::RunSetup(true));
                                }
                                if button(ui, "Saves and prefix folder").clicked() {
                                    acts.push(Act::OpenDataDir);
                                }
                                if button(ui, "Versions folder").clicked() {
                                    acts.push(Act::OpenVersionsDir);
                                }
                            });
                            ui.label(muted("Run setup once before the first launch. It creates the Proton prefix and installs d3dcompiler_47 (needs winetricks)."));
                        });
                        ui.end_row();
                    }
                });
                });
            });
        });
        if neo_before != self.cfg.neo_enabled {
            setup_style(&self.ctx, self.cfg.neo_enabled, self.cfg.modern_ui);
        }
        if style_before != self.cfg.modern_ui {
            setup_style(&self.ctx, self.cfg.neo_enabled, self.cfg.modern_ui);
        }
        if neo_before != self.cfg.neo_enabled {
            self.releases.clear();
            self.install_pick.clear();
            self.base_pick = None;
            self.refresh_installed();
            self.rescan_protons();
            self.refresh_releases();
        }
        if versions_path_before != self.cfg.versions_path {
            self.refresh_installed();
        }
        if repo_before != self.active_repo() {
            self.repository_warning = "The release repository changed. Refresh the Versions page and verify the new source before installing.".into();
        }
    }

    fn modern_play_banner(&self, ui: &mut egui::Ui, ready: bool) {
        let height = 214.0;
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(18), MODERN_PANEL);
        painter.rect_stroke(
            rect,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, MODERN_BORDER),
            egui::StrokeKind::Inside,
        );

        // Abstract geometry keeps the modern layout expressive without using
        // game artwork, character art, or third-party/corporate branding.
        painter.circle_filled(
            egui::pos2(rect.right() - 92.0, rect.top() + 40.0),
            118.0,
            MINT.gamma_multiply(0.13),
        );
        painter.circle_stroke(
            egui::pos2(rect.right() - 92.0, rect.top() + 40.0),
            82.0,
            Stroke::new(2.0_f32, MINT.gamma_multiply(0.45)),
        );
        painter.line_segment(
            [
                egui::pos2(rect.right() - 250.0, rect.bottom() - 20.0),
                egui::pos2(rect.right() - 26.0, rect.top() + 28.0),
            ],
            Stroke::new(1.0_f32, BLUE.gamma_multiply(0.55)),
        );
        painter.text(
            rect.min + Vec2::new(26.0, 27.0),
            Align2::LEFT_TOP,
            "LARP LAUNCHER",
            FontId::proportional(14.0),
            MINT,
        );
        painter.text(
            rect.min + Vec2::new(26.0, 62.0),
            Align2::LEFT_TOP,
            if ready {
                "READY TO PLAY"
            } else {
                "BUILD YOUR LIBRARY"
            },
            FontId::proportional(30.0),
            TEXT,
        );
        painter.text(
            rect.min + Vec2::new(28.0, 112.0),
            Align2::LEFT_TOP,
            if ready {
                "Your selected LARP build is ready for launch."
            } else {
                "Install a build from Versions to get started."
            },
            FontId::proportional(14.0),
            MUTED,
        );
        painter.text(
            rect.min + Vec2::new(28.0, 171.0),
            Align2::LEFT_TOP,
            "Private library  ·  Verified releases  ·  One-click launch",
            FontId::proportional(12.5),
            MUTED,
        );
    }

    fn page_runtimes_v2(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let is_windows = cfg!(windows);
        let optiscaler_supported = is_windows;
        if !optiscaler_supported {
            // The Linux/Proton LARP build uses its native FSR/FSR4 and MVFG
            // paths. OptiScaler detection is intentionally inert there, so
            // do not leave an old Linux config looking enabled.
            self.cfg.optiscaler_enabled = false;
        }
        let native_dlss_available = self.gpu.vendor == "nvidia";
        if !native_dlss_available {
            self.cfg.dlss_enabled = false;
        }
        let neo = self.is_neo();
        let target_root = if is_windows {
            if neo {
                None
            } else {
                self.installed_by_tag(&self.cfg.selected_version)
                    .map(|installed| installed.root_dir.clone())
            }
        } else {
            self.installed_by_tag(&self.cfg.selected_version)
                .map(|installed| installed.root_dir.clone())
        };
        let target_text = target_root
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| {
                if is_windows {
                    "Install and select a regular Windows LARP version".into()
                } else {
                    "Install and select a Linux LARP version".into()
                }
            });
        let optiscaler_ready = optiscaler_supported
            && target_root.as_ref().is_some_and(|root| {
                if is_windows {
                    root.join("bin").join("dxgi.dll").is_file()
                } else {
                    root.join("dxgi.dll").is_file()
                }
            });
        let streamline_ready = is_windows
            && target_root.as_ref().is_some_and(|root| {
                [
                    "sl.interposer.dll",
                    "sl.common.dll",
                    "sl.dlss_g.dll",
                    "sl.reflex.dll",
                    "sl.pcl.dll",
                ]
                .iter()
                .all(|name| root.join("bin").join("streamline").join(name).is_file())
            });
        let mfg_ready = is_windows
            && target_root.as_ref().is_some_and(|root| {
                root.join("bin").join("winmm.dll").is_file()
                    || root.join("mfg").join("MFGUnlocker.dll").is_file()
                    || root.join("mfg").join("winmm.dll").is_file()
            });
        let dittosr_ready = target_root.as_ref().is_some_and(|root| {
            root.join("bin")
                .join("dittosr")
                .join("amd_fidelityfx_dx12.dll")
                .is_file()
        });
        let integrations_allowed = self.cfg.third_party_integrations;
        let idle = self.running.is_none() && self.job.is_none();
        let can_install_runtime =
            is_windows && idle && target_root.is_some() && integrations_allowed && !neo;
        let can_install_dittosr = idle && target_root.is_some() && integrations_allowed && !neo;
        let can_install_system_runtime = idle && !neo;
        let dlss_enabled = self.cfg.dlss_enabled;
        let xess_enabled = self.cfg.xess_enabled;
        let fidelityfx_enabled = self.cfg.fidelityfx_enabled;
        let dxvk_enabled = self.cfg.dxvk_enabled;
        let vkd3d_enabled = self.cfg.vkd3d_enabled;
        let mangohud_enabled = self.cfg.mangohud_enabled;
        let vkbasalt_enabled = self.cfg.vkbasalt_enabled;

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Runtimes",
                    "Install and enable verified upscaling, frame-generation, and compatibility runtimes.",
                    self.accent(),
                    self.cfg.modern_ui,
                );
                egui::ScrollArea::vertical()
                    .id_salt("runtimes_page_scroll_v2")
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                badge(ui, platform_label(), self.accent());
                                badge(ui, format!("GPU: {}", self.gpu.vendor), MUTED);
                                if !self.cfg.selected_version.is_empty() {
                                    ui.label(muted(format!("Selected LARP: {}", self.cfg.selected_version)));
                                }
                            });
                            ui.label(muted(format!("Runtime target: {target_text}")));
                            ui.label(muted("Verified downloads require a SHA-256 checksum before extraction."));
                            if !native_dlss_available {
                                ui.label(RichText::new("Native DLSS is unavailable because no NVIDIA GPU was detected. The DLSS row is disabled; use FSR, XeSS, or DittoSR instead.").color(WARN));
                            }
                            if is_windows && neo {
                                ui.label(RichText::new("Neo uses its own native layout; regular DLL integrations are disabled for this build.").color(WARN));
                            }
                        });
                        ui.add_space(10.0);
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.label(RichText::new("Runtime safety").size(17.0).strong());
                            ui.label(muted("Third-party integrations are disabled by default. Enable this switch before using Install or enabling an optional DLL runtime."));
                            ui.checkbox(&mut self.cfg.third_party_integrations, "Allow third-party runtime integrations");
                            ui.horizontal_wrapped(|ui| {
                                if ui.add_enabled(
                                    idle && target_root.is_some() && integrations_allowed && !neo,
                                    egui::Button::new("Install / update selected"),
                                ).clicked() {
                                    acts.push(Act::InstallIntegrations);
                                }
                                if self.job.as_ref().is_some_and(|job| job.tag == "optional integrations") {
                                    ui.label(muted("Installing…"));
                                    if button(ui, "Cancel").clicked() {
                                        acts.push(Act::CancelInstall);
                                    }
                                }
                                if button(ui, "Game settings").clicked() {
                                    acts.push(Act::Goto(Page::GameSettings));
                                }
                            });
                            if target_root.is_none() {
                                ui.label(RichText::new(target_text.clone()).color(WARN));
                            }
                            if !integrations_allowed {
                                ui.label(RichText::new("Enable the safety switch before installing or activating third-party runtimes.").color(WARN));
                            }
                        });
                        ui.add_space(10.0);

                        if native_dlss_available {
                            runtime_row(
                                ui,
                                "NVIDIA DLSS / DLSS-G",
                                if dlss_enabled { "ENABLED" } else { "AVAILABLE" },
                                if dlss_enabled { OK } else { self.accent() },
                                "NVIDIA DLSS, Ray Reconstruction, and Frame Generation runtime integration.",
                                "NVIDIA GPU required. DLLs are not redistributed by the launcher.",
                                "https://github.com/NVIDIA/DLSS",
                                Some(&mut self.cfg.dlss_enabled),
                                integrations_allowed,
                                Some(Act::InstallRuntime(RuntimeKind::Dlss)),
                                can_install_system_runtime,
                                acts,
                            );
                        }
                        runtime_row(
                            ui,
                            "OptiScaler",
                            if !optiscaler_supported {
                                "LINUX UNSUPPORTED"
                            } else if optiscaler_ready {
                                "INSTALLED"
                            } else {
                                "INSTALLABLE"
                            },
                            if !optiscaler_supported {
                                MUTED
                            } else if optiscaler_ready {
                                OK
                            } else {
                                self.accent()
                            },
                            if optiscaler_supported {
                                "Middleware for compatible DLSS, FSR, and XeSS inputs, including frame-generation translation."
                            } else {
                                "OptiScaler is not supported by the current Linux/Proton LARP build."
                            },
                            if optiscaler_supported {
                                "Installs into the selected regular Windows LARP build."
                            } else {
                                "Use LARP's built-in FSR/FSR4 or MVFG runtimes on Linux."
                            },
                            "https://github.com/OptiScaler/OptiScaler",
                            if optiscaler_supported {
                                Some(&mut self.cfg.optiscaler_enabled)
                            } else {
                                None
                            },
                            integrations_allowed && !neo && optiscaler_supported,
                            optiscaler_supported.then_some(Act::InstallRuntime(RuntimeKind::OptiScaler)),
                            can_install_runtime && optiscaler_supported,
                            acts,
                        );
                        runtime_row(
                            ui,
                            "DittoSR",
                            if dittosr_ready { "INSTALLED" } else { "INSTALLABLE" },
                            if dittosr_ready { OK } else { self.accent() },
                            "DittoSR upscaling and frame-generation runtime for Windows and Proton.",
                            "Downloads the verified upstream package into the selected LARP build's bin/dittosr folder. Choose DittoSR in Game settings afterward.",
                            "https://github.com/Vancete/DittoSR",
                            Some(&mut self.cfg.dittosr_enabled),
                            integrations_allowed && !neo,
                            Some(Act::InstallRuntime(RuntimeKind::DittoSr)),
                            can_install_dittosr,
                            acts,
                        );
                        if is_windows {
                            runtime_row(
                                ui,
                                "NVIDIA Streamline",
                                if streamline_ready { "INSTALLED" } else { "WINDOWS" },
                                if streamline_ready { OK } else { self.accent() },
                                "NVIDIA middleware for DLSS, Reflex, and frame-generation integrations.",
                                "Windows regular builds only.",
                                "https://github.com/NVIDIA-RTX/Streamline",
                                Some(&mut self.cfg.streamline_enabled),
                                integrations_allowed && !neo,
                                Some(Act::InstallRuntime(RuntimeKind::Streamline)),
                                can_install_runtime,
                                acts,
                            );
                            runtime_row(
                                ui,
                                "MFG Unlocker",
                                if mfg_ready { "INSTALLED" } else { "WINDOWS" },
                                if mfg_ready { OK } else { self.accent() },
                                "Optional MFG Unlocker integration for supported offline Windows games.",
                                "Select a DLL below or use the verified automatic integration installer.",
                                "https://github.com/dashdogy/MFG-Unlocker",
                                Some(&mut self.cfg.mfg_enabled),
                                integrations_allowed && !neo,
                                Some(Act::InstallRuntime(RuntimeKind::MfgUnlocker)),
                                can_install_runtime,
                                acts,
                            );
                        }
                        runtime_row(
                            ui,
                            "Intel XeSS / XeFG",
                            if xess_enabled { "ENABLED" } else { "AVAILABLE" },
                            if xess_enabled { OK } else { MUTED },
                            "Intel XeSS upscaling, XeFG frame generation, and XeLL runtime integration.",
                            "XeFG is limited to 2× frame generation in the game settings.",
                            "https://github.com/intel/xess",
                            Some(&mut self.cfg.xess_enabled),
                            integrations_allowed,
                            Some(Act::InstallRuntime(RuntimeKind::XeSs)),
                            can_install_runtime,
                            acts,
                        );
                        runtime_row(
                            ui,
                            "AMD FSR 4 / FidelityFX",
                            if self.cfg.fsr4_enabled || fidelityfx_enabled { "ENABLED" } else { "AVAILABLE" },
                            if self.cfg.fsr4_enabled || fidelityfx_enabled { OK } else { MUTED },
                            if is_windows {
                                "AMD FSR and FidelityFX runtime family, including FSR4 upscaling and frame-generation components for supported games."
                            } else {
                                "AMD FSR and FidelityFX runtime family, including the FSR4 Proton upgrade path."
                            },
                            if is_windows {
                                "FSR frame generation is limited to 2×. FSR4 requires a supported AMD GPU, driver, and game integration."
                            } else {
                                "FSR frame generation is limited to 2×. Linux FSR4 needs a current Proton/VKD3D and compatible Mesa/GPU support."
                            },
                            "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
                            Some(&mut self.cfg.fsr4_enabled),
                            integrations_allowed,
                            Some(Act::InstallRuntime(RuntimeKind::Fsr4)),
                            can_install_system_runtime,
                            acts,
                        );
                        if !is_windows {
                            runtime_row(
                                ui,
                                "DXVK",
                                if dxvk_enabled { "ENABLED" } else { "DISABLED" },
                                if dxvk_enabled { OK } else { WARN },
                                "Direct3D 8/9/10/11 to Vulkan translation used by Proton and Wine.",
                                "Linux uses Proton's bundled DXVK; the launcher does not replace system files.",
                                "https://github.com/doitsujin/dxvk",
                                Some(&mut self.cfg.dxvk_enabled),
                                integrations_allowed,
                                None,
                                false,
                                acts,
                            );
                            runtime_row(
                                ui,
                                "VKD3D-Proton",
                                if vkd3d_enabled { "ENABLED" } else { "DISABLED" },
                                if vkd3d_enabled { OK } else { WARN },
                                "Direct3D 12 to Vulkan translation used by Proton.",
                                "Linux uses the selected Proton build, especially for FSR4 compatibility.",
                                "https://github.com/HansKristian-Work/vkd3d-proton",
                                Some(&mut self.cfg.vkd3d_enabled),
                                integrations_allowed,
                                None,
                                false,
                                acts,
                            );
                        }
                        if !is_windows {
                            runtime_row(ui, "MangoHud", if mangohud_enabled { "ENABLED" } else { "SYSTEM" }, if mangohud_enabled { OK } else { MUTED }, "Linux performance overlay for FPS, frametime, CPU, and GPU metrics.", "Install it from your distribution, then enable it here.", "https://github.com/flightlessmango/MangoHud", Some(&mut self.cfg.mangohud_enabled), integrations_allowed, None, false, acts);
                            runtime_row(ui, "vkBasalt", if vkbasalt_enabled { "ENABLED" } else { "SYSTEM" }, if vkbasalt_enabled { OK } else { MUTED }, "Linux Vulkan post-processing layer for sharpening and effects.", "Install it from your distribution, then enable it here.", "https://github.com/DadSchoorse/vkBasalt", Some(&mut self.cfg.vkbasalt_enabled), integrations_allowed, None, false, acts);
                        }
                        runtime_row(
                            ui,
                            "AMD FSR 3 / FidelityFX",
                            if fidelityfx_enabled { "ENABLED" } else { "GAME INTEGRATED" },
                            if fidelityfx_enabled { OK } else { MUTED },
                            "Open FidelityFX SDK integration for game-provided DirectX 12 and Vulkan effects.",
                            "The launcher links the original source and does not redistribute game-owned effect DLLs.",
                            "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
                            Some(&mut self.cfg.fidelityfx_enabled),
                            integrations_allowed,
                            None,
                            false,
                            acts,
                        );
                        if !native_dlss_available {
                            runtime_row(
                                ui,
                                "NVIDIA DLSS / DLSS-G",
                                "UNAVAILABLE",
                                MUTED,
                                "NVIDIA DLSS, Ray Reconstruction, and Frame Generation runtime integration.",
                                "Unavailable without an NVIDIA GPU. Use FSR, XeSS, or DittoSR instead.",
                                "https://github.com/NVIDIA/DLSS",
                                None,
                                false,
                                None,
                                false,
                                acts,
                            );
                        }
                        if !is_windows {
                            runtime_row(
                                ui,
                                "Proton / VKD3D",
                                "SYSTEM",
                                MUTED,
                                "Windows compatibility runtime used to run LARP on Linux.",
                                "Select the Proton build in Settings; the launcher does not overwrite Proton files.",
                                "https://github.com/ValveSoftware/Proton",
                                None,
                                false,
                                None,
                                false,
                                acts,
                            );
                        }
                        if is_windows {
                            runtime_row(
                                ui,
                                "DXVK",
                                "PROTON ONLY",
                                MUTED,
                                "Direct3D 8/9/10/11 to Vulkan translation used by Proton and Wine.",
                                "Not selectable in the Windows launcher; use the native Windows game runtime.",
                                "https://github.com/doitsujin/dxvk",
                                None,
                                false,
                                None,
                                false,
                                acts,
                            );
                            runtime_row(
                                ui,
                                "VKD3D-Proton",
                                "PROTON ONLY",
                                MUTED,
                                "Direct3D 12 to Vulkan translation used by Proton.",
                                "Not selectable in the Windows launcher; use the native Windows game runtime.",
                                "https://github.com/HansKristian-Work/vkd3d-proton",
                                None,
                                false,
                                None,
                                false,
                                acts,
                            );
                        }
                    });
            });
    }

    fn page_runtimes(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let is_windows = cfg!(windows);
        let native_dlss_available = !matches!(self.gpu.vendor.as_str(), "amd" | "intel");
        if !native_dlss_available {
            self.cfg.dlss_enabled = false;
        }
        let target_root = if is_windows {
            if self.is_neo() {
                None
            } else {
                self.installed_by_tag(&self.cfg.selected_version)
                    .map(|installed| installed.root_dir.clone())
            }
        } else {
            resolve_game(&self.configured_game_path())
                .and_then(|game| game.parent().map(PathBuf::from))
        };
        let target_text = target_root
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| {
                if is_windows {
                    "Install and select a regular Windows LARP version".into()
                } else {
                    "Choose the Windows game executable in Settings".into()
                }
            });
        let optiscaler_path = target_root.as_ref().map(|root| {
            if is_windows {
                root.join("bin").join("dxgi.dll")
            } else {
                root.join("dxgi.dll")
            }
        });
        let optiscaler_ready = optiscaler_path.as_ref().is_some_and(|path| path.is_file());
        let streamline_ready = is_windows
            && target_root.as_ref().is_some_and(|root| {
                [
                    "sl.interposer.dll",
                    "sl.common.dll",
                    "sl.dlss_g.dll",
                    "sl.reflex.dll",
                    "sl.pcl.dll",
                ]
                .iter()
                .all(|name| root.join("bin").join("streamline").join(name).is_file())
            });
        let mfg_ready = is_windows
            && target_root.as_ref().is_some_and(|root| {
                root.join("bin").join("winmm.dll").is_file()
                    || root.join("mfg").join("MFGUnlocker.dll").is_file()
                    || root.join("mfg").join("winmm.dll").is_file()
            });
        let integrations_allowed = self.cfg.third_party_integrations;
        let dlss_enabled = self.cfg.dlss_enabled;
        let xess_enabled = self.cfg.xess_enabled;
        let fidelityfx_enabled = self.cfg.fidelityfx_enabled;
        let dxvk_enabled = self.cfg.dxvk_enabled;
        let vkd3d_enabled = self.cfg.vkd3d_enabled;
        let mangohud_enabled = self.cfg.mangohud_enabled;
        let vkbasalt_enabled = self.cfg.vkbasalt_enabled;
        let selection = self.integration_selection();
        let can_install = target_root.is_some()
            && self.running.is_none()
            && self.job.is_none()
            && selection.any();

        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Runtimes",
                    if is_windows {
                        "Manage optional upscaling, frame-generation, and middleware runtimes for Windows."
                    } else {
                        "Manage Proton/Wine runtimes and upscaling middleware for Linux."
                    },
                    self.accent(),
                    self.cfg.modern_ui,
                );

                egui::ScrollArea::vertical()
                    .id_salt("runtimes_page_scroll")
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                badge(ui, platform_label(), self.accent());
                                badge(ui, format!("GPU: {}", self.gpu.vendor), MUTED);
                                if !self.cfg.selected_version.is_empty() {
                                    ui.label(muted(format!(
                                        "Selected LARP: {}",
                                        self.cfg.selected_version
                                    )));
                                }
                            });
                            ui.label(muted(format!("Runtime target: {target_text}")));
                            if is_windows && self.is_neo() {
                                ui.label(RichText::new("Neo does not use the regular DLL runtime layout.").color(WARN));
                            } else if !is_windows {
                                ui.label(muted("This Linux LARP build uses its native FSR/FSR4 and MVFG paths; OptiScaler is unavailable here."));
                            }
                        });
                        ui.add_space(10.0);

                        card_frame(self.cfg.modern_ui).show(ui, |ui| {
                            ui.label(RichText::new("Optional runtime controls").size(17.0).strong());
                            ui.label(muted("Third-party integrations are disabled by default. Enable this safety switch before installing or activating any optional runtime."));
                            ui.label(muted("Every downloadable GitHub package must provide a SHA-256 digest or sidecar checksum; the launcher verifies it before extraction and keeps the previous files backed up."));
                            ui.add_space(6.0);
                            ui.checkbox(
                                &mut self.cfg.third_party_integrations,
                                "Allow third-party runtime integrations",
                            );
                            let can_enable = integrations_allowed && !(is_windows && self.is_neo());
                            ui.add_enabled_ui(can_enable, |ui| {
                                if is_windows {
                                    ui.checkbox(&mut self.cfg.optiscaler_enabled, "Enable OptiScaler");
                                    ui.checkbox(&mut self.cfg.streamline_enabled, "Enable NVIDIA Streamline");
                                    ui.checkbox(&mut self.cfg.mfg_enabled, "Enable MFG Unlocker");
                                    ui.separator();
                                    ui.label(muted("Verified vendor runtime availability"));
                                    if native_dlss_available {
                                        ui.checkbox(&mut self.cfg.dlss_enabled, "Enable NVIDIA DLSS / DLSS-G");
                                    } else {
                                        ui.label(muted("Native NVIDIA DLSS is unavailable on this GPU."));
                                    }
                                    ui.checkbox(&mut self.cfg.xess_enabled, "Enable Intel XeSS / XeFG");
                                    ui.checkbox(&mut self.cfg.fidelityfx_enabled, "Enable AMD FidelityFX / FSR");
                                } else {
                                    ui.add_enabled(
                                        false,
                                        egui::Checkbox::new(
                                            &mut self.cfg.optiscaler_enabled,
                                            "Enable OptiScaler (Linux unsupported)",
                                        ),
                                    );
                                    ui.label(muted("Streamline, MFG Unlocker, and OptiScaler are unavailable in the Linux LARP build."));
                                    ui.checkbox(&mut self.cfg.fsr4_enabled, "Enable FSR4 Proton upgrade");
                                    if native_dlss_available {
                                        ui.checkbox(&mut self.cfg.dlss_enabled, "Enable NVIDIA DLSS runtime availability");
                                    } else {
                                        ui.label(muted("Native NVIDIA DLSS is unavailable on this GPU; use the built-in FSR/FSR4 or MVFG paths."));
                                    }
                                    ui.checkbox(&mut self.cfg.xess_enabled, "Enable Intel XeSS / XeFG runtime availability");
                                    ui.checkbox(&mut self.cfg.fidelityfx_enabled, "Enable AMD FidelityFX / FSR runtime availability");
                                    ui.separator();
                                    ui.label(muted("Proton and Linux Vulkan layers"));
                                    ui.checkbox(&mut self.cfg.dxvk_enabled, "Use Proton's DXVK runtime");
                                    ui.checkbox(&mut self.cfg.vkd3d_enabled, "Use Proton's VKD3D-Proton runtime");
                                    ui.checkbox(&mut self.cfg.mangohud_enabled, "Enable MangoHud overlay");
                                    ui.checkbox(&mut self.cfg.vkbasalt_enabled, "Enable vkBasalt layer");
                                }
                            });
                            if is_windows {
                                ui.label(muted("OptiScaler, Streamline, and MFG Unlocker can be installed into the selected regular Windows LARP build. Vendor SDK/runtime entries are enabled for game integrations and are never bundled by the launcher."));
                            } else {
                                ui.label(muted("OptiScaler is unavailable in the Linux LARP build. DXVK and VKD3D-Proton are supplied by Proton; MangoHud and vkBasalt must be installed by the Linux package manager or from their verified upstream release."));
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        can_install,
                                        egui::Button::new(if is_windows {
                                            "Install / update selected runtimes"
                                        } else {
                                            "Install / update OptiScaler"
                                        }),
                                    )
                                    .clicked()
                                {
                                    acts.push(Act::InstallIntegrations);
                                }
                                if self
                                    .job
                                    .as_ref()
                                    .is_some_and(|job| job.tag == "optional integrations")
                                {
                                    ui.label(muted("Installing…"));
                                    if button(ui, "Cancel").clicked() {
                                        acts.push(Act::CancelInstall);
                                    }
                                }
                                if button(ui, "Game settings").clicked() {
                                    acts.push(Act::Goto(Page::GameSettings));
                                }
                            });
                            if target_root.is_none() {
                                ui.label(RichText::new(target_text.clone()).color(WARN));
                            }
                            if !integrations_allowed {
                                ui.label(RichText::new("No runtime will be installed until you enable the safety switch.").color(WARN).size(12.5));
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label(if optiscaler_ready {
                                    RichText::new("OptiScaler ready").color(OK)
                                } else {
                                    RichText::new("OptiScaler not installed").color(MUTED)
                                });
                                if is_windows {
                                    ui.label("•");
                                    ui.label(if streamline_ready {
                                        RichText::new("Streamline ready").color(OK)
                                    } else {
                                        RichText::new("Streamline not installed").color(MUTED)
                                    });
                                    ui.label("•");
                                    ui.label(if mfg_ready {
                                        RichText::new("MFG Unlocker ready").color(OK)
                                    } else {
                                        RichText::new("MFG Unlocker not installed").color(MUTED)
                                    });
                                }
                            });
                            if is_windows {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.cfg.mfg_dll_path)
                                            .desired_width(390.0)
                                            .hint_text("Path to MFGUnlocker.dll or winmm.dll"),
                                    );
                                    if button(ui, "Choose DLL…").clicked() {
                                        acts.push(Act::Browse(PickTarget::MfgFile));
                                    }
                                    if button(ui, "Install").clicked() {
                                        acts.push(Act::InstallMfg);
                                    }
                                });
                                ui.label(muted("The manual MFG installer copies your DLL to the selected build's mfg folder and enables it for the next launch."));
                            }
                            ui.label(RichText::new("These modifications can break games or trigger anti-cheat systems. Use them only with offline or explicitly supported games.").color(WARN).size(12.5));
                        });
                        ui.add_space(10.0);

                        runtime_card(
                            ui,
                            "NVIDIA DLSS / DLSS-G",
                            if !native_dlss_available {
                                "NVIDIA ONLY"
                            } else if dlss_enabled {
                                "ENABLED"
                            } else {
                                "AVAILABLE"
                            },
                            if !native_dlss_available {
                                MUTED
                            } else if dlss_enabled {
                                OK
                            } else {
                                MUTED
                            },
                            "Official NVIDIA DLSS, Ray Reconstruction, and Frame Generation runtime files for games that already support the matching interfaces.",
                            if native_dlss_available {
                                "Windows or Proton game integration required. The launcher will only accept a GitHub release asset with a SHA-256 digest; it does not redistribute NVIDIA DLLs."
                            } else {
                                "Native DLSS requires an NVIDIA GPU. AMD/Intel users should use FSR/FSR4; OptiScaler can translate compatible game DLSS inputs when its output runtime is installed."
                            },
                            "https://github.com/NVIDIA/DLSS",
                            acts,
                        );
                        runtime_card(
                            ui,
                            "OptiScaler",
                            if optiscaler_ready { "INSTALLED" } else { "INSTALLABLE" },
                            if optiscaler_ready { OK } else { self.accent() },
                            if is_windows {
                                "Middleware that can replace DLSS, FSR, or XeSS inputs and expose FSR/XeSS frame-generation paths."
                            } else {
                                "Proton/Wine middleware for Windows LARP games; the launcher installs it next to the game executable and adds the Wine DLL override."
                            },
                            "FSR4 and XeSS still depend on the game input, Proton/Wine, GPU, and OptiScaler compatibility list.",
                            "https://github.com/OptiScaler/OptiScaler",
                            acts,
                        );
                        if is_windows {
                            runtime_card(
                                ui,
                                "NVIDIA Streamline",
                                if streamline_ready { "INSTALLED" } else { "WINDOWS" },
                                if streamline_ready { OK } else { self.accent() },
                                "NVIDIA's middleware for DLSS, Reflex, and frame-generation feature integrations.",
                                "Windows regular builds only; the upstream release archive contains the runtime DLLs.",
                                "https://github.com/NVIDIA-RTX/Streamline",
                                acts,
                            );
                            runtime_card(
                                ui,
                                "MFG Unlocker",
                                if mfg_ready { "INSTALLED" } else { "WINDOWS" },
                                if mfg_ready { OK } else { self.accent() },
                                "Optional MFG Unlocker DLL integration for supported offline Windows games.",
                                "Windows regular builds only. Select the DLL above or use the automatic MFG release installer.",
                                "https://github.com/dashdogy/MFG-Unlocker",
                                acts,
                            );
                        } else {
                            runtime_card(
                                ui,
                                "Proton / VKD3D",
                                "SYSTEM",
                                MUTED,
                                "The compatibility runtime that runs the Windows LARP executable on Linux.",
                                "Use a current Proton build for FSR4; the selected Proton path remains in Settings.",
                                "https://github.com/ValveSoftware/Proton",
                                acts,
                            );
                        }
                        runtime_card(
                            ui,
                            "Intel XeSS / XeFG",
                            if xess_enabled { "ENABLED" } else { "AVAILABLE" },
                            if xess_enabled { OK } else { MUTED },
                            "Official Intel XeSS Super Resolution, XeSS Frame Generation, and XeLL runtime files for supported game integrations.",
                            "Works only when the game exposes a compatible XeSS interface. The launcher will require a verified GitHub release asset before downloading.",
                            "https://github.com/intel/xess",
                            acts,
                        );
                        runtime_card(
                            ui,
                            "AMD FSR 4 / FidelityFX",
                            if self.cfg.fsr4_enabled || fidelityfx_enabled { "ENABLED" } else { "AVAILABLE" },
                            if self.cfg.fsr4_enabled || fidelityfx_enabled { OK } else { MUTED },
                            "AMD's official FSR and FidelityFX SDK runtime family, including FSR 4 and frame-generation components.",
                            if !is_windows {
                                "Linux Proton needs a current VKD3D/Proton build; FSR4-FG also needs Mesa 25.2+ and a Windows 11 prefix."
                            } else {
                                "FSR4 and FSR frame generation depend on the game's integration and AMD hardware/driver requirements."
                            },
                            "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
                            acts,
                        );
                        runtime_card(
                            ui,
                            "DXVK",
                            if is_windows { "PROTON ONLY" } else if dxvk_enabled { "ENABLED" } else { "DISABLED" },
                            if is_windows { MUTED } else if dxvk_enabled { OK } else { WARN },
                            "Open-source Direct3D 8/9/10/11-to-Vulkan runtime used by Proton and Wine.",
                            if is_windows {
                                "Windows builds should use the native game runtime. Linux uses Proton's bundled DXVK; the launcher does not overwrite system Proton files."
                            } else {
                                "Use the selected Proton build. The launcher does not replace Proton's DXVK DLLs inside the Steam tool folder."
                            },
                            "https://github.com/doitsujin/dxvk",
                            acts,
                        );
                        runtime_card(
                            ui,
                            "VKD3D-Proton",
                            if is_windows { "PROTON ONLY" } else if vkd3d_enabled { "ENABLED" } else { "DISABLED" },
                            if is_windows { MUTED } else if vkd3d_enabled { OK } else { WARN },
                            "Open-source Direct3D 12-to-Vulkan runtime used by Proton.",
                            if is_windows {
                                "Windows use is primarily for development. Linux should use the current Proton package, especially for FSR4 compatibility."
                            } else {
                                "The launcher keeps Proton selection in Settings and does not overwrite the Proton installation."
                            },
                            "https://github.com/HansKristian-Work/vkd3d-proton",
                            acts,
                        );
                        if !is_windows {
                            runtime_card(
                                ui,
                                "Proton",
                                if self.cfg.proton_path.trim().is_empty() { "AUTO" } else { "SELECTED" },
                                self.accent(),
                                "Valve's Windows compatibility runtime and the normal source of DXVK and VKD3D-Proton for this launcher.",
                                "Select a current Proton build in Settings. FSR4 requires a recent Proton/VKD3D version and compatible Mesa/GPU support.",
                                "https://github.com/ValveSoftware/Proton",
                                acts,
                            );
                            runtime_card(
                                ui,
                                "MangoHud",
                                if mangohud_enabled { "ENABLED" } else { "SYSTEM" },
                                if mangohud_enabled { OK } else { MUTED },
                                "Linux Vulkan/OpenGL performance overlay for FPS, frametime, CPU, and GPU metrics.",
                                "Install it from your distribution or the upstream signed release, then enable it above. The launcher sets MANGOHUD=1 only when explicitly enabled.",
                                "https://github.com/flightlessmango/MangoHud",
                                acts,
                            );
                            runtime_card(
                                ui,
                                "vkBasalt",
                                if vkbasalt_enabled { "ENABLED" } else { "SYSTEM" },
                                if vkbasalt_enabled { OK } else { MUTED },
                                "Linux Vulkan post-processing layer for sharpening and visual effects.",
                                "Install it from your distribution or the upstream release, then enable it above. The launcher sets ENABLE_VKBASALT=1 only when explicitly enabled.",
                                "https://github.com/DadSchoorse/vkBasalt",
                                acts,
                            );
                        }
                        runtime_card(
                            ui,
                            "AMD FSR 3 / FidelityFX",
                            if fidelityfx_enabled { "ENABLED" } else { "GAME INTEGRATED" },
                            if fidelityfx_enabled { OK } else { MUTED },
                            "The open FidelityFX SDK supports DirectX 12 and Vulkan, but its effect DLLs belong to the game integration rather than the launcher.",
                            "The launcher links the original GitHub source and requires a SHA-256 release asset before any package download.",
                            "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
                            acts,
                        );
                    });
            });
    }

    fn page_game_settings(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        self.ensure_game_settings_loaded();
        let is_linux = !cfg!(windows);
        let is_amd_linux = is_linux && self.gpu.vendor == "amd";
        let native_dlss_available = self.gpu.vendor == "nvidia";
        if is_amd_linux {
            let _ = self.repair_amd_linux_game_settings();
        }
        self.enforce_frame_generation_limit();
        let frame_generation_choices = if self.frame_generation_limited() {
            vec![("default", "Default / Off"), ("off", "Off"), ("2x", "2x")]
        } else {
            vec![
                ("default", "Default / Off"),
                ("off", "Off"),
                ("2x", "2x"),
                ("3x", "3x"),
                ("4x", "4x"),
                ("5x", "5x"),
                ("6x", "6x"),
            ]
        };
        let path = self.game_settings_path();
        let path_text = path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "No installed LARP version selected".into());
        let can_edit = path.is_some();
        let can_save = can_edit && self.running.is_none();
        let dirty = self.game_settings_text != self.game_settings_saved_text;
        egui::CentralPanel::default()
            .frame(page_frame(18, self.cfg.modern_ui))
            .show(ctx, |ui| {
            Self::settings_heading(
                ui,
                "Game settings",
                if is_linux {
                    "Tune the Linux environment file used by LARP before launch."
                } else {
                    "Tune options.ini and optional Windows integrations for the selected build."
                },
                self.accent(),
                self.cfg.modern_ui,
                acts,
                true,
            );

            egui::ScrollArea::vertical()
                .id_salt("game_settings_page_scroll")
                .max_height(ui.available_height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::NONE
                .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                .stroke(Stroke::new(
                    1.0_f32,
                    if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                ))
                .inner_margin(if self.cfg.modern_ui { 16 } else { 14 })
                .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("File:").strong());
                        ui.label(RichText::new(path_text.clone()).font(FontId::monospace(13.0)));
                    });
                    ui.label(muted(if is_linux {
                        "Linux path: ~/.config/larp/linux.env (or XDG_CONFIG_HOME/larp/linux.env). Use KEY=value or export KEY=value."
                    } else {
                        "Windows path: <selected LARP build folder>\\options.ini. Use key = value lines."
                    }));
                    if !native_dlss_available {
                        ui.label(
                            RichText::new(
                                if is_amd_linux {
                                    "AMD GPU detected: native DLSS is unavailable. The launcher uses FSR here; enable FSR4 and run LARP setup once. OptiScaler can translate compatible game DLSS inputs, but it still needs a supported FSR/XeSS output runtime."
                                } else {
                                    "Native DLSS is unavailable because no NVIDIA GPU was detected. Choose FSR, XeSS, or DittoSR instead."
                                },
                            )
                            .color(WARN),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, "Reload").clicked() {
                            acts.push(Act::ReloadGameSettings);
                        }
                        if ui
                            .add_enabled(can_save, egui::Button::new("Save"))
                            .clicked()
                        {
                            acts.push(Act::SaveGameSettings);
                        }
                        if button(ui, "Open file").clicked() {
                            acts.push(Act::OpenGameSettings);
                        }
                        if dirty {
                            ui.label(RichText::new("Unsaved changes").color(WARN));
                        } else if self.running.is_some() {
                            ui.label(muted("Stop the game before saving."));
                        }
                    });
                    if !can_edit {
                        ui.label(RichText::new("Install and select a version on Versions first.").color(WARN));
                    }
                    if !self.game_settings_status.is_empty() {
                        ui.label(muted(self.game_settings_status.clone()));
                    }
                    });

                    ui.add_space(10.0);
                    egui::Frame::NONE
                .fill(if self.cfg.modern_ui { MODERN_PANEL } else { PANEL })
                .stroke(Stroke::new(
                    1.0_f32,
                    if self.cfg.modern_ui { MODERN_BORDER } else { BORDER },
                ))
                .inner_margin(if self.cfg.modern_ui { 16 } else { 14 })
                .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                .show(ui, |ui| {
                    ui.label(RichText::new("Common F10 settings").size(17.0).strong());
                    ui.label(muted("Use the controls below for the most common display, upscaling, HDR, frame-generation, and memory options. Changes are also reflected in the file editor."));
                    ui.add_space(8.0);
                    ui.add_enabled_ui(can_edit, |ui| {
                        egui::Grid::new("game_settings_controls")
                            .num_columns(2)
                            .spacing([28.0, 10.0])
                            .show(ui, |ui| {
                                self.game_setting_combo(
                                    ui,
                                    "game_resolution",
                                    "Output resolution",
                                    "resolution",
                                    "LARP_RESOLUTION",
                                    &[
                                        ("default", "Default"),
                                        ("4k", "4K / 2160p"),
                                        ("2560x1080", "Ultrawide 1080p (2560×1080)"),
                                        ("3440x1440", "Ultrawide 1440p (3440×1440)"),
                                        ("3840x1600", "Ultrawide 1600p (3840×1600)"),
                                        ("5120x1440", "Super ultrawide (5120×1440)"),
                                        ("1440p", "1440p"),
                                        ("1080p", "1080p"),
                                        ("936p", "936p"),
                                        ("720p", "720p"),
                                    ],
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_display_mode",
                                    "Display mode",
                                    "display_mode",
                                    "LARP_DISPLAY_MODE",
                                    &[
                                        ("default", "Default"),
                                        ("windowed", "Windowed"),
                                        ("borderless", "Borderless"),
                                    ],
                                );
                                ui.end_row();

                                self.game_setting_combo(
                                    ui,
                                    "game_frame_rate",
                                    "Frame-rate cap",
                                    "frame_rate",
                                    "LARP_FRAME_RATE",
                                    &[
                                        ("default", "Default"),
                                        ("30", "30 FPS"),
                                        ("40", "40 FPS"),
                                        ("60", "60 FPS"),
                                        ("120", "120 FPS"),
                                        ("144", "144 FPS"),
                                        ("165", "165 FPS"),
                                        ("240", "240 FPS"),
                                    ],
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_exposure",
                                    "Exposure",
                                    "exposure",
                                    "LARP_EXPOSURE",
                                    &[
                                        ("default", "Default"),
                                        ("-2.0", "-2.0 EV"),
                                        ("-1.0", "-1.0 EV"),
                                        ("-0.5", "-0.5 EV"),
                                        ("0.0", "0.0 EV"),
                                        ("0.5", "+0.5 EV"),
                                        ("1.0", "+1.0 EV"),
                                        ("2.0", "+2.0 EV"),
                                    ],
                                );
                                ui.end_row();

                                let upscaler_choices = if !native_dlss_available {
                                    vec![
                                        ("default", "Default"),
                                        ("off", "Off"),
                                        ("fsr", "AMD FSR (FSR4 via Proton)"),
                                        ("xess", "Intel XeSS (runtime/native)"),
                                        ("dittosr", "DittoSR"),
                                    ]
                                } else {
                                    vec![
                                        ("default", "Default"),
                                        ("off", "Off"),
                                        ("dlss", "NVIDIA DLSS"),
                                        ("fsr", "AMD FSR"),
                                        ("fsr4", "AMD FSR 4 (runtime/native)"),
                                        ("xess", "Intel XeSS (runtime/native)"),
                                        ("dittosr", "DittoSR"),
                                    ]
                                };
                                self.game_setting_combo(
                                    ui,
                                    "game_upscaler",
                                    "Upscaler",
                                    "upscaler",
                                    "LARP_UPSCALER",
                                    &upscaler_choices,
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_upscaler_scale",
                                    "Upscaler scale",
                                    "upscaler_mode",
                                    "LARP_UPSCALER_SCALE",
                                    &[
                                        ("default", "Default"),
                                        ("native", "Native"),
                                        ("ultra quality", "Ultra quality"),
                                        ("quality", "Quality"),
                                        ("balanced", "Balanced"),
                                        ("performance", "Performance"),
                                        ("ultra performance", "Ultra performance"),
                                    ],
                                );
                                ui.end_row();

                                self.game_setting_combo(
                                    ui,
                                    "game_frame_generation",
                                    "Frame generation",
                                    "frame_generation",
                                    "LARP_FRAME_GENERATION",
                                    &frame_generation_choices,
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_frame_generator",
                                    "Frame generator",
                                    "frame_generator",
                                    "LARP_FRAME_GENERATOR",
                                    if !native_dlss_available {
                                        &[
                                            ("default", "Default"),
                                            ("fsr", "FSR / FSR4 via Proton"),
                                            ("xess", "XeFG"),
                                            ("mvfg", "MVFG"),
                                        ]
                                    } else {
                                        &[
                                            ("default", "Default"),
                                            ("dlss", "DLSS"),
                                            ("fsr", "FSR"),
                                            ("fsr4", "FSR 4"),
                                            ("xess", "XeFG"),
                                            ("mvfg", "MVFG"),
                                        ]
                                    },
                                );
                                ui.end_row();

                                self.game_setting_combo(
                                    ui,
                                    "game_hdr",
                                    "HDR",
                                    "hdr",
                                    "LARP_HDR",
                                    &[("default", "Default / Off"), ("0", "Off"), ("1", "On")],
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_reflex",
                                    "NVIDIA Reflex",
                                    "reflex",
                                    "LARP_REFLEX",
                                    &[
                                        ("default", "Default"),
                                        ("off", "Off"),
                                        ("on", "On"),
                                        ("boost", "On + Boost"),
                                    ],
                                );
                                ui.end_row();

                                self.game_setting_combo(
                                    ui,
                                    "game_texture_detail",
                                    "Texture detail",
                                    "texture_detail",
                                    "LARP_TEXTURE_DETAIL",
                                    &[
                                        ("default", "Default / Full"),
                                        ("0", "Full"),
                                        ("1", "1 level down"),
                                        ("2", "2 levels down"),
                                    ],
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_stream_budget",
                                    "Stream budget",
                                    "stream_budget",
                                    "LARP_STREAM_BUDGET",
                                    &[
                                        ("default", "Default"),
                                        ("2000", "2000 MB"),
                                        ("3000", "3000 MB"),
                                        ("4000", "4000 MB"),
                                        ("5000", "5000 MB"),
                                        ("6000", "6000 MB"),
                                    ],
                                );
                                ui.end_row();

                                self.game_setting_combo(
                                    ui,
                                    "game_card_budget",
                                    "Card budget",
                                    "card_budget",
                                    "LARP_CARD_BUDGET",
                                    &[
                                        ("default", "Default"),
                                        ("4096", "4096 MB"),
                                        ("6144", "6144 MB"),
                                        ("8192", "8192 MB"),
                                        ("10240", "10240 MB"),
                                        ("12288", "12288 MB"),
                                    ],
                                );
                                self.game_setting_combo(
                                    ui,
                                    "game_cvv",
                                    "NVAPI CPU-visible VRAM",
                                    "nvapi_cvv",
                                    "LARP_CVV",
                                    &[("default", "Default / Off"), ("0", "Off"), ("1", "On")],
                                );
                                ui.end_row();
                            });
                    });
                    });

                    self.enforce_frame_generation_limit();
                    if !self.game_settings_warning.is_empty() {
                        ui.label(RichText::new(self.game_settings_warning.clone()).color(WARN));
                    }

                    ui.add_space(10.0);
                    ui.add_enabled_ui(can_edit, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.game_settings_text)
                                .font(TextStyle::Monospace)
                                .desired_rows(24)
                                .desired_width(f32::INFINITY)
                                .code_editor(),
                        );
                    });

                    ui.add_space(8.0);
                    egui::CollapsingHeader::new("F10 settings found in the LARP source")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.label(muted("Availability depends on the installed build and GPU. Changes made here are read on the next launch; controls.ini remains a separate input file."));
                            ui.label("Display: language, resolution, frame rate, display mode, gamma, exposure, HDR, motion blur and sync interval.");
                            ui.label("Upscaling: DLSS, FSR or DittoSR, render scale, sharpening, frame generation, frame generator, Reflex and texture detail.");
                            ui.label("Performance: stream/card memory budgets, NVAPI CPU-visible VRAM, pipeline cache and graphics quality options.");
                            ui.label("Input: controls mode, prompts, mouse sensitivity, invert-Y, wheel direction, vehicle auto-center and DualSense options.");
                            ui.label("Windows example:  frame_rate = 60    upscaler = dlss    frame_generation = 2x");
                            ui.label("Linux example:    LARP_FRAME_RATE=60    LARP_UPSCALER=dlss    LARP_FRAME_GENERATION=2x");
                        });
                });
        });
    }

    fn fluxer_logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if let Some(texture) = &self.fluxer_logo_texture {
            return Some(texture.clone());
        }
        let reader = ImageReader::new(Cursor::new(FLUXER_LOGO_PNG))
            .with_guessed_format()
            .ok()?;
        let decoded = reader.decode().ok()?.to_rgba8();
        let (width, height) = (decoded.width(), decoded.height());
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return None;
        }
        let color_image =
            ColorImage::from_rgba_unmultiplied([width as usize, height as usize], decoded.as_raw());
        let texture = ctx.load_texture(
            "fluxer-logo",
            color_image,
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
        );
        self.fluxer_logo_texture = Some(texture.clone());
        Some(texture)
    }

    fn github_logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if let Some(texture) = &self.github_logo_texture {
            return Some(texture.clone());
        }
        let reader = ImageReader::new(Cursor::new(GITHUB_LOGO_PNG))
            .with_guessed_format()
            .ok()?;
        let decoded = reader.decode().ok()?.to_rgba8();
        let (width, height) = (decoded.width(), decoded.height());
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return None;
        }
        let color_image =
            ColorImage::from_rgba_unmultiplied([width as usize, height as usize], decoded.as_raw());
        let texture = ctx.load_texture(
            "github-logo",
            color_image,
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
        );
        self.github_logo_texture = Some(texture.clone());
        Some(texture)
    }

    fn info_link_card(
        ui: &mut egui::Ui,
        acts: &mut Vec<Act>,
        title: &str,
        description: &str,
        url: &str,
        logo: Option<&egui::TextureHandle>,
        fallback: &str,
        fallback_color: Color32,
        modern: bool,
    ) {
        card_frame(modern).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(texture) = logo {
                    ui.add(
                        egui::Image::from_texture(texture)
                            .fit_to_exact_size(Vec2::splat(52.0))
                            .corner_radius(10),
                    );
                } else {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(10), fallback_color);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        fallback,
                        FontId::proportional(20.0),
                        Color32::WHITE,
                    );
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(17.0).strong());
                    ui.add_space(2.0);
                    ui.label(muted(description));
                    ui.label(muted(url));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "Open").clicked() {
                        acts.push(Act::OpenUrl(url.to_owned()));
                    }
                });
            });
        });
        ui.add_space(10.0);
    }

    fn page_info(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let modern = self.cfg.modern_ui;
        let fluxer_logo = self.fluxer_logo(ctx);
        let github_logo = self.github_logo(ctx);
        egui::CentralPanel::default()
            .frame(page_frame(24, modern))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Info",
                    "Official community, launcher, and achievement project links.",
                    self.accent(),
                    modern,
                );
                egui::ScrollArea::vertical()
                    .id_salt("info_page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Community and project links");
                        ui.add_space(6.0);
                        Self::info_link_card(
                            ui,
                            acts,
                            "Official LARP Fluxer",
                            "Community chat, support, and announcements.",
                            "https://fluxer.gg/AIsq2bg7",
                            fluxer_logo.as_ref(),
                            "F",
                            BLUE,
                            modern,
                        );
                        Self::info_link_card(
                            ui,
                            acts,
                            "LARP GitHub",
                            "Official LARP source code and project repository.",
                            "https://github.com/larpcity/larp",
                            github_logo.as_ref(),
                            "GH",
                            BLUE,
                            modern,
                        );
                        Self::info_link_card(
                            ui,
                            acts,
                            "Base for achievements",
                            "The achievements project used as the launcher integration base.",
                            "https://github.com/AliAkczaa/achievements",
                            github_logo.as_ref(),
                            "A",
                            GREEN,
                            modern,
                        );
                        Self::info_link_card(
                            ui,
                            acts,
                            "Launcher GitHub",
                            "Launcher source code, releases, and issue tracking.",
                            "https://github.com/C650Server/larpcity-launcher",
                            github_logo.as_ref(),
                            "GH",
                            BLUE,
                            modern,
                        );
                    });
            });
    }

    fn page_logs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        egui::CentralPanel::default()
            .frame(page_frame(24, self.cfg.modern_ui))
            .show(ctx, |ui| {
                page_heading(
                    ui,
                    "Logs",
                    "Review launcher and game output when something does not start as expected.",
                    self.accent(),
                    self.cfg.modern_ui,
                );
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Open play.log").clicked() {
                            acts.push(Act::OpenPlayLog);
                        }
                        if button(ui, "Clear").clicked() {
                            acts.push(Act::ClearLog);
                        }
                        if button(ui, "Copy all").clicked() {
                            acts.push(Act::CopyLog);
                        }
                    });
                });
                let h = (ui.available_height() - 24.0).max(60.0);
                egui::Frame::NONE
                    .fill(if self.cfg.modern_ui {
                        MODERN_PANEL
                    } else {
                        PANEL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if self.cfg.modern_ui {
                            MODERN_BORDER
                        } else {
                            BORDER
                        },
                    ))
                    .inner_margin(if self.cfg.modern_ui { 14 } else { 12 })
                    .corner_radius(if self.cfg.modern_ui { 12 } else { 8 })
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(ui.available_width(), h));
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .max_height(h)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(self.log.as_str()).monospace().size(12.5),
                                    )
                                    .selectable(true),
                                );
                            });
                    });
            });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(d) = self.dialog.take() else { return };
        if matches!(&d, Dialog::ImportExisting) {
            self.dialog_import_existing(ctx);
            return;
        }
        let (title, text, buttons): (String, String, Vec<(&str, Option<Color32>, u8)>) = match &d {
            Dialog::Alert(t, x) => (t.clone(), x.clone(), vec![("OK", None, 0)]),
            Dialog::ConfirmStop => ("Stop the game".into(), "Stop the game now? Progress since your last save is lost.".into(), vec![("Stop game", Some(RED), 1), ("Keep playing", None, 0)]),
            Dialog::ConfirmUninstall(t) => (
                if self
                    .installed_by_tag(t)
                    .map(|installed| !installed.meta.external_path.is_empty())
                    .unwrap_or(false)
                {
                    format!("Remove {t} from launcher")
                } else {
                    format!("Uninstall {t}")
                },
                if self
                    .installed_by_tag(t)
                    .map(|installed| !installed.meta.external_path.is_empty())
                    .unwrap_or(false)
                {
                    "Only the launcher registration will be removed. The original LARP files will be left untouched.".into()
                } else {
                    "Saves, settings and the Proton prefix are shared by all versions and stay where they are.".into()
                },
                if self
                    .installed_by_tag(t)
                    .map(|installed| !installed.meta.external_path.is_empty())
                    .unwrap_or(false)
                {
                    vec![("Remove", Some(RED), 1), ("Cancel", None, 0)]
                } else {
                    vec![("Uninstall", Some(RED), 1), ("Cancel", None, 0)]
                },
            ),
            Dialog::ConfirmRestoreSave(archive) => (
                "Overwrite current save?".into(),
                format!(
                    "Restoring this snapshot will delete the current save files for {} and replace them with the snapshot.\n\nSnapshot:\n{}\n\nChoose Overwrite to continue without a backup, or Create a backup to save the current files first.",
                    self.cfg.selected_version,
                    archive.display()
                ),
                vec![
                    ("Overwrite", Some(RED), 1),
                    ("Create a backup and overwrite", None, 2),
                    ("Cancel", None, 0),
                ],
            ),
            Dialog::SetupFirst => (
                "Proton setup has not been run".into(),
                "Without it ray tracing stays off and the world can render black. Run setup now?".into(),
                vec![("Run setup", Some(self.accent()), 1), ("Play anyway", None, 2), ("Cancel", None, 0)],
            ),
            Dialog::FirstRunSetup => (
                "Welcome to LARP Launcher".into(),
                format!(
                    "This {} build detected: {}. The launcher will filter releases for your platform, verify SHA-256 checksums before installing, and keep installs reversible. You can choose the game folder, versions folder, and Linux Proton settings at any time.",
                    platform_label(),
                    self.gpu.name
                ),
                vec![
                    ("Open Settings", Some(self.accent()), 1),
                    ("Use defaults", None, 2),
                    ("Skip", None, 0),
                ],
            ),
            Dialog::ConfirmQuit(x) => ("Quit launcher".into(), x.clone(), vec![("Quit", Some(RED), 1), ("Stay", None, 0)]),
            Dialog::ImportExisting => unreachable!("import dialog is rendered separately"),
        };
        let mut choice: Option<u8> = None;
        let resp = egui::Modal::new(egui::Id::new("dialog")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(title).size(18.0).strong());
            ui.add_space(4.0);
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (label, fill, id) in &buttons {
                    let clicked = match fill {
                        Some(f) => {
                            color_button(ui, RichText::new(*label), *f, true, Vec2::ZERO).clicked()
                        }
                        None => button(ui, label).clicked(),
                    };
                    if clicked {
                        choice = Some(*id);
                    }
                }
            });
        });
        if choice.is_none() && resp.should_close() {
            choice = Some(0);
        }
        match (choice, d) {
            (None, d) => self.dialog = Some(d),
            (Some(1), Dialog::ConfirmStop) => self.stop_process(),
            (Some(1), Dialog::ConfirmUninstall(t)) => {
                if let Some(i) = self.installed_by_tag(&t).cloned() {
                    let external = !i.meta.external_path.is_empty();
                    match std::fs::remove_dir_all(&i.dir) {
                        Ok(()) if external => self.log_line(&format!("[launcher] Removed imported installation {t}; original files were left untouched.\n")),
                        Ok(()) => self.log_line(&format!("[launcher] Uninstalled {t}.\n")),
                        Err(e) => self.alert("Uninstall failed", e.to_string()),
                    }
                    self.refresh_installed();
                }
            }
            (Some(1), Dialog::ConfirmRestoreSave(path)) => {
                self.restore_save_snapshot_now(&path, false);
            }
            (Some(2), Dialog::ConfirmRestoreSave(path)) => {
                self.restore_save_snapshot_now(&path, true);
            }
            (Some(1), Dialog::SetupFirst) => self.run_setup(false),
            (Some(2), Dialog::SetupFirst) => self.launch_game(),
            (Some(1), Dialog::FirstRunSetup) => {
                self.cfg.setup_completed = true;
                self.page = Page::Settings;
            }
            (Some(2), Dialog::FirstRunSetup) | (Some(0), Dialog::FirstRunSetup) => {
                self.cfg.setup_completed = true;
            }
            (Some(1), Dialog::ConfirmQuit(_)) => {
                self.allow_close = true;
                if let Some(j) = &self.job {
                    j.cancel.store(true, Ordering::Relaxed);
                }
                self.save();
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn dialog_import_existing(&mut self, ctx: &egui::Context) {
        let Some(draft) = self.existing_import.as_ref() else {
            return;
        };
        let accent = self.accent();
        let root = draft.info.root_dir.display().to_string();
        let candidate_labels: Vec<String> = draft
            .candidates
            .iter()
            .map(|candidate| candidate.label.clone())
            .collect();
        let selected_before = draft.selected;
        let current_tag = draft.tag.clone();
        let matched_release = self
            .release(&current_tag)
            .map(|release| format!("Release metadata found: {}", release.name));
        let mut submit = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("import_existing_dialog")).show(ctx, |ui| {
            ui.set_width(500.0);
            ui.label(RichText::new("Add existing LARP installation").size(18.0).strong());
            ui.add_space(4.0);
            ui.label(muted("The launcher will register this folder in Versions without copying or modifying its files."));
            ui.label(muted(root.clone()));
            ui.add_space(8.0);

            let Some(draft) = self.existing_import.as_mut() else {
                return;
            };
            ui.label("Version source");
            egui::ComboBox::from_id_salt("existing_install_version_source")
                .width(460.0)
                .selected_text(
                    candidate_labels
                        .get(draft.selected)
                        .cloned()
                        .unwrap_or_else(|| "Custom version".into()),
                )
                .show_ui(ui, |ui| {
                    for (index, label) in candidate_labels.iter().enumerate() {
                        ui.selectable_value(&mut draft.selected, index, label);
                    }
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Version/tag");
                ui.add(egui::TextEdit::singleline(&mut draft.tag).desired_width(330.0));
            });
            ui.horizontal(|ui| {
                ui.label("Display name");
                ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(330.0));
            });
            if let Some(text) = &matched_release {
                ui.label(RichText::new(text).color(OK).size(12.5));
            } else if !current_tag.is_empty() {
                ui.label(muted("No matching downloaded release metadata; the version will be registered as custom."));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if color_button(ui, RichText::new("Add installation").strong(), accent, true, Vec2::ZERO).clicked() {
                    submit = true;
                }
                if button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
        });

        let selected_after = self
            .existing_import
            .as_ref()
            .map(|draft| draft.selected)
            .unwrap_or(selected_before);
        if selected_after != selected_before {
            let tag = self
                .existing_import
                .as_ref()
                .and_then(|draft| draft.candidates.get(selected_after))
                .map(|candidate| candidate.tag.clone())
                .unwrap_or_default();
            let name = self
                .release(&tag)
                .map(|release| release.name.clone())
                .unwrap_or_else(|| tag.clone());
            if let Some(draft) = self.existing_import.as_mut() {
                draft.tag = tag;
                draft.name = name;
            }
        }
        if submit {
            self.import_existing_installation();
        } else if cancel || response.should_close() {
            self.existing_import = None;
        } else {
            self.dialog = Some(Dialog::ImportExisting);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            self.handle(m);
        }
        self.poll_achievements();
        if self.umu_checked.elapsed() > Duration::from_secs(2) {
            self.umu_checked = Instant::now();
            self.umu_found = cfg!(windows) || command_exists("umu-run", &build_env(&self.cfg).0);
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            let mut reasons = Vec::new();
            if self.job.is_some() {
                reasons.push("A version is still installing and will be cancelled.");
            }
            if let Some(r) = &self.running {
                reasons.push(if r.kind == Kind::Play {
                    "The game keeps running after the launcher closes."
                } else {
                    "Proton setup keeps running after the launcher closes."
                });
            }
            if !reasons.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::ConfirmQuit(reasons.join(" ")));
            }
        }

        let mut acts: Vec<Act> = Vec::new();
        self.sidebar(ctx, &mut acts);
        match self.page {
            Page::Play => self.page_play(ctx, &mut acts),
            Page::Versions => self.page_versions(ctx, &mut acts),
            Page::Saves => self.page_saves(ctx, &mut acts),
            Page::Runtimes => self.page_runtimes_v2(ctx, &mut acts),
            Page::Mods => self.page_mods(ctx, &mut acts),
            Page::Achievements => self.page_achievements(ctx, &mut acts),
            Page::Settings => self.page_settings(ctx, &mut acts),
            Page::GameSettings => self.page_game_settings(ctx, &mut acts),
            Page::Logs => self.page_logs(ctx, &mut acts),
            Page::Info => self.page_info(ctx, &mut acts),
        }
        self.dialogs(ctx);
        self.achievement_toast_ui(ctx);
        for a in acts {
            self.apply(a);
        }
        self.save();
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.running_play() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1100.0, 650.0])
            .with_title("LARP Launcher")
            .with_app_id("larp-launcher"),
        ..Default::default()
    };
    eframe::run_native(
        "LARP Launcher",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
