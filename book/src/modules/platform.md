# Platform

`corvo-platform` is the only crate allowed to contain
`#[cfg(target_os = ...)]`. Extensions call its free functions and
traits; they never run raw OS APIs inline. If your extension needs a
new OS capability, add it to the platform trait and implement it in
`macos.rs`, `windows.rs`, and `linux.rs` — the OS parity tests fail
when one is missing.

## Everyday helpers

| Function | What it does |
|---|---|
| `open_url(url)` | system handler for URLs and app URIs |
| `open_path(path)` | system handler for files and folders |
| `run_shell(cmd)` | a shell line, CREATE_NO_WINDOW on Windows |
| `run_process_with_timeout(program, args, timeout)` | blocking process run with a deadline and clean kill |
| `notify(title, body)` | desktop notification |
| `read_clipboard_text()` / `copy_image_to_pasteboard(...)` | clipboard |

## Richer subsystems

| Area | Entry points |
|---|---|
| Processes | `process_snapshot`, `terminate_process`, `listening_port_snapshot` |
| Media | `media_now_playing`, `media_transport` (AppleScript / SMTC / MPRIS) |
| Browsers | `browser_tabs`, `focus_browser_tab`, `browser_app_icon`, `browser_app_installed`, `browser_data_candidates`, plus the `cdp` module |
| Windows & apps | `platform_ops().list_windows()/focus_window()`, `list_apps_in_scopes` |
| Permissions | `permissions::is_granted`, `permissions::request` (macOS TCC) |
| Updates | the `updates` module (used by the app, not extensions) |

## Switchable windows

`list_windows` returns `WindowHandle` values, front window first:

```rust
pub struct WindowHandle {
    pub id: u64,
    pub pid: Option<u32>,
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub minimized: bool,
}
```

`focus_window` restores a minimized window and gives it the focus.
`WindowHandle::from_ref` builds a handle from a `WindowRef`, the value
`Action::FocusWindow` carries.

- macOS: Core Graphics lists the on-screen windows in stacking order
  and Accessibility adds titles and minimized windows. Without the
  Accessibility permission, titles stay unknown and the list holds
  on-screen windows only. The first listing in a fresh process connects
  to the window server and costs seconds, so `corvo-switch-windows`
  warms the list at startup.
- Windows: `EnumWindows` walks the desktop front first. Tool windows,
  owned windows, cloaked windows, and the desktop shells are left out.
- Linux: `wmctrl -lpx` lists the windows and `xprop` reports the
  stacking order and the minimized state. Wayland hides windows from
  other apps, so the call reports `PlatformError::Unsupported`.

## Calling convention

Slow platform calls run through `smol::unblock` in `execute`, or in
a warm-up fetch behind a `TtlCache` for `search`:

```rust
return smol::unblock(move || corvo_platform::focus_browser_tab(&app, focus, port, &url))
    .await
    .then_some(Action::CloseWindow)
    .ok_or_else(|| CommandError::Platform("could not focus that tab".into()));
```

Timeouts are the caller's job: `brew` runs every subprocess through
`run_process_with_timeout` with a 60 s budget. Copy that pattern —
a hung subprocess hangs the async worker pool.

## Parity rule

A capability that works on macOS must work on Windows and Linux in
their native mode, or degrade honestly: `CommandError::Unsupported`,
an empty list, or a hint row. The three OS files land in the same
commit, and CI runs the tests on all three platforms.
