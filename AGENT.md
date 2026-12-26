# AGENT.md — Corvo contributor guide for AI coding agents

This file tells an AI coding agent (Claude Code or similar) how to extend
Corvo safely. Corvo is a Raycast-equivalent launcher written in Rust,
targeting Linux, Windows, and macOS, built on GPUI. Extensions are **not** a
runtime plugin system — every command is native Rust code compiled into
the binary. This file exists so a contributor (human or agent) can add a
new command without needing to understand the whole codebase.

## 1. Project shape

```
corvo/
├── Cargo.toml                 # workspace root — lists every crate as a member
├── crates/
│   ├── corvo-core/           # Command trait, CommandRegistry, SearchResult, Action
│   ├── corvo-ext/            # extension kit: list, actions, cache, prefs, routing, feedback
│   ├── corvo-platform/       # PlatformOps trait + linux/windows/macos implementations
│   ├── corvo-ui/             # GPUI window, layer_shell/popup, rendering
│   └── corvo-config/         # settings, hotkeys, persistence
├── commands/                  # one crate per extension (22 today)
│   ├── app-launcher/          # ... browser-tabs/ and the rest
├── templates/extension/       # the copy-me starting point for a new command
├── book/                      # the extension docs, published on GitHub Pages
└── src/main.rs                # binary entrypoint — wires the registry and the UI
```

Each crate under `commands/` implements the `Command` trait from
`corvo-core` and registers itself at compile time via the `inventory`
crate. **`src/main.rs` is never edited to add a command.**

## 2. Adding a new command — the only workflow you should follow

1. Copy `templates/extension/` to `commands/<name>/` and rename the
   package to `corvo-<name>`. The template demonstrates the whole
   contract and carries the edit checklist in its header.
2. Depend only on `corvo-core` and `corvo-ext` (the kit: list
   builders, actions, `TtlCache`, prefs, routing), plus
   `corvo-platform` if the command needs OS-level actions — see §4.
   Never depend on `corvo-ui`.
3. Implement `Command` for a struct in that crate (see §3 for the exact
   interface).
4. Call `corvo_core::register_command!(YourCommandType)` once in that
   crate's `lib.rs`. Do not touch `CommandRegistry` itself.
5. Add exactly two lines to the workspace root `Cargo.toml`: the new
   crate as a `[workspace] members` entry, and one `[dependencies]`
   entry so it links into the binary. This is the only place outside
   the new crate that should change.
6. Run `cargo check --workspace`, `cargo clippy --workspace
   --all-targets -- -D warnings`, and `cargo test --workspace` before
   considering the task done.

The published guide with the module reference and the PR checklist is
the extension book (`book/src/`, rendered at
https://diegoleteliers10.github.io/corvo/). A paste-ready prompt
version of the standard lives in `PROMPT.md`.

**Out of scope for a "new command" task — do not touch these unless the
task explicitly asks for it:** `corvo-ui`, `corvo-platform`,
`corvo-core`, `src/main.rs` logic beyond the one dependency line, any
other crate under `commands/`.

## 3. The `Command` trait

```rust
#[async_trait::async_trait]
pub trait Command: Send + Sync {
    fn id(&self) -> &'static str;
    fn keywords(&self) -> &[&'static str] { &[] }
    fn prefix(&self) -> Option<&'static str> { None }

    async fn search(&self, query: &str, ctx: &SearchContext) -> Vec<SearchResult>;
    async fn execute(&self, result_id: &str, ctx: &ExecutionContext) -> Result<Action>;

    fn priority(&self) -> u8 { 50 }
}
```

- `search` must be fast and non-blocking. If the command needs disk or
  network I/O, do it on a background task and cache; `search` itself
  should read from the cache. Use `corvo_ext::cache::TtlCache` — the
  pattern is: a static cache, a `fetch_*` warm-up the UI runs through
  `smol::unblock`, and `cache().get(ttl)` in `search`.
- `execute` returns an `Action` (`Open`, `Copy`, `RunShell`, `ShowToast`,
  `CloseWindow`, `FocusWindow`). It does not directly manipulate the window —
  the UI layer interprets the `Action`. `FocusWindow` takes a
  `corvo_core::WindowRef` and brings that window forward without the
  previous app taking the focus back.
- A prefix command that has its entry row elsewhere in the launcher
  overrides `offers_root_rows` to `false`. Root search still probes
  every command with a prefix, and a command that answers there with
  its own rows would put them into unrelated searches.
- A command whose result ids name short lived things overrides
  `records_frecency` to `false`. Frecency keys on the result id, so a
  visit per id would grow the store without helping a later search.
  `switch-windows` keys its rows by window id and turns it off.
- Build rows and menus with the kit, not by hand:
  `corvo_ext::list` (rows, sections, open entries, empty states,
  the fuzzy tail), `corvo_ext::actions` (menu builders),
  `corvo_ext::routing` (id namespaces, page queries),
  `corvo_ext::prefs` (per-extension TOML settings),
  `corvo_ext::feedback` (toasts).
- Fuzzy matching and ranking: use `fff-search` (the search core behind
  FFF, built on the `frizbee` SIMD fuzzy matcher) as the shared matching
  engine across commands, not a one-off matcher per crate. It also gives
  frecency-based ranking (LMDB-backed) out of the box, which is what lets
  `app-launcher` and `file-search` surface recently/frequently used
  results first, the same way Raycast does. If a command's search space
  is a short static list (e.g. `emoji-picker`, `system-actions`), calling
  `frizbee` directly for the match score is enough — no need to pull in
  the full `FilePicker`/frecency machinery for those.

## 4. `PlatformOps` — the only place with `#[cfg(target_os = ...)]`

Commands that need OS-specific behavior (`window-management`,
`system-actions`) call into `corvo-platform::PlatformOps`, never into
raw platform APIs themselves.

```rust
pub trait PlatformOps: Send + Sync {
    fn lock(&self) -> Result<()>;
    fn sleep(&self) -> Result<()>;
    fn shutdown(&self) -> Result<()>;
    fn list_windows(&self) -> Result<Vec<WindowHandle>>;
    fn focus_window(&self, handle: &WindowHandle) -> Result<()>;
}
```

If a task needs a new platform capability that doesn't exist yet, add the
method to this trait and implement it in `linux.rs`, `windows.rs`, and
`macos.rs` inside `corvo-platform` — do not add a one-off OS-specific call inside a
`commands/` crate.

## 5. Conventions

- Rust edition: 2021 (confirm against the workspace `Cargo.toml` before
  assuming otherwise).
- No `unwrap()`/`expect()` outside tests — return `Result` and let the
  caller decide how to surface the error.
- Command IDs are kebab-case and match the crate directory name
  (`app-launcher`, not `AppLauncher` or `app_launcher`).
- Every new command crate needs at least one unit test for `search()`
  covering a match and a non-match.

## 6. Before marking a task done

- [ ] `cargo check --workspace` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] Only the files listed in §2 step 5 changed outside the new crate
- [ ] The new command has at least one test

## 7. OS parity rule (mandatory)

Every feature that works on macOS must work on Windows and Linux too,
each one in its native mode. This covers system actions, system settings,
`launch at login`, brightness and volume controls, shell execution, URL
opening, and settings UI toggles. Additions go to the three platform files
together: `system-actions/src/platform/macos.rs`, `linux.rs`, `windows.rs`,
and `corvo-platform/src/macos.rs`, `linux.rs`, `windows.rs`. The parity
tests in `system-actions/src/lib.rs` (`core_actions_exist_on_this_platform`,
`core_settings_exist_on_this_platform`) fail when an ID is missing on any OS.
