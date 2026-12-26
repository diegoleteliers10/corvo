//! OS integration boundary. All `#[cfg(target_os = ...)]` in the
//! workspace lives under this crate. Commands call these traits, never
//! raw OS APIs.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

pub mod diagnostics;
pub mod hotkey;
pub mod ipc;
pub mod permissions;
pub mod updates;
pub use hotkey::HotkeyIntent;
pub use permissions::PermissionKind;
pub use updates::{
    cached_update_archive, check_for_updates, cleanup_old_installations, clear_pending_release,
    dismiss_version, download_and_verify, install_and_restart, is_version_dismissed,
    load_pending_release, save_pending_release, take_install_error, UpdateChannel, UpdateError,
    UpdateRelease,
};

mod processes;
pub use processes::{
    listening_port_snapshot, process_snapshot, terminate_process, ListeningPortSnapshot,
    ProcessIdentity, ProcessSnapshot, TerminationMode,
};

#[cfg(target_os = "macos")]
mod app_uninstall;
/// Chrome DevTools Protocol client; compiled everywhere so its parsing
/// tests run on every OS, but only wired on Windows and Linux.
pub mod cdp;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
// Disabled: Windows only.
// #[cfg(target_os = "windows")]
// mod windows;

/// One window the user can switch to. `PlatformOps::list_windows`
/// returns them front window first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowHandle {
    /// The OS window id: a CGWindowID, an HWND, or an X11 window id.
    pub id: u64,
    /// The process that owns the window, when the OS reports it.
    pub pid: Option<u32>,
    /// The display name of the owning application.
    pub app_name: Option<String>,
    /// The window title. `None` when the OS withholds it: macOS gives
    /// window titles only to a process trusted for Accessibility.
    pub title: Option<String>,
    /// Whether the window is minimized.
    pub minimized: bool,
}

impl WindowHandle {
    /// The identity half of a handle, which is all `focus_window` reads.
    pub fn from_ref(window: corvo_core::WindowRef) -> Self {
        Self {
            id: window.id,
            pid: window.pid,
            app_name: None,
            title: None,
            minimized: false,
        }
    }
}

/// One installed application, as `app-launcher` sees it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: PathBuf,
    /// PNG extracted from the app's icon, ready to render. `None` when
    /// the OS keeps its icons in a format this platform cannot read.
    pub icon_png: Option<PathBuf>,
}

/// One app bundle or app-scoped data item that can move to the system Trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFileEntry {
    pub path: PathBuf,
    pub location: String,
    pub size_bytes: u64,
    pub is_application: bool,
    pub matched_by_name: bool,
}

/// Results from a bounded scan of common app-data locations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFileScan {
    pub files: Vec<AppFileEntry>,
    pub reached_scan_limit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformError {
    Unsupported(String),
    Os(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "unsupported: {what}"),
            Self::Os(msg) => write!(f, "os error: {msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}

pub type PlatformResult<T> = Result<T, PlatformError>;

/// Session and window control. One implementation per OS.
pub trait PlatformOps: Send + Sync {
    fn lock(&self) -> PlatformResult<()>;
    fn sleep(&self) -> PlatformResult<()>;
    fn shutdown(&self) -> PlatformResult<()>;
    /// The windows the user can switch to, front window first.
    /// Corvo's own windows are left out.
    fn list_windows(&self) -> PlatformResult<Vec<WindowHandle>>;
    /// Brings one window to the front and gives it the focus. A window
    /// that vanished since `list_windows` reports an error.
    fn focus_window(&self, handle: &WindowHandle) -> PlatformResult<()>;
    /// Installed applications for the launcher corpus.
    fn list_apps(&self) -> PlatformResult<Vec<AppEntry>>;
    /// Opens a file, directory, or application bundle with the OS default.
    fn open_path(&self, path: &std::path::Path) -> PlatformResult<()>;
    /// Writes text to the system clipboard, replacing its contents.
    fn copy_text(&self, text: &str) -> PlatformResult<()>;
}

/// Runs the process as an OS agent: no Dock icon on macOS, no taskbar
/// entry on Windows, no launcher entry on Linux. Call after the GPUI
/// platform is up, because GPUI sets the regular policy on macOS during
/// launch. Raycast runs the same way (SPEC §6).
pub fn run_as_agent() {
    #[cfg(target_os = "macos")]
    macos::run_as_agent();
}

/// Strips the show/hide animation from the launcher panel and gives it
/// the popup level. No-op where the platform draws no window animation.
pub fn make_panel_instant(_width: f64, _height: f64) {
    #[cfg(target_os = "macos")]
    macos::make_panel_instant(_width, _height);
}

/// Removes the native shadow from Corvo's temporary action toast on macOS.
pub fn remove_action_toast_shadow(_width: f64, _height: f64) {
    #[cfg(target_os = "macos")]
    macos::remove_action_toast_shadow(_width, _height);
}

/// Orders the launcher panel front and makes it key, synchronously.
/// No-op outside macOS.
pub fn order_panel_front(_width: f64, _height: f64) {
    #[cfg(target_os = "macos")]
    macos::order_panel_front(_width, _height);
}

/// Resizes the launcher panel to the specified dimensions keeping the top edge anchored.
pub fn resize_launcher_panel(_width: f64, _height: f64) -> bool {
    #[cfg(target_os = "macos")]
    return macos::resize_launcher_panel(_width, _height);
    #[cfg(not(target_os = "macos"))]
    return false;
}

pub fn forget_launcher_panel() {
    #[cfg(target_os = "macos")]
    macos::forget_launcher_panel();
}

/// Orders a window matching dimensions front and makes it key, synchronously.
/// No-op outside macOS.
pub fn order_window_front(_width: f64, _height: f64) {
    #[cfg(target_os = "macos")]
    macos::order_window_front(_width, _height);
}

/// The pid of the frontmost app, unless it is this process. No-op
/// outside macOS.
pub fn frontmost_app_pid() -> Option<i32> {
    #[cfg(target_os = "macos")]
    return macos::frontmost_app_pid();
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    return frontmost_app_info().map(|(pid, _)| pid);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

/// The pid and display name of the frontmost app, unless it is this process.
pub fn frontmost_app_info() -> Option<(i32, String)> {
    #[cfg(target_os = "macos")]
    return macos::frontmost_app_info();
    #[cfg(target_os = "windows")]
    return windows::frontmost_app_info();
    #[cfg(target_os = "linux")]
    return linux::frontmost_app_info();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

/// The pid and display name of the frontmost app, including this process.
///
/// Callers that must tell "Corvo is frontmost" from "the lookup failed"
/// use this instead of [`frontmost_app_info`], which reports both as `None`.
pub fn frontmost_app_identity() -> Option<(i32, String)> {
    #[cfg(target_os = "macos")]
    return macos::frontmost_app_identity();
    #[cfg(target_os = "windows")]
    return windows::frontmost_app_identity();
    #[cfg(target_os = "linux")]
    return linux::frontmost_app_identity();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

/// Whether the OS can name the app that owns the clipboard.
///
/// macOS and Windows always can. Linux can only on X11 with `xdotool`
/// installed; Wayland exposes no window-manager query, and X11 without
/// `xdotool` cannot answer either, so both report "unavailable".
pub fn clipboard_source_attribution_available() -> bool {
    #[cfg(target_os = "macos")]
    return true;
    #[cfg(target_os = "windows")]
    return true;
    #[cfg(target_os = "linux")]
    {
        let x11 =
            std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_none();
        if !x11 {
            return false;
        }
        let available = linux::xdotool_available();
        if !available {
            // One line in the diagnostic log, so a missing package is not
            // a silent loss of clipboard history.
            static REPORTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            REPORTED.get_or_init(|| {
                diagnostics::record_error("clipboard", "xdotool_missing_source_attribution");
            });
        }
        return available;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return false;
}

/// One definition of a word, as the system dictionary returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryDefinition {
    /// The part of speech, when the entry names one.
    pub part_of_speech: Option<String>,
    pub text: String,
}

/// Looks a word up in the system dictionaries.
///
/// macOS reads its local dictionaries. Windows and Linux have no system
/// dictionary API here, so they return `Unsupported`.
pub fn dictionary_definitions(word: &str) -> PlatformResult<Vec<DictionaryDefinition>> {
    #[cfg(target_os = "macos")]
    return macos::dictionary_definitions(word);
    #[cfg(target_os = "windows")]
    return windows::dictionary_definitions(word);
    #[cfg(target_os = "linux")]
    return linux::dictionary_definitions(word);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return Err(PlatformError::Unsupported(
        "the system dictionary is unavailable on this platform".into(),
    ));
}

/// Opens the macOS Dictionary app.
pub fn open_dictionary() -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::open_dictionary();
    #[cfg(target_os = "windows")]
    return windows::open_dictionary();
    #[cfg(target_os = "linux")]
    return linux::open_dictionary();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return Err(PlatformError::Unsupported(
        "the Dictionary app is macOS only".into(),
    ));
}

/// Reads the current string from the system clipboard.
pub fn read_clipboard_text() -> Option<String> {
    #[cfg(target_os = "macos")]
    return macos::read_clipboard_text();
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    return portable_clipboard(|clipboard| clipboard.get_text().ok()).flatten();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

/// Returns the current change count of the system clipboard.
pub fn clipboard_change_count() -> isize {
    #[cfg(target_os = "macos")]
    return macos::clipboard_change_count();
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetClipboardSequenceNumber() -> u32;
        }
        return unsafe { GetClipboardSequenceNumber() as isize };
    }
    #[cfg(target_os = "linux")]
    return portable_clipboard(|clipboard| {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        if let Ok(image) = clipboard.get_image() {
            1u8.hash(&mut hasher);
            image.width.hash(&mut hasher);
            image.height.hash(&mut hasher);
            image.bytes.hash(&mut hasher);
            return hasher.finish() as isize;
        }
        if let Ok(text) = clipboard.get_text() {
            2u8.hash(&mut hasher);
            text.hash(&mut hasher);
            return hasher.finish() as isize;
        }
        0
    })
    .unwrap_or(0);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return 0;
}

/// Checks whether the system clipboard contains concealed or sensitive data.
pub fn clipboard_is_concealed() -> bool {
    #[cfg(target_os = "macos")]
    return macos::clipboard_is_concealed();
    #[cfg(target_os = "windows")]
    return windows::clipboard_is_concealed();
    // Linux: arboard exposes no way to enumerate the selection's MIME
    // types, so `x-kde-passwordManagerHint` cannot be detected. Treated
    // as not concealed until format enumeration exists.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return false;
}

/// Hands activation to another app by pid. No-op outside macOS.
pub fn activate_app(_pid: i32) {
    #[cfg(target_os = "macos")]
    macos::activate_app(_pid);
    #[cfg(target_os = "windows")]
    let _ = windows::activate_app(_pid);
    #[cfg(target_os = "linux")]
    let _ = linux::activate_app(_pid);
}

/// The pid of the running app matching a name or path, if any.
pub fn running_app_pid(name_or_path: &str) -> Option<i32> {
    #[cfg(target_os = "macos")]
    return macos::running_app_pid(name_or_path);
    #[cfg(target_os = "windows")]
    return windows::running_app_pid(name_or_path);
    #[cfg(target_os = "linux")]
    return linux::running_app_pid(name_or_path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = name_or_path;
        None
    }
}

/// Hides a running app by pid.
pub fn hide_app(pid: i32) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::hide_app(pid);
    #[cfg(target_os = "windows")]
    return windows::hide_app(pid);
    #[cfg(target_os = "linux")]
    return linux::hide_app(pid);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = pid;
        Err(PlatformError::Unsupported(
            "hiding an app is not available on this platform".into(),
        ))
    }
}

/// Toggles an application: hides it when frontmost, activates it
/// when running, launches it when not. Application hotkeys use this.
pub fn toggle_app(name_or_path: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::toggle_app(name_or_path);
    #[cfg(target_os = "windows")]
    return windows::toggle_app(name_or_path);
    #[cfg(target_os = "linux")]
    return linux::toggle_app(name_or_path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = name_or_path;
        Err(PlatformError::Unsupported(
            "toggling an app is not available on this platform".into(),
        ))
    }
}

/// Reads image bytes (PNG) from the system clipboard.
pub fn read_clipboard_image() -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    return macos::read_clipboard_image();
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    return portable_clipboard(|clipboard| {
        use image::ImageEncoder;
        let image = clipboard.get_image().ok()?;
        let width = u32::try_from(image.width).ok()?;
        let height = u32::try_from(image.height).ok()?;
        let mut png_bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png_bytes)
            .write_image(
                image.bytes.as_ref(),
                width,
                height,
                image::ColorType::Rgba8.into(),
            )
            .ok()?;
        Some(png_bytes)
    })
    .flatten();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

/// Writes PNG image bytes to the system clipboard.
pub fn copy_image_to_pasteboard(_png_bytes: &[u8]) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::copy_image_to_pasteboard(_png_bytes);
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    return portable_clipboard(|clipboard| {
        let decoded = image::load_from_memory(_png_bytes)
            .map_err(|error| {
                PlatformError::Os(format!("could not decode clipboard image: {error}"))
            })?
            .to_rgba8();
        let (width, height) = decoded.dimensions();
        clipboard
            .set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: decoded.into_raw().into(),
            })
            .map_err(|error| PlatformError::Os(format!("could not write clipboard image: {error}")))
    })
    .unwrap_or_else(|| Err(PlatformError::Os("clipboard is unavailable".into())));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Err(PlatformError::Unsupported("image clipboard write".into()))
}

/// Parses width and height from PNG bytes.
pub fn parse_png_dimensions(_bytes: &[u8]) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    return macos::parse_png_dimensions(_bytes);
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    return image::load_from_memory_with_format(_bytes, image::ImageFormat::Png)
        .ok()
        .map(|image| (image.width(), image.height()));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return None;
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn portable_clipboard<R>(operation: impl FnOnce(&mut arboard::Clipboard) -> R) -> Option<R> {
    use std::sync::{Mutex, OnceLock};

    static CLIPBOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();
    let clipboard = CLIPBOARD.get_or_init(|| Mutex::new(None));
    let mut clipboard = clipboard.lock().ok()?;
    if clipboard.is_none() {
        *clipboard = arboard::Clipboard::new().ok();
    }
    Some(operation(clipboard.as_mut()?))
}

/// Automatically copies image, reactivates previous app, and synthesizes Cmd+V.
pub async fn auto_paste_image(_target_pid: i32, _png_bytes: &[u8]) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::auto_paste_image(_target_pid, _png_bytes).await;
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            copy_image_to_pasteboard(_png_bytes)?;
            return Err(PlatformError::Unsupported(
                "automatic paste is not available on this Wayland compositor. The image was copied to the clipboard".into(),
            ));
        }
        copy_image_to_pasteboard(_png_bytes)?;
        #[cfg(target_os = "windows")]
        windows::activate_app(_target_pid)?;
        #[cfg(target_os = "linux")]
        linux::activate_app(_target_pid)?;
        smol::Timer::after(std::time::Duration::from_millis(150)).await;
        #[cfg(target_os = "windows")]
        return windows::send_paste_keystroke();
        #[cfg(target_os = "linux")]
        return linux::send_paste_keystroke();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return Err(PlatformError::Unsupported("auto_paste_image".into()));
}

/// Automatically copies text, reactivates the previous app, and synthesizes Cmd+V.
pub async fn auto_paste(_target_pid: i32, text: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::auto_paste(_target_pid, text).await;
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            platform_ops().copy_text(text)?;
            return Err(PlatformError::Unsupported(
                "automatic paste is not available on this Wayland compositor. The text was copied to the clipboard".into(),
            ));
        }
        platform_ops().copy_text(text)?;
        #[cfg(target_os = "windows")]
        windows::activate_app(_target_pid)?;
        #[cfg(target_os = "linux")]
        linux::activate_app(_target_pid)?;
        smol::Timer::after(std::time::Duration::from_millis(150)).await;
        #[cfg(target_os = "windows")]
        return windows::send_paste_keystroke();
        #[cfg(target_os = "linux")]
        return linux::send_paste_keystroke();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Err(PlatformError::Unsupported("auto_paste".into()))
}

/// One pressable item of the frontmost app's menu bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub pid: i32,
    pub app_name: String,
    /// Title path from the menu bar item down to this item, for example
    /// `["File", "Export As", "PDF"]`.
    pub path: Vec<String>,
}

/// What the menu bar search can offer right now.
#[derive(Clone, Debug)]
pub enum MenuSnapshot {
    Items(Vec<MenuEntry>),
    AccessibilityNeeded,
    Unavailable(String),
}

/// Reads the menu bar of the frontmost app through Accessibility.
pub fn menu_bar_items() -> MenuSnapshot {
    #[cfg(target_os = "macos")]
    return macos::menu_bar_items();
    #[cfg(not(target_os = "macos"))]
    return MenuSnapshot::Unavailable(
        "menu bar search requires macOS Accessibility".into(),
    );
}

/// Presses one menu item by its title path. The caller must be on the
/// main thread on macOS.
pub fn perform_menu_item(pid: i32, path: &[String]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::perform_menu_item(pid, path);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, path);
        Err("menu bar search requires macOS Accessibility".into())
    }
}

/// Reveals a path in the platform's file manager.
pub fn reveal_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::reveal_in_file_manager(path);
    #[cfg(target_os = "windows")]
    return windows::reveal_in_file_manager(path);
    #[cfg(target_os = "linux")]
    return linux::reveal_in_file_manager(path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = path;
        Err("file manager reveal is not supported on this platform".into())
    }
}

/// Shows file properties or information in the platform's file manager.
pub fn show_file_info(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::show_file_info(path);
    #[cfg(target_os = "windows")]
    return windows::show_file_info(path);
    #[cfg(target_os = "linux")]
    return linux::show_file_info(path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = path;
        Err("file properties are not supported on this platform".into())
    }
}

/// Queries whether the process has macOS Accessibility permissions.
pub fn is_accessibility_trusted(_prompt: bool) -> bool {
    #[cfg(target_os = "macos")]
    return macos::is_accessibility_trusted(_prompt);
    #[cfg(not(target_os = "macos"))]
    true
}

/// Queries whether the process has macOS Full Disk Access permissions.
pub fn is_full_disk_access_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::fs::read_dir("/Library/Application Support/com.apple.TCC").is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    true
}

/// Queries whether the process has macOS Calendar permissions.
pub fn is_calendar_access_granted() -> bool {
    #[cfg(target_os = "macos")]
    return macos::is_calendar_access_granted();
    #[cfg(not(target_os = "macos"))]
    true
}

/// Requests full access to macOS Calendars.
pub fn request_calendar_access() {
    #[cfg(target_os = "macos")]
    macos::request_calendar_access();
}

/// Returns the display ID of the display containing the cursor, or primary display.
pub fn active_display_id() -> Option<u32> {
    #[cfg(target_os = "macos")]
    return macos::active_display_id();
    #[cfg(not(target_os = "macos"))]
    None
}

/// Lists installed applications within custom search scopes.
pub fn list_apps_in_scopes(_scopes: &[String]) -> PlatformResult<Vec<AppEntry>> {
    #[cfg(target_os = "macos")]
    return macos::list_apps_in_scopes(_scopes);
    #[cfg(not(target_os = "macos"))]
    platform_ops().list_apps()
}

#[cfg(target_os = "windows")]
pub fn hydrate_app_icons(apps: &mut [AppEntry]) {
    windows::hydrate_app_icons(apps);
}

#[cfg(target_os = "windows")]
pub fn hydrate_shortcut_icons(apps: &mut [AppEntry]) {
    windows::hydrate_shortcut_icons(apps);
}

#[cfg(target_os = "windows")]
pub fn hydrate_start_app_icons(apps: &mut [AppEntry]) {
    windows::hydrate_start_app_icons(apps);
}

#[cfg(target_os = "windows")]
pub fn append_start_apps(apps: &mut Vec<AppEntry>) {
    windows::append_start_apps(apps);
}

#[cfg(target_os = "windows")]
pub fn set_launcher_window_visible(handle: isize, visible: bool) {
    windows::set_launcher_window_visible(handle, visible);
}

/// Clips the launcher window to a rounded rectangle. Windows draws a square
/// client area for a borderless popup, so the corner pixels outside the
/// painted radius stay unpainted. `radius` is in device pixels.
#[cfg(target_os = "windows")]
pub fn set_launcher_window_region(handle: isize, radius: f32) {
    windows::set_launcher_window_region(handle, radius);
}

/// Finds an app bundle and data named with its bundle identifier.
pub fn associated_app_files(_app_path: &std::path::Path) -> PlatformResult<AppFileScan> {
    #[cfg(target_os = "macos")]
    return app_uninstall::associated_app_files(_app_path);
    #[cfg(target_os = "windows")]
    return windows::associated_app_files(_app_path);
    #[cfg(target_os = "linux")]
    return linux::associated_app_files(_app_path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Err(PlatformError::Unsupported(
        "app uninstall is not supported on this platform".into(),
    ))
}

/// Moves selected app files to the system Trash after a fresh safety check.
pub fn move_app_files_to_trash(
    _app_path: &std::path::Path,
    _paths: &[PathBuf],
) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return app_uninstall::move_app_files_to_trash(_app_path, _paths);
    #[cfg(target_os = "windows")]
    return windows::move_app_files_to_trash(_app_path, _paths);
    #[cfg(target_os = "linux")]
    return linux::move_app_files_to_trash(_app_path, _paths);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Err(PlatformError::Unsupported(
        "app uninstall is not supported on this platform".into(),
    ))
}

/// Whether this host can show the app uninstall action.
pub const fn supports_app_uninstall() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    ))
}

/// Returns true when Corvo can use a native package manager to remove this app.
pub fn supports_app_uninstall_path(path: &std::path::Path) -> bool {
    #[cfg(target_os = "macos")]
    return path.extension().is_some_and(|extension| extension == "app")
        && !path.starts_with("/System/");
    #[cfg(target_os = "windows")]
    return windows::supports_app_uninstall_path(path);
    #[cfg(target_os = "linux")]
    return linux::supports_app_uninstall_path(path);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = path;
        false
    }
}

/// Renders the app bundle's icon to a cached PNG.
pub fn extract_app_icon(_bundle: &std::path::Path) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    return macos::extract_app_icon(_bundle);
    #[cfg(not(target_os = "macos"))]
    return None;
}

/// Queries whether launch at login is currently enabled on the host platform.
pub fn is_launch_at_login_enabled() -> bool {
    #[cfg(target_os = "macos")]
    return macos::is_launch_at_login_enabled();
    #[cfg(target_os = "windows")]
    return windows::is_launch_at_login_enabled();
    #[cfg(target_os = "linux")]
    return linux::is_launch_at_login_enabled();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return false;
}

/// Enables or disables launch at login on the host platform.
/// Marks a clean exit so a Screen Recording relaunch watchdog stands down
/// instead of bringing Corvo back.
pub fn clear_screen_recording_relaunch_marker() {
    #[cfg(target_os = "macos")]
    macos::clear_screen_recording_relaunch_marker();
}

pub fn set_launch_at_login(enabled: bool) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::set_launch_at_login(enabled);
    #[cfg(target_os = "windows")]
    return windows::set_launch_at_login(enabled);
    #[cfg(target_os = "linux")]
    return linux::set_launch_at_login(enabled);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = enabled;
        Ok(())
    }
}

/// Performs a system operation through the platform's own API.
///
/// Returns a short detail line for the result toast. A platform with no
/// implementation reports `Unsupported` rather than doing nothing, so a
/// missing capability is visible instead of silent.
pub fn run_native_action(action: corvo_core::NativeAction) -> PlatformResult<String> {
    if matches!(action, corvo_core::NativeAction::OpenDictionary) {
        return open_dictionary().map(|()| "Dictionary".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use corvo_core::NativeAction as A;
        return match action {
            A::LockWorkstation => windows::lock_workstation().map(|()| String::new()),
            A::Suspend => windows::suspend().map(|()| String::new()),
            A::EmptyRecycleBin => windows::empty_recycle_bin().map(|()| String::new()),
            A::OpenRecycleBin => windows::open_recycle_bin().map(|()| String::new()),
            A::ShowDesktop => windows::show_desktop().map(|()| String::new()),
            A::QuitAllApplications => windows::quit_all_applications(),
            A::ToggleDarkMode => windows::toggle_dark_mode(),
            A::ToggleMute => windows::toggle_mute().map(|()| String::new()),
            A::MediaNextTrack => windows::media_next_track().map(|()| String::new()),
            A::MediaPreviousTrack => windows::media_previous_track().map(|()| String::new()),
            A::MediaPlayPause => windows::media_play_pause().map(|()| String::new()),
            A::EjectRemovableDisks => windows::eject_removable_disks(),
            A::OpenDictionary => windows::open_dictionary().map(|()| String::new()),
        };
    }
    #[cfg(not(target_os = "windows"))]
    {
        use corvo_core::NativeAction;

        // macOS and Linux express these actions as AppleScript or as
        // desktop-specific commands, which the command layer already
        // sends as a shell string.
        let _ = action;
        let _ = NativeAction::LockWorkstation;
        Err(PlatformError::Unsupported(
            "this action runs through the platform's own command on this system".into(),
        ))
    }
}

/// Runs a process until it exits and both output pipes close, or the deadline passes.
pub fn run_process_with_timeout(
    program: &str,
    args: &[String],
    timeout: std::time::Duration,
) -> std::io::Result<std::process::Output> {
    use std::process::{Command, Stdio};
    use std::sync::{atomic::AtomicBool, Arc};

    let deadline = std::time::Instant::now() + timeout;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    let cancelled = Arc::new(AtomicBool::new(false));
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("stdout pipe is missing"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("stderr pipe is missing"))?;
    let stdout_cancelled = Arc::clone(&cancelled);
    let stderr_cancelled = Arc::clone(&cancelled);
    let stdout_reader =
        std::thread::spawn(move || read_process_pipe(stdout_pipe, stdout_cancelled));
    let stderr_reader =
        std::thread::spawn(move || read_process_pipe(stderr_pipe, stderr_cancelled));

    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) if stdout_reader.is_finished() && stderr_reader.is_finished() => {
                break Ok(status);
            }
            Ok(_) => {}
            Err(error) => break Err(error),
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "{program} did not finish within {} seconds",
                    timeout.as_secs_f64()
                ),
            ));
        }
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(10)));
    };
    if result.is_err() {
        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        #[cfg(unix)]
        unsafe {
            // The child starts a new process group. Kill all members that keep its pipes open.
            libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    let stdout = stdout_reader
        .join()
        .map_err(|_| std::io::Error::other("stdout reader failed"));
    let stderr = stderr_reader
        .join()
        .map_err(|_| std::io::Error::other("stderr reader failed"));
    let status = result?;
    Ok(std::process::Output {
        status,
        stdout: stdout??,
        stderr: stderr??,
    })
}

#[cfg(unix)]
fn read_process_pipe<P: std::io::Read + std::os::fd::AsRawFd>(
    mut pipe: P,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<Vec<u8>> {
    let fd = pipe.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags == -1 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    while !cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => output.extend_from_slice(&buffer[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(output)
}

#[cfg(target_os = "windows")]
fn read_process_pipe<P: std::io::Read + std::os::windows::io::AsRawHandle>(
    mut pipe: P,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<Vec<u8>> {
    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            pipe: *mut std::ffi::c_void,
            buffer: *mut std::ffi::c_void,
            buffer_size: u32,
            bytes_read: *mut u32,
            bytes_available: *mut u32,
            bytes_left: *mut u32,
        ) -> i32;
    }
    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    while !cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        let mut available = 0;
        let success = unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if success == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(109) {
                break;
            }
            return Err(error);
        }
        if available == 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        let count = pipe.read(&mut buffer[..(available as usize).min(8192)])?;
        if count == 0 {
            break;
        }
        output.extend_from_slice(&buffer[..count]);
    }
    Ok(output)
}

#[cfg(all(test, unix))]
mod process_timeout_tests {
    use super::run_process_with_timeout;
    use std::time::{Duration, Instant};

    fn assert_shell_timeout(script: &str) {
        let start = Instant::now();
        let result = run_process_with_timeout(
            "sh",
            &["-c".into(), script.into()],
            Duration::from_millis(150),
        );
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn timeout_includes_pipes_after_parent_exit() {
        assert_shell_timeout("sleep 10 & exit 0");
    }

    #[test]
    fn timeout_stops_parent_and_descendant() {
        assert_shell_timeout("sleep 10 & wait");
    }

    #[test]
    fn captures_output_before_deadline() {
        let output = run_process_with_timeout(
            "sh",
            &["-c".into(), "printf out; printf err >&2".into()],
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"out");
        assert_eq!(output.stderr, b"err");
    }
}

#[cfg(all(test, target_os = "windows"))]
mod windows_process_timeout_tests {
    use super::run_process_with_timeout;
    use std::time::{Duration, Instant};

    #[test]
    fn captures_windows_output_before_deadline() {
        let output = run_process_with_timeout(
            "cmd",
            &["/C".into(), "echo out&echo err 1>&2".into()],
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "out");
        assert_eq!(String::from_utf8_lossy(&output.stderr).trim(), "err");
    }

    #[test]
    fn windows_timeout_does_not_wait_for_descendant_pipes() {
        let start = Instant::now();
        let result = run_process_with_timeout(
            "cmd",
            &["/C".into(), "ping -n 6 127.0.0.1 >nul".into()],
            Duration::from_millis(150),
        );
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}

/// Executes a shell command on the host platform.
pub fn run_shell(cmd: &str) -> PlatformResult<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let status = std::process::Command::new("cmd")
            .args(["/c", cmd])
            .creation_flags(0x0800_0000)
            .status()
            .map_err(|error| {
                PlatformError::Os(format!("could not start shell command: {error}"))
            })?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::Os(format!(
                "shell command exited with status {}",
                status
                    .code()
                    .map_or_else(|| "unknown".into(), |code| code.to_string())
            )))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let status = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(cmd)
            .status()
            .map_err(|error| {
                PlatformError::Os(format!("could not start shell command: {error}"))
            })?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::Os(format!(
                "shell command exited with status {}",
                status
                    .code()
                    .map_or_else(|| "unknown".into(), |code| code.to_string())
            )))
        }
    }
}

/// Opens a URL or system URI with the default system handler.
pub fn open_url(url: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open").arg(url).spawn();
        if status.is_ok() {
            Ok(())
        } else {
            Err(PlatformError::Os(format!("failed to open URL {url}")))
        }
    }
    #[cfg(target_os = "windows")]
    {
        // ShellExecuteW hands the URL straight to the shell. `cmd /c
        // start` would reparse the URL as a command line, so characters
        // like `&`, `|`, or `%VAR%` could run arbitrary commands.
        windows::shell_execute("open", url)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let status = std::process::Command::new("xdg-open").arg(url).spawn();
        if status.is_ok() {
            Ok(())
        } else {
            Err(PlatformError::Os(format!("failed to open URL {url}")))
        }
    }
}

/// Shows a desktop notification, best effort per platform.
pub fn notify(title: &str, body: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::notify(title, body);
    #[cfg(target_os = "windows")]
    return windows::notify(title, body);
    #[cfg(all(unix, not(target_os = "macos")))]
    return linux::notify(title, body);
}

/// What the now-playing media page paints.
#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// One transport action on the active media player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaTransport {
    Toggle,
    Next,
    Previous,
}

/// Parses the `state|title|artist|app` line the macOS and Windows
/// backends emit. An empty or short line yields `None`.
fn parse_now_playing_line(text: &str) -> Option<NowPlaying> {
    let text = text.trim();
    if text.is_empty() || text == "none" {
        return None;
    }
    let mut parts = text.splitn(4, '|');
    let state = parts.next()?;
    let title = parts.next().unwrap_or("Unknown track").to_string();
    let artist = parts.next().unwrap_or("").to_string();
    let app = parts.next().unwrap_or("Player").to_string();
    Some(NowPlaying {
        app,
        title,
        artist,
        playing: state.eq_ignore_ascii_case("playing"),
    })
}

/// Reads the active media player. Blocking; callers run it through an
/// unblock executor. macOS goes through AppleScript to Spotify or
/// Music, Windows reads SMTC, Linux reads MPRIS over the session bus.
pub fn media_now_playing() -> Option<NowPlaying> {
    #[cfg(target_os = "macos")]
    return macos::media_now_playing();
    #[cfg(target_os = "windows")]
    return windows::media_now_playing();
    #[cfg(all(unix, not(target_os = "macos")))]
    return linux::media_now_playing();
}

/// Runs a transport control on the active media player. Returns false
/// when no player runs or the platform refuses the command.
pub fn media_transport(action: MediaTransport) -> bool {
    #[cfg(target_os = "macos")]
    return macos::media_transport(action);
    #[cfg(target_os = "windows")]
    return windows::media_transport(action);
    #[cfg(all(unix, not(target_os = "macos")))]
    return linux::media_transport(action);
}

/// One open browser tab.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTab {
    pub title: String,
    pub url: String,
}

/// Which AppleScript focus flavor a browser speaks. Chromium browsers
/// take `set active tab index of window`; Safari takes
/// `set current tab of window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleScriptFocus {
    ChromiumTabIndex,
    SafariCurrentTab,
}

/// Enumerates one browser's open tabs. macOS drives the application
/// through AppleScript; Windows and Linux read the browser's CDP
/// endpoint when it runs with `--remote-debugging-port`. Blocking; the
/// UI calls it through an unblock executor.
pub fn browser_tabs(app_name: &str, cdp_port: Option<u16>) -> Vec<BrowserTab> {
    #[cfg(target_os = "macos")]
    {
        let _ = cdp_port;
        macos::browser_tabs(app_name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app_name;
        cdp_port
            .and_then(cdp::list_tabs)
            .unwrap_or_default()
    }
}

/// Brings the tab with this URL to the front of its browser. The URL
/// always travels as AppleScript argument data on macOS, never inside
/// the script text.
pub fn focus_browser_tab(
    app_name: &str,
    focus: AppleScriptFocus,
    cdp_port: Option<u16>,
    url: &str,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = cdp_port;
        macos::focus_browser_tab(app_name, focus, url)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_name, focus);
        cdp_port.is_some_and(|port| cdp::focus_tab_by_url(port, url))
    }
}

/// The browser's profile directory on this OS, built from its
/// Chromium-layout location per platform: `Google/Chrome` on macOS,
/// `Google\Chrome\User Data` on Windows, `google-chrome` on Linux.
pub fn browser_data_candidates(
    macos_relative: &str,
    windows_relative: &str,
    linux_relative: &str,
) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let _ = (windows_relative, linux_relative);
        home_dir()
            .map(|home| {
                vec![home.join("Library").join("Application Support").join(macos_relative)]
            })
            .unwrap_or_default()
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (macos_relative, linux_relative);
        std::env::var_os("LOCALAPPDATA")
            .map(|local| vec![PathBuf::from(local).join(windows_relative)])
            .unwrap_or_default()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (macos_relative, windows_relative);
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|home| home.join(".config")));
        config
            .map(|config| vec![config.join(linux_relative)])
            .unwrap_or_default()
    }
}

/// Whether the browser is installed on this OS: the app bundle exists
/// on macOS, the executable exists under a Program Files root on
/// Windows, the `.desktop` entry exists on Linux. Filesystem stats
/// only, so the launcher search path may call it.
pub fn browser_app_installed(
    macos_bundle: &str,
    windows_exe: &str,
    linux_desktop: &str,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = (windows_exe, linux_desktop);
        macos::app_bundle_candidates(macos_bundle)
            .iter()
            .any(|bundle| bundle.is_dir())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (macos_bundle, linux_desktop);
        windows::exe_candidates(windows_exe)
            .iter()
            .any(|exe| exe.is_file())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (macos_bundle, windows_exe);
        linux::desktop_file(linux_desktop).is_some()
    }
}

/// The browser's real application icon as a cached PNG, ready for
/// `Icon::Image`. macOS renders the bundle's icon; Windows extracts
/// the executable's icon; Linux resolves the `.desktop` entry's theme
/// icon. Extraction runs once per browser and is cached, but the first
/// call can spawn a converter, so keep it off the search path.
pub fn browser_app_icon(
    macos_bundle: &str,
    windows_exe: &str,
    linux_desktop: &str,
) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let _ = (windows_exe, linux_desktop);
        macos::app_bundle_candidates(macos_bundle)
            .iter()
            .find(|bundle| bundle.is_dir())
            .and_then(|bundle| macos::extract_app_icon(bundle))
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (macos_bundle, linux_desktop);
        windows::exe_candidates(windows_exe)
            .iter()
            .find(|exe| exe.is_file())
            .and_then(|exe| windows::exe_app_icon(exe))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (macos_bundle, windows_exe);
        linux::desktop_app_icon(linux_desktop)
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// The platform implementation for the OS this binary was built for.
pub fn platform_ops() -> Arc<dyn PlatformOps> {
    #[cfg(target_os = "macos")]
    return Arc::new(macos::MacPlatform);
    #[cfg(all(unix, not(target_os = "macos")))]
    return Arc::new(linux::LinuxPlatform);
    #[cfg(target_os = "windows")]
    return Arc::new(windows::WindowsPlatform);
}

/// Adjusts display brightness by delta (-1.0 to 1.0).
pub fn adjust_brightness(delta: f32) -> PlatformResult<()> {
    adjust_brightness_with_level(delta).map(|_| ())
}

/// Adjusts display brightness and returns the resulting percentage when available.
pub fn adjust_brightness_with_level(delta: f32) -> PlatformResult<Option<f32>> {
    #[cfg(target_os = "macos")]
    return macos::adjust_brightness(delta).map(Some);
    #[cfg(target_os = "windows")]
    return windows::adjust_brightness_with_level(delta).map(Some);
    #[cfg(target_os = "linux")]
    return linux::adjust_brightness_with_level(delta).map(Some);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Err(PlatformError::Unsupported(
        "display brightness control is not available on this platform".into(),
    ))
}

/// Adjusts the default audio output by a fraction and returns the new percentage.
pub fn adjust_audio_output_with_level(delta: f32) -> PlatformResult<Option<f32>> {
    #[cfg(target_os = "macos")]
    return macos::adjust_audio_output_with_level(delta).map(Some);
    #[cfg(target_os = "windows")]
    return windows::adjust_audio_output_with_level(delta).map(Some);
    #[cfg(target_os = "linux")]
    return linux::adjust_audio_output_with_level(delta).map(Some);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = delta;
        Err(PlatformError::Unsupported(
            "audio output control is not available on this platform".into(),
        ))
    }
}

/// Reads the current audio output level as a percentage when the platform exposes it.
pub fn audio_output_level() -> Option<f32> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("osascript")
            .args(["-e", "output volume of (get volume settings)"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<f32>()
            .ok()
            .map(|percent| percent.clamp(0.0, 100.0))
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(output) = std::process::Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output()
            .ok()
            .filter(|output| output.status.success())
        {
            let value = String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .find_map(|part| part.parse::<f32>().ok());
            if let Some(value) = value {
                return Some((value * 100.0).clamp(0.0, 100.0));
            }
        }
        if let Some(output) = std::process::Command::new("pactl")
            .args(["get-sink-volume", "@DEFAULT_SINK@"])
            .output()
            .ok()
            .filter(|output| output.status.success())
        {
            let text = String::from_utf8_lossy(&output.stdout);
            return text
                .split_whitespace()
                .find_map(|part| part.strip_suffix('%')?.parse::<f32>().ok())
                .map(|percent| percent.clamp(0.0, 100.0));
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        windows::audio_output_level()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

static WINDOW_GAP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Sets the gap between windows in pixels.
pub fn set_window_gap(gap: usize) {
    WINDOW_GAP.store(gap, std::sync::atomic::Ordering::Relaxed);
}

/// Gets the current gap between windows.
pub fn get_window_gap() -> usize {
    WINDOW_GAP.load(std::sync::atomic::Ordering::Relaxed)
}

/// Opens an application by bundle path or name.
pub fn open_app(name_or_path: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::open_app(name_or_path);
    #[cfg(not(target_os = "macos"))]
    {
        let ops = platform_ops();
        ops.open_path(std::path::Path::new(name_or_path))
    }
}

/// Captures the positions of currently visible application windows.
pub fn capture_current_window_layout() -> Vec<(String, String)> {
    #[cfg(target_os = "macos")]
    return macos::capture_current_window_layout();
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// Applies a window layout arrangement for multiple applications.
pub fn apply_window_layout(placements: &[(String, String)]) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::apply_window_layout(placements);
    #[cfg(target_os = "windows")]
    return windows::apply_window_layout(placements);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = placements;
        Err(PlatformError::Unsupported(
            "window layouts are not available on this platform".into(),
        ))
    }
}

/// Tiles the target application window using native OS window APIs.
pub fn tile_window(target_pid: Option<i32>, action: &str) -> PlatformResult<()> {
    #[cfg(target_os = "macos")]
    return macos::tile_window(target_pid, action);
    #[cfg(target_os = "windows")]
    return windows::tile_window(target_pid, action);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (target_pid, action);
        Err(PlatformError::Unsupported(
            "window management is not available on this platform".into(),
        ))
    }
}

/// Updates the display cache for multi-monitor geometry calculation.
pub fn update_screens_cache() {
    #[cfg(target_os = "macos")]
    macos::update_screens_cache();
}
