#![windows_subsystem = "windows"]

mod apps;
mod sheets;
mod sidebar;
mod webview_com;

use std::env;
use std::fs;
use std::mem::zeroed;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use apps::{AppId, ALLOWED_ALL_IDB_DOMAINS};
use lite_core::adblock;
use lite_core::updater::{self, ReleaseInfo, UpdateConfig};
use lite_core::{
    acquire_single_instance_mutex, cleanup_user_data, ensure_ntfs_compression_async,
    get_dir_size_bytes, get_total_ram_mb, is_startup_enabled, load_app_icon,
    open_in_default_browser, remove_tray_icon, setup_tray_icon,
    show_tray_balloon, show_webview2_missing_dialog, to_wide, toggle_startup,
    trim_all_processes_memory, CleanupMode,
};
use sidebar::update_bar::Panel;
use sidebar::{NativeChrome, NativeUiSnapshot, SIDEBAR_LOGICAL_WIDTH};
use sheets::ZaloTarget;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{
    MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, SetFocus, UnregisterHotKey, MOD_ALT, VK_CONTROL, VK_F5, VK_MENU,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, DestroyMenu, GetClientRect, GetCursorPos,
    IsIconic, MessageBoxW, PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, IDYES,
    MB_ICONINFORMATION, MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON, WM_USER, WNDPROC,
};

#[derive(Debug, Clone)]
pub enum UserEvent {
    ToggleWindow,
    ShowWindow,
    SwitchTab(AppId),
    UnloadTab(AppId),
    UnloadAllInactive,
    ReloadActiveTab,
    ToggleActiveMute,
    ToggleGlobalMute,
    ToggleAdBlock,
    ToggleBackgroundAudio(AppId),
    OpenInBrowser,
    SheetsNavigate(u64, String),
    SheetsOpenZalo(u64, ZaloTarget),
    ZaloReady(u64, bool),
    ZaloGroupUnavailable(u64),
    ResetSheetsZoom,
    SheetsLoaded(u64, u8),
    ThreadsReading(u64, bool),
    SleepInactiveTabs,
    TrimRamNow,
    CleanDiskStorage,
    CheckForUpdates,
    AutoCheck,
    UpdateChecked(Result<Option<ReleaseInfo>, String>),
    InstallUpdate(String),
    DismissUpdate,
    DownloadFinished(Result<Vec<u8>, String>),
    ToggleStartup,
    ExitApp,
    MaintenanceTick,
    UnreadChanged(AppId, u64, u32),
    AudioStateChanged(AppId, u64, bool),
    SpotifyMuted(u64, bool),
    FullscreenChanged(AppId, u64, bool),
    TabSuspended(AppId, u64, bool),
}

const APP_NAME: &str = "Social Lite";
const STARTUP_REG_NAME: &str = "SocialLite";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\SocialLiteHubSingleInstanceMutex";
const WAKE_INSTANCE_MSG: &str = "WM_SHOW_SOCIALLITE_INSTANCE";

const UPDATE_CONFIG: UpdateConfig = UpdateConfig {
    asset_name: "social-lite.exe",
    user_agent_prefix: "SocialLite-Rust",
    current_version: updater::CURRENT_VERSION,
};

const WM_TRAYICON: u32 = WM_USER + 102;
const HOTKEY_ALT_X: i32 = 9002;
const TRAY_UID: u32 = 1002;

const IDM_TOGGLE: usize = 3001;
const IDM_TAB_BASE: usize = 3100;
const IDM_AUDIO_BASE: usize = 3200;
const IDM_BROWSER: usize = 3017;
const IDM_GLOBAL_MUTE: usize = 3007;
const IDM_ADBLOCK: usize = 3015;
const IDM_SLEEP_OTHERS: usize = 3008;
const IDM_UNLOAD_INACTIVE: usize = 3016;
const IDM_RAM_CLEAN: usize = 3009;
const IDM_DISK_CLEAN: usize = 3010;
const IDM_RELOAD: usize = 3011;
const IDM_UPDATE: usize = 3012;
const IDM_STARTUP: usize = 3013;
const IDM_EXIT: usize = 3014;

static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_WAKE_INSTANCE: AtomicU32 = AtomicU32::new(0);
static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static IS_WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);
static IS_UPDATING: AtomicBool = AtomicBool::new(false);
static BACKGROUND_AUDIO: [AtomicBool; AppId::COUNT] =
    [const { AtomicBool::new(true) }; AppId::COUNT];

fn pause_on_leave(app: AppId) -> bool {
    app.pause_media_on_leave()
        || (app.background_player() && !BACKGROUND_AUDIO[app.index()].load(Ordering::Relaxed))
}
static GLOBAL_MUTED: AtomicBool = AtomicBool::new(false);
static IS_SPAWNING_WEBVIEW: AtomicBool = AtomicBool::new(false);
static PENDING_TAB_SWITCH: AtomicU8 = AtomicU8::new(u8::MAX);
static EVENT_PROXY: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();
static USER_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static LATEST_UPDATE: Mutex<Option<ReleaseInfo>> = Mutex::new(None);

/// Serializes rapid tab switches while a WebView2 controller is initializing on the UI thread
/// (prevents nested Win32 modal-loop re-entrancy bugs and Z-order overlap).
pub fn request_tab_switch(target: AppId) {
    if IS_SPAWNING_WEBVIEW.load(Ordering::SeqCst) {
        PENDING_TAB_SWITCH.store(target.index() as u8, Ordering::SeqCst);
        return;
    }
    if let Some(proxy) = EVENT_PROXY.get() {
        let _ = proxy.send_event(UserEvent::SwitchTab(target));
    }
}

/// Exact Chromium args shared identically across every lazy-loaded child WebView.
/// Passing the exact same arguments to all WebViews sharing one `WebContext` prevents WebView2
/// environment-mismatch errors (`0x8007139F`).
fn shared_browser_args() -> String {
    [
        "--renderer-process-limit=3",
        "--disk-cache-size=62914560",
        "--media-cache-size=41943040",
        // Wry skips its autoplay flag when additional browser arguments are supplied.
        "--autoplay-policy=no-user-gesture-required",
        // Silence sites even if a previous build granted notification permission.
        "--disable-notifications",
        "--disable-crash-reporter",
        "--disable-domain-reliability",
        "--disable-sync",
        "--no-pings",
        "--disable-features=Translate,OptimizationHints,MediaRouter",
        "--enable-features=msWebView2BrowserHitTransparent",
    ]
    .join(" ")
}

fn client_physical_size(hwnd: HWND) -> (i32, i32) {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

fn compute_sidebar_width(w: i32, scale: f64) -> i32 {
    let max_w = (w / 2).max(1);
    let min_w = 44.min(max_w);
    ((SIDEBAR_LOGICAL_WIDTH * scale).round() as i32).clamp(min_w, max_w)
}

fn compute_layout_metrics(window: &Window, hwnd: HWND, fullscreen: bool) -> (i32, i32, i32, Rect) {
    let (w, h) = client_physical_size(hwnd);
    if fullscreen {
        let full_content = Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(w, h).into(),
        };
        return (0, w, h, full_content);
    }

    let scale = window.scale_factor();
    let sidebar_w = compute_sidebar_width(w, scale);
    let content_w = (w - sidebar_w).max(1);

    let content_rect = Rect {
        position: PhysicalPosition::new(sidebar_w, 0).into(),
        size: PhysicalSize::new(content_w, h).into(),
    };
    (sidebar_w, w, h, content_rect)
}

#[derive(Default)]
struct ZaloGroup {
    ready: bool,
    pending: Option<String>,
}

impl ZaloGroup {
    fn take_ready(&mut self) -> Option<String> {
        if self.ready { self.pending.take() } else { None }
    }
}

struct TabState {
    webview: Option<WebView>,
    generation: u64,
    last_url: Option<String>,
    unread: u32,
    playing_audio: bool,
    player_muted: bool,
    group: ZaloGroup,
    suspended: bool,
    threads_read_only: bool,
    last_inactive_at: Option<Instant>,
}

impl TabState {
    fn new() -> Self {
        Self {
            webview: None,
            generation: 0,
            last_url: None,
            unread: 0,
            playing_audio: false,
            player_muted: false,
            group: ZaloGroup::default(),
            suspended: false,
            threads_read_only: false,
            last_inactive_at: None,
        }
    }

    fn open_pending_group(&mut self, hwnd: HWND) {
        let Some(wv) = &self.webview else { return; };
        let Some(code) = self.group.take_ready() else { return; };
        // Only a validated invite code is interpolated. Never navigate to the
        // public invitation page or send the code to an identity provider.
        let script = format!(
            "if (location.origin === 'https://chat.zalo.me') window.__slOpenZaloGroup?.('{code}');"
        );
        if wv.evaluate_script(&script).is_err() {
            show_group_error(hwnd);
        }
    }

    fn displayed_unread(&self) -> u32 {
        if self.webview.is_some() && !self.suspended {
            self.unread
        } else {
            0
        }
    }

    fn set_unread(&mut self, generation: u64, count: u32) -> bool {
        if self.webview.is_none() || self.generation != generation || self.unread == count {
            return false;
        }
        self.unread = count;
        !self.suspended
    }

    /// Drops the underlying WebView2 controller cleanly back to 0 MB.
    /// When `preserve_url` is true, reads the current URL natively via COM (works even while suspended)
    /// and saves it if it is a valid platform URL so reopening resumes where the user left off.
    fn drop_webview(&mut self, app: AppId, preserve_url: bool) {
        if preserve_url {
            if let Some(ref wv) = self.webview {
                if let Some(url) = webview_com::current_url(wv) {
                    if app.is_restorable_url(&url) {
                        self.last_url = Some(url);
                    }
                }
            }
        } else {
            self.last_url = None;
        }
        self.webview = None;
        self.generation = self.generation.wrapping_add(1);
        self.playing_audio = false;
        self.player_muted = false;
        self.group = ZaloGroup::default();
        self.suspended = false;
        self.threads_read_only = false;
        self.unread = 0;
        self.last_inactive_at = None;
    }
}

fn show_group_error(hwnd: HWND) {
    unsafe {
        show_tray_balloon(hwnd, TRAY_UID, "Zalo Web",
            "Không thể mở nhóm trong Zalo Web. Hãy tải lại tab Zalo rồi nhấn lại liên kết.");
    }
}

struct HubState {
    tabs: [TabState; AppId::COUNT],
    active: Option<AppId>,
    fullscreen: bool,
    last_ram_mb: f64,
    panel: Panel,
    checking: bool,
    deferred: Option<String>,
}

impl HubState {
    fn new() -> Self {
        Self {
            tabs: std::array::from_fn(|_| TabState::new()),
            // Strict On-Demand startup: no platforms loaded until the user clicks one!
            active: None,
            fullscreen: false,
            last_ram_mb: 0.0,
            panel: Panel::Hidden,
            checking: false,
            deferred: None,
        }
    }

    fn finish_check(&mut self, result: Result<Option<ReleaseInfo>, String>) {
        self.checking = false;
        let manual = self.panel == Panel::Checking;
        match result {
            Ok(Some(info)) if manual || self.deferred.as_ref() != Some(&info.tag) => {
                self.panel = Panel::Offer(info);
            }
            Ok(None) if manual => self.panel = Panel::Current,
            Err(error) if manual => self.panel = Panel::Failed(error),
            _ => {}
        }
    }

    fn dismiss_update(&mut self) {
        if let Panel::Offer(info) = &self.panel {
            self.deferred = Some(info.tag.clone());
        }
        if !matches!(self.panel, Panel::Downloading(_) | Panel::Checking) {
            self.panel = Panel::Hidden;
        }
    }

    fn any_playing_audio(&self) -> bool {
        self.tabs
            .iter()
            .any(|t| t.webview.is_some() && t.playing_audio)
    }

    fn sync_chrome(&self, window: &Window, chrome: &NativeChrome) {
        let active_muted = self.active.is_some_and(|a| {
            let tab = &self.tabs[a.index()];
            tab.player_muted || tab.webview.as_ref().is_some_and(webview_com::is_muted)
        });

        let snapshot = NativeUiSnapshot {
            active: self.active,
            loaded: AppId::ALL.map(|app| self.tabs[app.index()].webview.is_some()),
            sleeping: AppId::ALL.map(|app| self.tabs[app.index()].suspended),
            audio: AppId::ALL.map(|app| self.tabs[app.index()].playing_audio),
            unread: AppId::ALL.map(|app| self.tabs[app.index()].displayed_unread()),
            active_muted,
            adblock_enabled: adblock::is_adblock_enabled(),
            blocked_count: adblock::blocked_count(),
            ram_mb: self.last_ram_mb,
            scale: window.scale_factor() as f32,
        };
        chrome.update_state(snapshot);
    }

    fn apply_layout(&self, window: &Window, hwnd: HWND, chrome: &NativeChrome) {
        let (sidebar_w, total_w, total_h, mut content_rect) =
            compute_layout_metrics(window, hwnd, self.fullscreen);
        let show_welcome = self
            .active
            .is_none_or(|a| self.tabs[a.index()].webview.is_none());
        let width = (total_w - sidebar_w).max(1);
        let top = chrome.updates.place(&self.panel, sidebar_w, width,
            window.scale_factor() as f32, self.fullscreen);
        if top > 0 {
            content_rect.position = PhysicalPosition::new(sidebar_w, top).into();
            content_rect.size = PhysicalSize::new(width, (total_h - top).max(1)).into();
        }
        chrome.apply_layout(sidebar_w, total_w, total_h, self.fullscreen, show_welcome, top);

        for app in AppId::ALL {
            if let Some(ref wv) = self.tabs[app.index()].webview {
                let _ = wv.set_bounds(content_rect);
                let _ = wv.set_visible(self.active == Some(app));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_app_webview(
    window: &Window,
    hwnd: HWND,
    web_context: &mut WebContext,
    browser_args: &str,
    app: AppId,
    url: &str,
    generation: u64,
    proxy: EventLoopProxy<UserEvent>,
    visible: bool,
) -> Result<WebView, wry::Error> {
    let (_, _, _, content_rect) = compute_layout_metrics(window, hwnd, false);
    let ipc_proxy = proxy.clone();
    let popup_proxy = proxy.clone();

    let mut builder = WebViewBuilder::with_web_context(web_context)
        .with_url(url)
        .with_bounds(content_rect)
        .with_visible(visible)
        .with_hotkeys_zoom(app == AppId::Sheets)
        .with_clipboard(app.uses_trusted_permissions())
        .with_additional_browser_args(browser_args);

    for script in app.init_scripts() {
        builder = builder.with_initialization_script(script);
    }
    let badge_script = include_str!("badges.js").replace("__SERVICE__", app.key());
    // Install before page scripts use the Badging API. The script ignores child frames.
    builder = builder.with_initialization_script_for_main_only(&badge_script, false);
    if !adblock::is_adblock_enabled() {
        builder = builder
            .with_initialization_script("if (window.__slSetAdBlock) window.__slSetAdBlock(false);");
    }

    if app == AppId::Zalo {
        // Group invitation pages sometimes try to start the separate desktop client.
        builder = builder.with_navigation_handler(|url| {
            !url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("zalo"))
        });
    } else if matches!(
        app,
        AppId::ChatGpt
            | AppId::Threads
            | AppId::TikTok
            | AppId::Spotify
            | AppId::Gmail
            | AppId::Sheets
    ) {
        let link_proxy = proxy.clone();
        builder = builder.with_navigation_handler(move |url| {
            route_link(app, &url, generation, &link_proxy)
        });
    }
    let nav_proxy = proxy.clone();
    builder = builder.with_on_page_load_handler(move |event, _| {
        if matches!(event, wry::PageLoadEvent::Started) {
            let _ = nav_proxy.send_event(UserEvent::UnreadChanged(app, generation, 0));
            if app == AppId::Zalo {
                let _ = nav_proxy.send_event(UserEvent::ZaloReady(generation, false));
            }
            if app == AppId::Spotify {
                let _ = nav_proxy.send_event(UserEvent::SpotifyMuted(generation, false));
            }
            if app == AppId::Threads {
                let _ = nav_proxy.send_event(UserEvent::ThreadsReading(generation, false));
            }
        }
    });
    let wv = builder
        .with_ipc_handler(move |req| match req.body().as_str() {
            "zalo:ready" | "zalo:group-unavailable" if app == AppId::Zalo
                && req.uri().scheme_str() == Some("https")
                && req.uri().authority().map(|a| a.as_str()) == Some("chat.zalo.me") => {
                let event = if req.body() == "zalo:ready" {
                    UserEvent::ZaloReady(generation, true)
                } else {
                    UserEvent::ZaloGroupUnavailable(generation)
                };
                let _ = ipc_proxy.send_event(event);
            }
            "spotify:muted" | "spotify:audible" if app == AppId::Spotify
                && req.uri().scheme_str() == Some("https")
                && req.uri().authority().map(|a| a.as_str()) == Some("open.spotify.com") => {
                let _ = ipc_proxy.send_event(UserEvent::SpotifyMuted(
                    generation, req.body() == "spotify:muted",
                ));
            }
            "threads:reading" | "threads:editing" if app == AppId::Threads => {
                let _ = ipc_proxy.send_event(UserEvent::ThreadsReading(
                    generation,
                    req.body() == "threads:reading",
                ));
            }
            "reload" => {
                let _ = ipc_proxy.send_event(UserEvent::ReloadActiveTab);
            }
            body => {
                if let Some(count) = body.strip_prefix("unread:").and_then(|n| n.parse::<u32>().ok()) {
                    if req.uri().scheme_str() == Some("https")
                        && app.is_allowed_in_app_url(&req.uri().to_string())
                    {
                        let _ = ipc_proxy.send_event(UserEvent::UnreadChanged(
                            app, generation, count,
                        ));
                    }
                } else if let Some(target) = body.strip_prefix("switch:").and_then(AppId::from_key) {
                    request_tab_switch(target);
                }
            }
        })
        .with_new_window_req_handler(move |url| {
            if app == AppId::Sheets {
                if let Some(target) = sheets::popup_target(&url)
                    .or_else(|| sheets::document_target(&url))
                {
                    // Cancel the popup synchronously. Navigate on the UI loop after
                    // WebView2 returns from NewWindowRequested to avoid reentrancy.
                    return popup_proxy.send_event(UserEvent::SheetsNavigate(generation, target)).is_err();
                }
            }
            route_link(app, &url, generation, &popup_proxy)
        })
        .build_as_child(window)?;

    webview_com::attach_com_handlers(&wv, app, generation, proxy);
    if GLOBAL_MUTED.load(Ordering::Relaxed) {
        webview_com::set_muted(&wv, true);
    }
    Ok(wv)
}

fn route_link(app: AppId, url: &str, generation: u64, proxy: &EventLoopProxy<UserEvent>) -> bool {
    if app == AppId::Sheets {
        if let Some(target) = sheets::zalo_target(url) {
            // Cancel both same-window navigation and popups before leaving the sheet.
            let _ = proxy.send_event(UserEvent::SheetsOpenZalo(generation, target));
            return false;
        }
    }
    if app.is_allowed_in_app_url(url) {
        return true;
    }
    if url.starts_with("https://") || url.starts_with("http://") {
        open_in_default_browser(url);
    }
    false
}

fn confirm_work(hwnd: HWND, state: &HubState, target: Option<AppId>) -> bool {
    let protected = AppId::ALL
        .into_iter()
        .filter(|&app| {
            let tab = &state.tabs[app.index()];
            (target.is_none() || target == Some(app))
                && tab.webview.is_some()
                && app.keep_work_open(tab.threads_read_only)
        })
        .map(AppId::name)
        .collect::<Vec<_>>();
    if protected.is_empty() {
        return true;
    }
    let message = to_wide(&format!(
        "Thao tác này có thể làm mất nội dung chưa lưu trong {}.\nHãy kiểm tra đồng bộ và bản nháp trước khi tiếp tục.\n\nBạn có muốn tiếp tục?",
        protected.join(", ")
    ));
    unsafe {
        MessageBoxW(
            hwnd,
            message.as_ptr(),
            to_wide(APP_NAME).as_ptr(),
            MB_YESNO
                | MB_ICONINFORMATION
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_DEFBUTTON2,
        ) == IDYES
    }
}

unsafe fn show_tray_context_menu(hwnd: HWND) {
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }

    let (self_mb, total_mb) = get_total_ram_mb();
    let disk_mb = USER_DATA_DIR
        .get()
        .map(|p| get_dir_size_bytes(p) as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);

    let badge_str = to_wide(&format!(
        "⚡ Social Lite v{} - Smart On-Demand Rust",
        updater::CURRENT_VERSION
    ));
    let open_str = to_wide("Mở / Ẩn Social Lite (Alt + X)");
    let global_mute_str = to_wide("Tắt tiếng toàn bộ ứng dụng");
    let adblock_str = to_wide(&format!(
        "Chặn quảng cáo & tracker (Đã chặn: {})",
        adblock::blocked_count()
    ));
    let sleep_str = to_wide("Ngủ các tab đang ẩn ngay (Giảm RAM)");
    let unload_inactive_str = to_wide("Đóng tab ẩn (giữ nhạc và công việc đang mở)");
    let ram_info_str = to_wide(&format!(
        "Giải phóng RAM ngay (App: {:.1} MB | Tổng: {:.1} MB)",
        self_mb, total_mb
    ));
    let disk_info_str = to_wide(&format!(
        "Dọn an toàn dung lượng ổ đĩa (Đang dùng: {:.1} MB)",
        disk_mb
    ));
    let reload_str = to_wide("Tải lại tab hiện tại (F5)");
    let update_label = match LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
        Some(info) => format!(
            "⬆ Cập nhật bản mới {} (Hiện tại: v{})",
            info.tag,
            updater::CURRENT_VERSION
        ),
        None => format!(
            "Kiểm tra cập nhật từ GitHub (v{})",
            updater::CURRENT_VERSION
        ),
    };
    let update_str = to_wide(&update_label);
    let startup_str = to_wide("Khởi động cùng Windows");
    let exit_str = to_wide("Thoát hoàn toàn");

    AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, badge_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(hmenu, MF_STRING, IDM_TOGGLE, open_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    for app in AppId::ALL {
        let label = to_wide(&format!("Mở {} (Ctrl + {})", app.name(), app.shortcut()));
        AppendMenuW(hmenu, MF_STRING, IDM_TAB_BASE + app.index(), label.as_ptr());
    }
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(
        hmenu,
        MF_STRING,
        IDM_BROWSER,
        to_wide("Mở tab hiện tại trong trình duyệt").as_ptr(),
    );
    for app in AppId::ALL.into_iter().filter(|a| a.background_player()) {
        let checked = if BACKGROUND_AUDIO[app.index()].load(Ordering::Relaxed) {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        let label = to_wide(&format!("Cho phép {} phát nhạc nền", app.name()));
        AppendMenuW(
            hmenu,
            MF_STRING | checked,
            IDM_AUDIO_BASE + app.index(),
            label.as_ptr(),
        );
    }

    let mute_flags = if GLOBAL_MUTED.load(Ordering::Relaxed) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, mute_flags, IDM_GLOBAL_MUTE, global_mute_str.as_ptr());

    let adblock_flags = if adblock::is_adblock_enabled() {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, adblock_flags, IDM_ADBLOCK, adblock_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_SLEEP_OTHERS, sleep_str.as_ptr());
    AppendMenuW(
        hmenu,
        MF_STRING,
        IDM_UNLOAD_INACTIVE,
        unload_inactive_str.as_ptr(),
    );
    AppendMenuW(hmenu, MF_STRING, IDM_RAM_CLEAN, ram_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_DISK_CLEAN, disk_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RELOAD, reload_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_UPDATE, update_str.as_ptr());

    let startup_flags = if is_startup_enabled(STARTUP_REG_NAME) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, startup_flags, IDM_STARTUP, startup_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(hmenu, MF_STRING, IDM_EXIT, exit_str.as_ptr());

    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        hmenu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(hmenu);

    if let Some(proxy) = EVENT_PROXY.get() {
        match cmd as usize {
            IDM_TOGGLE => {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            id if (IDM_TAB_BASE..IDM_TAB_BASE + AppId::COUNT).contains(&id) => {
                let _ = proxy.send_event(UserEvent::ShowWindow);
                request_tab_switch(AppId::ALL[id - IDM_TAB_BASE]);
            }
            id if (IDM_AUDIO_BASE..IDM_AUDIO_BASE + AppId::COUNT).contains(&id) => {
                let _ = proxy.send_event(UserEvent::ToggleBackgroundAudio(
                    AppId::ALL[id - IDM_AUDIO_BASE],
                ));
            }
            IDM_BROWSER => {
                let _ = proxy.send_event(UserEvent::OpenInBrowser);
            }
            IDM_GLOBAL_MUTE => {
                let _ = proxy.send_event(UserEvent::ToggleGlobalMute);
            }
            IDM_ADBLOCK => {
                let _ = proxy.send_event(UserEvent::ToggleAdBlock);
            }
            IDM_SLEEP_OTHERS => {
                let _ = proxy.send_event(UserEvent::SleepInactiveTabs);
            }
            IDM_UNLOAD_INACTIVE => {
                let _ = proxy.send_event(UserEvent::UnloadAllInactive);
            }
            IDM_RAM_CLEAN => {
                let _ = proxy.send_event(UserEvent::TrimRamNow);
            }
            IDM_DISK_CLEAN => {
                let _ = proxy.send_event(UserEvent::CleanDiskStorage);
            }
            IDM_RELOAD => {
                let _ = proxy.send_event(UserEvent::ReloadActiveTab);
            }
            IDM_UPDATE => {
                let _ = proxy.send_event(UserEvent::CheckForUpdates);
            }
            IDM_STARTUP => {
                let _ = proxy.send_event(UserEvent::ToggleStartup);
            }
            IDM_EXIT => {
                let _ = proxy.send_event(UserEvent::ExitApp);
            }
            _ => {}
        }
    }
}

fn ctrl_only() -> bool {
    unsafe {
        GetKeyState(VK_CONTROL as i32) < 0
            && GetKeyState(VK_MENU as i32) >= 0
            && GetKeyState(VK_SHIFT as i32) >= 0
    }
}

unsafe extern "system" fn subclass_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_HOTKEY && wparam as i32 == HOTKEY_ALT_X {
        if let Some(proxy) = EVENT_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ToggleWindow);
        }
        return 0;
    }

    if msg == WM_KEYDOWN {
        let vk = wparam as u32;
        if ctrl_only() {
            if sidebar::reset_sheets_zoom(vk) { return 0; }
            let app = AppId::from_vk(vk);
            if let Some(target) = app {
                request_tab_switch(target);
                return 0;
            }
        } else if vk == VK_F5 as u32 {
            if let Some(proxy) = EVENT_PROXY.get() {
                let _ = proxy.send_event(UserEvent::ReloadActiveTab);
                return 0;
            }
        }
    }

    let wake_msg = WM_WAKE_INSTANCE.load(Ordering::Relaxed);
    if wake_msg != 0 && msg == wake_msg {
        if let Some(proxy) = EVENT_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ShowWindow);
        }
        return 0;
    }

    let taskbar_msg = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        setup_tray_icon(
            hwnd,
            TRAY_UID,
            WM_TRAYICON,
            "Social Lite • 10 ứng dụng • Alt + X",
        );
        return 0;
    }

    if msg == WM_TRAYICON {
        let event_code = (lparam as u32) & 0xFFFF;
        if event_code == WM_LBUTTONUP {
            if let Some(proxy) = EVENT_PROXY.get() {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            return 0;
        } else if event_code == WM_RBUTTONUP {
            show_tray_context_menu(hwnd);
            return 0;
        }
    }

    let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
    if orig != 0 {
        let proc_fn: WNDPROC = std::mem::transmute(orig);
        return CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam);
    }
    0
}

fn pause_tab_media(wv: &WebView) {
    let _ = wv.evaluate_script("window.__slPauseAllMedia && window.__slPauseAllMedia();");
}

fn hide_window_gracefully(window: &Window, state: &mut HubState) {
    if state.fullscreen {
        state.fullscreen = false;
        window.set_fullscreen(None);
    }
    window.set_visible(false);
    IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);

    for app in AppId::ALL.into_iter().filter(|&app| pause_on_leave(app)) {
        if let Some(wv) = &state.tabs[app.index()].webview {
            pause_tab_media(wv);
        }
    }

    if let Some(active_app) = state.active {
        state.tabs[active_app.index()].last_inactive_at = Some(Instant::now());
    }

    for tab in &mut state.tabs {
        if let Some(ref wv) = tab.webview {
            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
        }
    }

    if !state.any_playing_audio() {
        std::thread::spawn(trim_all_processes_memory);
    }
}

fn show_window_gracefully(
    window: &Window,
    hwnd: HWND,
    state: &mut HubState,
    chrome: &NativeChrome,
) {
    let was_hidden = !IS_WINDOW_VISIBLE.load(Ordering::Relaxed);
    let was_minimized = window.is_minimized() || unsafe { IsIconic(hwnd) != 0 };

    if let Some(active_app) = state.active {
        let active_idx = active_app.index();
        state.tabs[active_idx].last_inactive_at = None;
        if let Some(ref wv) = state.tabs[active_idx].webview {
            webview_com::resume(wv);
            state.tabs[active_idx].suspended = false;
            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
        }
    }

    if was_hidden {
        window.set_visible(true);
    }
    if was_minimized {
        window.set_minimized(false);
    }
    window.set_focus();
    IS_WINDOW_VISIBLE.store(true, Ordering::Relaxed);
    unsafe {
        if was_minimized {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
    state.apply_layout(window, hwnd, chrome);
    if was_hidden || was_minimized {
        chrome.trigger_unfold_replay();
    }
    if let Some(active_app) = state.active {
        if let Some(ref wv) = state.tabs[active_app.index()].webview {
            let _ = wv.focus();
        }
    } else if !chrome.welcome_hwnd.is_null() {
        unsafe {
            SetFocus(chrome.welcome_hwnd);
        }
    }
    state.sync_chrome(window, chrome);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let start_minimized = args.iter().any(|a| a.eq_ignore_ascii_case("--minimized"));
    let clean_safe_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-safe"));
    let clean_deep_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-deep"));
    let updated_to_tag = args
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("--updated-to"))
        .map(|w| w[1].clone());
    let is_restart_clean = clean_safe_mode || clean_deep_mode;
    let wait_for_previous = is_restart_clean || updated_to_tag.is_some();

    let wake_msg = unsafe { RegisterWindowMessageW(to_wide(WAKE_INSTANCE_MSG).as_ptr()) };
    WM_WAKE_INSTANCE.store(wake_msg, Ordering::Relaxed);

    let taskbar_msg = unsafe { RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()) };
    WM_TASKBAR_CREATED.store(taskbar_msg, Ordering::Relaxed);

    let Some(instance_mutex) =
        acquire_single_instance_mutex(SINGLE_INSTANCE_MUTEX, wake_msg, wait_for_previous)
    else {
        return;
    };

    if wait_for_previous {
        std::thread::sleep(Duration::from_millis(500));
    }

    updater::cleanup_old_update_files();

    // Isolated UserData directory so Social Lite never collides with Zalo Lite
    let mut user_data_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    user_data_dir.push("SocialLite");
    user_data_dir.push("UserData");
    let _ = fs::create_dir_all(&user_data_dir);
    let _ = USER_DATA_DIR.set(user_data_dir.clone());

    let cleanup_mode = if clean_deep_mode {
        CleanupMode::DeepClean
    } else if clean_safe_mode {
        CleanupMode::SafeClean
    } else {
        CleanupMode::StartupJunkOnly
    };
    let (freed_bytes, remaining_bytes) = cleanup_user_data(
        &user_data_dir,
        cleanup_mode,
        ALLOWED_ALL_IDB_DOMAINS,
        None, // WebView2 limits the HTTP cache. Profile size includes persistent chat data.
    );
    ensure_ntfs_compression_async(user_data_dir.clone(), is_restart_clean);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let _ = EVENT_PROXY.set(proxy.clone());

    let window = WindowBuilder::new()
        .with_title("Social Lite")
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(560.0, 520.0))
        .with_visible(!start_minimized)
        .build(&event_loop)
        .expect("Failed to create window");

    let hwnd = window.hwnd() as HWND;
    MAIN_HWND.store(hwnd as isize, Ordering::Relaxed);
    IS_WINDOW_VISIBLE.store(!start_minimized, Ordering::Relaxed);

    unsafe {
        let hicon = load_app_icon();
        if !hicon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, hicon as LPARAM);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, hicon as LPARAM);
        }
    }

    // Native Win32 + GDI+ Sidebar & Welcome Launcher:
    // ZERO WebView2 processes at startup! Only 1 process (social-lite.exe ~5-8 MB) until user clicks an app.
    let chrome = NativeChrome::create(hwnd, proxy.clone());
    let mut web_context: Option<WebContext> = None;
    let browser_args = shared_browser_args();
    let mut state = HubState::new();
    let mut pending_zalo = None;

    let (_, total_mb) = get_total_ram_mb();
    state.last_ram_mb = total_mb;

    unsafe {
        let prev = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            subclass_wndproc as *const () as usize as isize,
        );
        ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        let _ = RegisterHotKey(hwnd, HOTKEY_ALT_X, MOD_ALT, 'X' as u32);
        setup_tray_icon(
            hwnd,
            TRAY_UID,
            WM_TRAYICON,
            "Social Lite • 10 ứng dụng • Alt + X",
        );
        if is_restart_clean {
            let freed_mb = (freed_bytes as f64) / (1024.0 * 1024.0);
            let remain_mb = (remaining_bytes as f64) / (1024.0 * 1024.0);
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Social Lite - Đã dọn dung lượng",
                &format!(
                    "Đã giải phóng {:.1} MB! Dữ liệu còn lại: {:.1} MB (đã bật nén NTFS).",
                    freed_mb, remain_mb
                ),
            );
        } else if updated_to_tag.is_some() {
            state.panel = Panel::Updated(updater::release_notes(include_str!("../../../RELEASE.md")));
        }
    }

    // Silent GitHub Release update checker (12s after startup, then every 6 hours)
    let update_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(12));
        loop {
            if update_proxy.send_event(UserEvent::AutoCheck).is_err() { break; }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });

    // Periodic 15-second maintenance ticker for Smart Auto-Sleep (2m), Auto-Unload (5m), RAM pill & hidden trim
    let maint_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        loop {
            let _ = maint_proxy.send_event(UserEvent::MaintenanceTick);
            std::thread::sleep(Duration::from_secs(15));
        }
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                state.apply_layout(&window, hwnd, &chrome);
                state.sync_chrome(&window, &chrome);
                if start_minimized {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    hide_window_gracefully(&window, &mut state);
                } else {
                    chrome.trigger_unfold_replay();
                    if !chrome.welcome_hwnd.is_null() {
                        unsafe {
                            SetFocus(chrome.welcome_hwnd);
                        }
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                // Skip layout when minimized (0x0 client rect) so child windows/WebViews are never resized to 0x0.
                if size.width > 0 && size.height > 0 && !window.is_minimized() {
                    state.apply_layout(&window, hwnd, &chrome);
                    state.sync_chrome(&window, &chrome);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if !window.is_minimized() {
                    state.apply_layout(&window, hwnd, &chrome);
                    state.sync_chrome(&window, &chrome);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                hide_window_gracefully(&window, &mut state);
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::ToggleWindow => {
                    if IS_WINDOW_VISIBLE.load(Ordering::Relaxed) && !window.is_minimized() {
                        hide_window_gracefully(&window, &mut state);
                    } else {
                        show_window_gracefully(&window, hwnd, &mut state, &chrome);
                    }
                }
                UserEvent::ShowWindow => {
                    show_window_gracefully(&window, hwnd, &mut state, &chrome);
                }
                UserEvent::ResetSheetsZoom => {
                    if state.active == Some(AppId::Sheets) {
                        if let Some(wv) = &state.tabs[AppId::Sheets.index()].webview {
                            let _ = wv.zoom(1.0);
                            let _ = wv.focus();
                        }
                    }
                }
                UserEvent::ZaloReady(gen, ready) => {
                    let tab = &mut state.tabs[AppId::Zalo.index()];
                    if tab.generation == gen && tab.webview.is_some() {
                        tab.group.ready = ready;
                        tab.open_pending_group(hwnd);
                    }
                }
                UserEvent::ZaloGroupUnavailable(gen) => {
                    if state.tabs[AppId::Zalo.index()].generation == gen {
                        show_group_error(hwnd);
                    }
                }
                UserEvent::SheetsOpenZalo(gen, url) => {
                    let sheets = &state.tabs[AppId::Sheets.index()];
                    if sheets.generation == gen && sheets.webview.is_some() {
                        pending_zalo = Some(url);
                        request_tab_switch(AppId::Zalo);
                    }
                }
                UserEvent::SwitchTab(target) => {
                    if IS_SPAWNING_WEBVIEW.load(Ordering::SeqCst) {
                        PENDING_TAB_SWITCH.store(target.index() as u8, Ordering::SeqCst);
                        return;
                    }

                    if state.fullscreen && state.active != Some(target) {
                        state.fullscreen = false;
                        window.set_fullscreen(None);
                    }

                    if let Some(prev) = state.active {
                        if prev != target {
                            let prev_tab = &mut state.tabs[prev.index()];
                            if let Some(ref prev_wv) = prev_tab.webview {
                                if pause_on_leave(prev) {
                                    pause_tab_media(prev_wv);
                                }
                                let _ = prev_wv.set_visible(false);
                                let _ = prev_wv.set_memory_usage_level(MemoryUsageLevel::Low);
                            }
                            prev_tab.last_inactive_at = Some(Instant::now());
                        }
                    }

                    let idx = target.index();
                    let mut destination = match pending_zalo.take().filter(|_| target == AppId::Zalo) {
                        Some(ZaloTarget::Group(code)) => {
                            state.tabs[idx].group.pending = Some(code);
                            None
                        }
                        Some(ZaloTarget::Web(url)) => {
                            state.tabs[idx].group.pending = None;
                            Some(url)
                        }
                        None => None,
                    };
                    let mut spawned_ok = state.tabs[idx].webview.is_some();
                    if !spawned_ok {
                        let next_gen = state.tabs[idx].generation.wrapping_add(1);
                        state.tabs[idx].generation = next_gen;
                        let target_url = destination.take()
                            .or_else(|| state.tabs[idx].last_url.clone())
                            .or_else(|| {
                                if target != AppId::Sheets { return None; }
                                let exe = env::current_exe().ok();
                                sheets::start_url(&user_data_dir, exe.as_deref().and_then(|p| p.parent()))
                            })
                            .unwrap_or_else(|| target.url().to_string());

                        IS_SPAWNING_WEBVIEW.store(true, Ordering::SeqCst);
                        let ctx = web_context
                            .get_or_insert_with(|| WebContext::new(Some(user_data_dir.clone())));
                        let spawn_res = spawn_app_webview(
                            &window,
                            hwnd,
                            ctx,
                            &browser_args,
                            target,
                            &target_url,
                            next_gen,
                            proxy.clone(),
                            true,
                        );
                        IS_SPAWNING_WEBVIEW.store(false, Ordering::SeqCst);

                        match spawn_res {
                            Ok(wv) => {
                                state.tabs[idx].webview = Some(wv);
                                state.tabs[idx].suspended = false;
                                state.tabs[idx].last_url = None;
                                spawned_ok = true;
                            }
                            Err(err) => {
                                state.tabs[idx].group.pending = None;
                                show_webview2_missing_dialog(APP_NAME, &err);
                            }
                        }
                    }

                    if spawned_ok {
                        chrome.ensure_drawer_open();
                        state.active = Some(target);
                        state.tabs[idx].last_inactive_at = None;
                        if let Some(ref wv) = state.tabs[idx].webview {
                            webview_com::resume(wv);
                            state.tabs[idx].suspended = false;
                            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                            if let Some(url) = destination {
                                if wv.load_url(&url).is_err() { show_group_error(hwnd); }
                            }
                        }
                        if target == AppId::Zalo {
                            state.tabs[idx].open_pending_group(hwnd);
                        }
                    }

                    state.apply_layout(&window, hwnd, &chrome);
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let _ = wv.focus();
                        }
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);

                    // Flush any rapid tab click queued while WebView2 was initializing
                    let pending = PENDING_TAB_SWITCH.swap(u8::MAX, Ordering::SeqCst);
                    if pending != u8::MAX {
                        if let Some(next_app) = AppId::ALL.get(pending as usize).copied() {
                            if state.active != Some(next_app) || pending_zalo.is_some() {
                                let _ = proxy.send_event(UserEvent::SwitchTab(next_app));
                            }
                        }
                    }
                }
                UserEvent::UnloadTab(target) => {
                    if !confirm_work(hwnd, &state, Some(target)) { return; }
                    let idx = target.index();
                    if state.tabs[idx].webview.is_none() {
                        return;
                    }

                    if state.fullscreen && state.active == Some(target) {
                        state.fullscreen = false;
                        window.set_fullscreen(None);
                    }

                    // Drop the target tab cleanly to 0 MB (explicit manual close resets to homepage)
                    state.tabs[idx].drop_webview(target, false);

                    if state.active == Some(target) {
                        // Switch to another ALREADY loaded tab if any exists; otherwise return cleanly
                        // to the 0 MB Welcome Launcher instead of forcibly spawning Zalo/Messenger!
                        let fallback = AppId::ALL
                            .into_iter()
                            .find(|&a| a != target && state.tabs[a.index()].webview.is_some());
                        state.active = fallback;
                        if let Some(next_app) = fallback {
                            let next_idx = next_app.index();
                            state.tabs[next_idx].last_inactive_at = None;
                            if let Some(ref wv) = state.tabs[next_idx].webview {
                                webview_com::resume(wv);
                                state.tabs[next_idx].suspended = false;
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                            }
                        }
                    }

                    state.apply_layout(&window, hwnd, &chrome);
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let _ = wv.focus();
                        }
                    } else if !chrome.welcome_hwnd.is_null() {
                        unsafe {
                            SetFocus(chrome.welcome_hwnd);
                        }
                    }

                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);
                }
                UserEvent::UnloadAllInactive => {
                    let mut unloaded = Vec::new();
                    for app in AppId::ALL {
                        if state.active == Some(app) && IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                            continue;
                        }
                        let tab = &mut state.tabs[app.index()];
                        if let Some(ref wv) = tab.webview {
                            // Protect drafts and playing media in bulk actions.
                            if app.keep_work_open(tab.threads_read_only) || (app.background_player() && webview_com::is_playing_audio(wv)) {
                                continue;
                            }
                            tab.drop_webview(app, true);
                            unloaded.push(app.name());
                            if state.active == Some(app) {
                                state.active = None;
                            }
                        }
                    }
                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.apply_layout(&window, hwnd, &chrome);
                    state.sync_chrome(&window, &chrome);

                    let detail = if unloaded.is_empty() {
                        format!(
                            "Không có tab ẩn nào cần đóng! Tổng RAM: {:.1} MB.",
                            total_mb
                        )
                    } else {
                        format!(
                            "Đã đóng hoàn toàn {} về 0 MB (Tổng RAM: {:.1} MB).",
                            unloaded.join(", "),
                            total_mb
                        )
                    };
                    unsafe {
                        show_tray_balloon(hwnd, TRAY_UID, "Social Lite - Đóng tab ẩn", &detail);
                    }
                }
                UserEvent::ReloadActiveTab => {
                    if state.active.is_none() || !confirm_work(hwnd, &state, state.active) { return; }
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            webview_com::resume(wv);
                            state.tabs[active_app.index()].suspended = false;
                            if active_app == AppId::Sheets && webview_com::current_url(wv)
                                .is_some_and(|url| active_app.is_restorable_url(&url)) {
                                webview_com::reload_fresh(wv);
                            } else {
                                let _ = wv.evaluate_script("window.location.reload();");
                            }
                        }
                    }
                }
                UserEvent::ToggleActiveMute => {
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let player_muted = state.tabs[active_app.index()].player_muted;
                            let currently_muted = player_muted || webview_com::is_muted(wv);
                            webview_com::set_muted(wv, !currently_muted);
                            if active_app == AppId::Spotify && player_muted {
                                let _ = wv.evaluate_script("window.__slSpotifyUnmute?.()");
                            }
                            state.sync_chrome(&window, &chrome);
                        }
                    }
                }
                UserEvent::ToggleGlobalMute => {
                    let next = !GLOBAL_MUTED.load(Ordering::Relaxed);
                    GLOBAL_MUTED.store(next, Ordering::Relaxed);
                    for tab in &state.tabs {
                        if let Some(ref wv) = tab.webview {
                            webview_com::set_muted(wv, next);
                        }
                    }
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Âm thanh",
                            if next {
                                "Đã tắt tiếng toàn bộ các tab."
                            } else {
                                "Đã bật lại âm thanh."
                            },
                        );
                    }
                }
                UserEvent::ToggleAdBlock => {
                    let enabled = adblock::toggle_adblock();
                    for tab in &state.tabs {
                        if let Some(ref wv) = tab.webview {
                            webview_com::sync_adblock_js(wv, enabled);
                        }
                    }
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Chặn quảng cáo",
                            if enabled {
                                "Đã bật bộ lọc mạng của Social Lite."
                            } else {
                                "Đã TẮT tạm thời chặn quảng cáo (tải lại tab nếu cần)."
                            },
                        );
                    }
                }
                UserEvent::ToggleBackgroundAudio(app) => {
                    let was_enabled = BACKGROUND_AUDIO[app.index()].fetch_xor(true, Ordering::Relaxed);
                    if was_enabled && (state.active != Some(app) || !IS_WINDOW_VISIBLE.load(Ordering::Relaxed)) {
                        if let Some(wv) = &state.tabs[app.index()].webview { pause_tab_media(wv); }
                    }
                }
                UserEvent::OpenInBrowser => {
                    if let Some(app) = state.active {
                        let current = state.tabs[app.index()].webview.as_ref()
                            .and_then(webview_com::current_url).filter(|url| app.is_restorable_url(url));
                        open_in_default_browser(current.as_deref().unwrap_or(app.url()));
                    }
                }
                UserEvent::SheetsNavigate(gen, url) => {
                    let tab = &state.tabs[AppId::Sheets.index()];
                    if tab.generation == gen {
                        if let Some(wv) = &tab.webview {
                            webview_com::resume(wv);
                            if wv.load_url(&url).is_err() {
                                unsafe {
                                    show_tray_balloon(hwnd, TRAY_UID, "Google Sheets",
                                        "Không thể chuyển tài khoản. Hãy thử chọn lại tài khoản.");
                                }
                            }
                        }
                    }
                }
                UserEvent::SheetsLoaded(gen, slot) => {
                    let tab = &state.tabs[AppId::Sheets.index()];
                    if tab.generation == gen && tab.webview.is_some()
                        && sheets::remember(&user_data_dir, slot).is_err() {
                        unsafe {
                            show_tray_balloon(hwnd, TRAY_UID, "Google Sheets",
                                "Không thể lưu lựa chọn tài khoản cho lần mở sau.");
                        }
                    }
                }
                UserEvent::ThreadsReading(gen, reading) => {
                    let tab = &mut state.tabs[AppId::Threads.index()];
                    if tab.generation == gen && tab.webview.is_some() {
                        tab.threads_read_only = reading;
                    }
                }
                UserEvent::SleepInactiveTabs => {
                    let mut slept = Vec::new();
                    for app in AppId::ALL {
                        if state.active == Some(app) {
                            continue;
                        }
                        let tab = &mut state.tabs[app.index()];
                        let gen = tab.generation;
                        if let Some(ref wv) = tab.webview {
                            if app.keep_work_open(tab.threads_read_only) || (app.background_player() && webview_com::is_playing_audio(wv)) {
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                continue;
                            }
                            if !tab.suspended && !webview_com::is_suspended(wv) {
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, gen, proxy.clone());
                                slept.push(app.name());
                            }
                        }
                    }
                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);
                    let detail = if slept.is_empty() {
                        format!(
                            "Đã dọn RAM ngay! Tổng RAM hiện tại: {:.1} MB.",
                            total_mb
                        )
                    } else {
                        format!(
                            "Đã đưa {} vào chế độ ngủ & dọn RAM (Tổng: {:.1} MB).",
                            slept.join(", "),
                            total_mb
                        )
                    };
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Ngủ tab tiết kiệm RAM",
                            &detail,
                        );
                    }
                }
                UserEvent::TrimRamNow => {
                    trim_all_processes_memory();
                    let (self_mb, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Đã dọn RAM",
                            &format!(
                                "RAM tiến trình Rust: {:.1} MB | Tổng cộng: {:.1} MB",
                                self_mb, total_mb
                            ),
                        );
                    }
                }
                UserEvent::CleanDiskStorage => {
                    if matches!(state.panel, Panel::Downloading(_)) { return; }
                    if !confirm_work(hwnd, &state, None) { return; }
                    if let Ok(exe) = env::current_exe() {
                        if Command::new(exe).arg("--clean-safe").spawn().is_err() { return; }
                        unsafe {
                            let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_X);
                            remove_tray_icon(hwnd, TRAY_UID);
                            if !instance_mutex.is_null() {
                                CloseHandle(instance_mutex);
                            }
                        }
                        *control_flow = ControlFlow::Exit;
                    }
                }
                event @ (UserEvent::CheckForUpdates | UserEvent::AutoCheck) => {
                    let manual = matches!(event, UserEvent::CheckForUpdates);
                    if manual {
                        if state.fullscreen {
                            state.fullscreen = false;
                            window.set_fullscreen(None);
                        }
                        if !IS_WINDOW_VISIBLE.load(Ordering::Relaxed) || window.is_minimized() {
                            show_window_gracefully(&window, hwnd, &mut state, &chrome);
                        }
                    }
                    if matches!(state.panel, Panel::Downloading(_)) { return; }
                    if manual {
                        state.panel = Panel::Checking;
                        state.apply_layout(&window, hwnd, &chrome);
                    } else if !matches!(state.panel, Panel::Hidden | Panel::Current | Panel::Updated(_)) {
                        return;
                    }
                    if state.checking { return; }
                    state.checking = true;
                    let check_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        let result = updater::check_latest_release(&UPDATE_CONFIG);
                        let _ = check_proxy.send_event(UserEvent::UpdateChecked(result));
                    });
                }
                UserEvent::UpdateChecked(result) => {
                    if let Ok(latest) = &result {
                        if let Ok(mut cache) = LATEST_UPDATE.lock() {
                            *cache = latest.clone();
                        }
                    }
                    let previous = state.panel.clone();
                    state.finish_check(result);
                    if state.panel != previous {
                        state.apply_layout(&window, hwnd, &chrome);
                    }
                }
                UserEvent::DismissUpdate => {
                    state.dismiss_update();
                    state.apply_layout(&window, hwnd, &chrome);
                    if let Some(wv) = state.active.and_then(|app| state.tabs[app.index()].webview.as_ref()) {
                        let _ = wv.focus();
                    }
                }
                UserEvent::InstallUpdate(tag) => {
                    let Panel::Offer(info) = &state.panel else { return };
                    if tag != info.tag { return; }
                    let info = info.clone();
                    state.panel = Panel::Downloading(info.clone());
                    state.apply_layout(&window, hwnd, &chrome);
                    let dl_proxy = proxy.clone();
                    std::thread::spawn(move || {
                        let result = updater::download_update(&UPDATE_CONFIG, &info);
                        let _ = dl_proxy.send_event(UserEvent::DownloadFinished(result));
                    });
                }
                UserEvent::DownloadFinished(result) => {
                    let Panel::Downloading(info) = state.panel.clone() else { return };
                    match result {
                        Err(error) => state.panel = Panel::Failed(error),
                        Ok(_) if !confirm_work(hwnd, &state, None) => state.panel = Panel::Offer(info),
                        Ok(bytes) => match updater::install_update(&info, &bytes) {
                            Ok(()) => {
                                IS_UPDATING.store(true, Ordering::Relaxed);
                                let _ = proxy.send_event(UserEvent::ExitApp);
                                return;
                            }
                            Err(error) => state.panel = Panel::Failed(error),
                        },
                    }
                    state.apply_layout(&window, hwnd, &chrome);
                }
                UserEvent::ToggleStartup => {
                    let enabled = toggle_startup(STARTUP_REG_NAME, None);
                    unsafe {
                        if enabled {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite (Rust)",
                                "Đã bật tự khởi động cùng Windows (chạy ẩn dưới khay hệ thống).",
                            );
                        } else {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite (Rust)",
                                "Đã tắt tự khởi động cùng Windows.",
                            );
                        }
                    }
                }
                UserEvent::MaintenanceTick => {
                    let now = Instant::now();
                    let window_visible = IS_WINDOW_VISIBLE.load(Ordering::Relaxed);
                    let mut any_auto_unloaded = false;

                    for app in AppId::ALL {
                        if state.active == Some(app) && window_visible {
                            continue;
                        }
                        let sleep_secs = app.auto_sleep_after_secs();
                        let unload_secs = app.auto_unload_after_secs();
                        if sleep_secs.is_none() && unload_secs.is_none() {
                            continue;
                        }

                        let tab = &mut state.tabs[app.index()];
                        let Some(ref wv) = tab.webview else {
                            continue;
                        };

                        if app.keep_work_open(tab.threads_read_only) { continue; }
                        // Reset the idle timer while audio is playing.
                        let playing = webview_com::is_playing_audio(wv);
                        tab.playing_audio = playing;
                        if playing {
                            tab.last_inactive_at = Some(now);
                            continue;
                        }

                        let Some(since) = tab.last_inactive_at else {
                            tab.last_inactive_at = Some(now);
                            continue;
                        };
                        let elapsed = now.duration_since(since).as_secs();

                        if let Some(u_secs) = unload_secs {
                            if elapsed >= u_secs {
                                tab.drop_webview(app, true);
                                if state.active == Some(app) {
                                    state.active = None;
                                }
                                any_auto_unloaded = true;
                                continue;
                            }
                        }

                        if let Some(s_secs) = sleep_secs {
                            if !tab.suspended && elapsed >= s_secs {
                                let gen = tab.generation;
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, gen, proxy.clone());
                            }
                        }
                    }

                    if any_auto_unloaded {
                        if !state.any_playing_audio() {
                            std::thread::spawn(trim_all_processes_memory);
                        }
                        state.apply_layout(&window, hwnd, &chrome);
                    }

                    if window_visible && !window.is_minimized() {
                        let (_, total_mb) = get_total_ram_mb();
                        state.last_ram_mb = total_mb;
                        state.sync_chrome(&window, &chrome);
                    } else if !state.any_playing_audio() {
                        std::thread::spawn(trim_all_processes_memory);
                    }
                }
                UserEvent::UnreadChanged(app, gen, unread) => {
                    if state.tabs[app.index()].set_unread(gen, unread) {
                        state.sync_chrome(&window, &chrome);
                    }
                }
                UserEvent::SpotifyMuted(gen, muted) => {
                    let tab = &mut state.tabs[AppId::Spotify.index()];
                    if tab.generation == gen && tab.webview.is_some() && tab.player_muted != muted {
                        tab.player_muted = muted;
                        state.sync_chrome(&window, &chrome);
                    }
                }
                UserEvent::AudioStateChanged(app, gen, is_playing) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    tab.playing_audio = is_playing;
                    if state.active != Some(app) || !IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                        if is_playing && pause_on_leave(app) {
                            if let Some(wv) = &tab.webview { pause_tab_media(wv); }
                        }
                        tab.last_inactive_at = Some(Instant::now());
                    }
                    state.sync_chrome(&window, &chrome);
                }
                UserEvent::FullscreenChanged(app, gen, is_fs) => {
                    let tab = &state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    if state.active == Some(app) {
                        state.fullscreen = is_fs;
                        if is_fs {
                            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                        } else {
                            window.set_fullscreen(None);
                        }
                        state.apply_layout(&window, hwnd, &chrome);
                    }
                }
                UserEvent::TabSuspended(app, gen, ok) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    if ok
                        && (state.active != Some(app)
                            || !IS_WINDOW_VISIBLE.load(Ordering::Relaxed))
                    {
                        tab.suspended = true;
                        state.sync_chrome(&window, &chrome);
                    }
                }
                UserEvent::ExitApp => {
                    if !IS_UPDATING.load(Ordering::Relaxed) && !confirm_work(hwnd, &state, None) { return; }
                    unsafe {
                        let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_X);
                        remove_tray_icon(hwnd, TRAY_UID);
                        if !instance_mutex.is_null() {
                            CloseHandle(instance_mutex);
                        }
                    }
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
fn sample_update() -> ReleaseInfo {
    updater::parse_release_json(r#"{
        "tag_name": "v2.1.0",
        "body": "- Cập nhật ngay trong ứng dụng.\n- Hiện số chưa đọc trên biểu tượng từng ứng dụng.",
        "assets": [{
            "name": "social-lite.exe",
            "browser_download_url": "https://github.com/MinhPhatVilla/Social_lite/releases/download/v2.1.0/social-lite.exe",
            "size": 1000000,
            "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        }]
    }"#, UPDATE_CONFIG.asset_name).unwrap().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_waits_for_login_and_is_consumed_once() {
        let mut tab = TabState::new();
        tab.group.pending = Some("First".into());
        assert_eq!(tab.group.take_ready(), None);
        tab.group.pending = Some("Second".into());
        tab.group.ready = true;
        assert_eq!(tab.group.take_ready().as_deref(), Some("Second"));
        assert_eq!(tab.group.take_ready(), None);
        tab.group.pending = Some("Third".into());
        tab.drop_webview(AppId::Zalo, false);
        assert!(!tab.group.ready);
        assert_eq!(tab.group.pending, None);
    }

    #[test]
    fn custom_browser_args_allow_media_playback() {
        let args = shared_browser_args();
        let flags: Vec<_> = args.split_whitespace().collect();
        assert!(flags.contains(&"--autoplay-policy=no-user-gesture-required"));
        assert!(!flags.contains(&"--disable-component-update"));
        assert!(!flags.contains(&"--mute-audio"));
    }

    #[test]
    fn dismiss_is_per_version_and_manual_check_can_reopen() {
        let mut state = HubState::new();
        let info = sample_update();
        state.finish_check(Err("offline".into()));
        assert_eq!(state.panel, Panel::Hidden);
        state.finish_check(Ok(Some(info.clone())));
        assert_eq!(state.panel, Panel::Offer(info.clone()));
        state.dismiss_update();
        state.finish_check(Ok(Some(info.clone())));
        assert_eq!(state.panel, Panel::Hidden);
        state.panel = Panel::Checking;
        state.finish_check(Ok(Some(info.clone())));
        assert_eq!(state.panel, Panel::Offer(info.clone()));
        state.dismiss_update();
        let mut newer = info;
        newer.tag = "v2.1.1".into();
        state.finish_check(Ok(Some(newer.clone())));
        assert_eq!(state.panel, Panel::Offer(newer));
        state.panel = Panel::Checking;
        state.finish_check(Err("offline".into()));
        assert_eq!(state.panel, Panel::Failed("offline".into()));
        state.panel = Panel::Checking;
        state.finish_check(Ok(None));
        assert_eq!(state.panel, Panel::Current);
    }

    #[test]
    fn spotify_and_youtube_background_preferences_are_independent() {
        let spotify = &BACKGROUND_AUDIO[AppId::Spotify.index()];
        spotify.store(false, Ordering::Relaxed);
        assert!(pause_on_leave(AppId::Spotify));
        assert!(!pause_on_leave(AppId::YouTube));
        spotify.store(true, Ordering::Relaxed);
        assert!(!pause_on_leave(AppId::Spotify));
        assert!(pause_on_leave(AppId::TikTok));
        assert!(pause_on_leave(AppId::Threads));
    }

    #[test]
    fn no_webviews_until_first_selection() {
        let state = HubState::new();
        assert!(state.active.is_none());
        assert_eq!(state.tabs.len(), 10);
        assert!(state.tabs.iter().all(|tab| tab.webview.is_none()));
        assert!(state.tabs.iter().all(|tab| !tab.threads_read_only));
    }

    #[test]
    fn closed_tabs_cannot_receive_queued_notifications() {
        let mut tab = TabState::new();
        assert!(!tab.set_unread(0, 1));
        tab.unread = 3;
        tab.drop_webview(AppId::Zalo, false);
        assert_eq!(tab.unread, 0);
        assert!(!tab.set_unread(0, 4));
        assert_eq!(tab.displayed_unread(), 0);
        assert!(shared_browser_args().contains("--disable-notifications"));
    }

    #[test]
    fn test_compute_sidebar_width_never_panics_when_minimized() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for w in [0, 1, 2, 10, 43, 44, 87, 88, 560, 1280] {
                let sw = compute_sidebar_width(w, scale);
                assert!(
                    sw >= 1,
                    "sidebar width must be positive for w={w}, scale={scale}"
                );
                assert!(
                    sw <= (w / 2).max(1),
                    "sidebar width {sw} exceeded half width for w={w}, scale={scale}"
                );
            }
        }
    }
}
