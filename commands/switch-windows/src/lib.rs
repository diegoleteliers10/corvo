//! Switch between the windows that are open. `switch` lists them with
//! the front window first, and Enter brings the chosen one forward.
//!
//! `switch <filter>` narrows the list by app and title. `switch
//! sort:oldest` runs the same list back to front.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use corvo_core::{
    phosphor_svgs, search_match_score, Action, ActionGroup, Command, CommandAction, CommandError,
    ExecutionContext, Icon, SearchAccessory, SearchContext, SearchResult, WindowRef,
};
use corvo_ext::cache::TtlCache;
use corvo_ext::list::ListItem;
use corvo_ext::routing;
use corvo_platform::{PermissionKind, WindowHandle};

const ID: &str = "switch-windows";
const PREFIX: &str = "switch";
const OLDEST_FIRST: &str = "sort:oldest";

/// A snapshot younger than this answers a search at once.
const SNAPSHOT_TTL: Duration = Duration::from_secs(1);
/// A snapshot younger than this answers the keystroke that follows it,
/// while one background refresh runs. An older snapshot is listed again
/// before it answers, so an invocation after an idle period shows the
/// windows as they are now.
const SNAPSHOT_REUSE: Duration = Duration::from_secs(2);
/// The score of the front window. Each row behind it scores one point
/// less, so the ranking of the launcher keeps the order of the snapshot.
/// The launcher keeps its full row count only when the first row scores
/// at least 1800.
const FRONT_SCORE: i32 = 2000;
/// Hint rows sit below every window.
const HINT_SCORE: i32 = 1;

const NAVIGATION_OFF: (&str, &str) = (
    "Switch Windows is off",
    "Turn on Navigation in Settings > Navigation",
);
const ACCESSIBILITY: (&str, &str) = (
    "Show window titles",
    "Allow Corvo in Settings > Privacy & Security > Accessibility",
);
const NO_WINDOWS: &str = "No other windows are open";
const NO_FILTER_MATCH: &str = "No window matches the filter";

/// What one `switch` query asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Query {
    /// Text that must match the app name or the title. Empty lists all.
    filter: String,
    order: Order,
}

/// The direction the list runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    /// Front window first.
    FrontFirst,
    /// Back window first: `sort:oldest`.
    BackFirst,
}

/// The query when it starts with `switch`. `None` for every other query.
fn parse_query(query: &str) -> Option<Query> {
    let mut words = query.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let mut filter = Vec::new();
    let mut order = Order::FrontFirst;
    for word in words {
        if word.eq_ignore_ascii_case(OLDEST_FIRST) {
            order = Order::BackFirst;
        } else {
            filter.push(word);
        }
    }
    Some(Query {
        filter: filter.join(" "),
        order,
    })
}

/// What the OS answered the last time the windows were listed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Snapshot {
    Listed {
        windows: Vec<WindowHandle>,
        /// The OS withheld titles and the Accessibility permission would
        /// name them.
        accessibility_needed: bool,
    },
    /// The OS cannot list windows on this desktop, with the reason.
    Unavailable(String),
}

/// Only one background refresh runs at a time, so holding a key does not
/// start a listing per keystroke.
static REFRESHING: AtomicBool = AtomicBool::new(false);

fn snapshot_cache() -> &'static TtlCache<Snapshot> {
    static CACHE: OnceLock<TtlCache<Snapshot>> = OnceLock::new();
    CACHE.get_or_init(TtlCache::new)
}

/// The current snapshot. A snapshot that is a moment old answers at once
/// while a refresh runs, so holding a key does not blank the list. An
/// older snapshot is listed again first, so the list a user opens after
/// an idle period shows the windows as they are now.
async fn snapshot() -> Snapshot {
    if let Some(fresh) = snapshot_cache().get(SNAPSHOT_TTL) {
        return fresh;
    }
    if snapshot_cache()
        .age()
        .is_some_and(|age| age < SNAPSHOT_REUSE)
    {
        if let Some(recent) = snapshot_cache().peek() {
            refresh_in_background();
            return recent;
        }
    }
    let fetched = fetch_snapshot().await;
    snapshot_cache().store(fetched.clone());
    fetched
}

/// What a snapshot of this age is worth to the search that asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freshness {
    /// Young enough to answer directly.
    Fresh,
    /// Answers the keystroke that follows, while one refresh runs.
    Recent,
    /// Too old to show: the windows are listed again first.
    Stale,
}

fn freshness(age: Option<Duration>) -> Freshness {
    match age {
        Some(age) if age < SNAPSHOT_TTL => Freshness::Fresh,
        Some(age) if age < SNAPSHOT_REUSE => Freshness::Recent,
        _ => Freshness::Stale,
    }
}

/// Releases the refresh guard however the refresh ends, a panic
/// included. A stuck guard would stop every later refresh.
struct RefreshGuard;

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        REFRESHING.store(false, Ordering::Relaxed);
    }
}

fn refresh_in_background() {
    if REFRESHING.swap(true, Ordering::Relaxed) {
        return;
    }
    smol::spawn(async {
        let _guard = RefreshGuard;
        snapshot_cache().store(fetch_snapshot().await);
    })
    .detach();
}

async fn fetch_snapshot() -> Snapshot {
    smol::unblock(|| match corvo_platform::platform_ops().list_windows() {
        Ok(windows) => Snapshot::Listed {
            accessibility_needed: windows.iter().any(|window| window.title.is_none())
                && !corvo_platform::permissions::is_granted(PermissionKind::Accessibility),
            windows,
        },
        Err(error) => Snapshot::Unavailable(error.to_string()),
    })
    .await
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// A window the OS named.
    Window {
        target: WindowRef,
        title: String,
        app_name: String,
        minimized: bool,
    },
    /// The windows of one app whose titles the OS withheld, as one row.
    App {
        target: WindowRef,
        app_name: String,
        window_count: usize,
    },
}

impl Row {
    fn target(&self) -> &WindowRef {
        match self {
            Self::Window { target, .. } | Self::App { target, .. } => target,
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Window { title, .. } => title,
            Self::App { app_name, .. } => app_name,
        }
    }

    fn app_name(&self) -> &str {
        match self {
            Self::Window { app_name, .. } => app_name,
            Self::App { app_name, .. } => app_name,
        }
    }

    fn subtitle(&self) -> Option<String> {
        match self {
            Self::Window { app_name, .. } => (!app_name.is_empty()).then(|| app_name.to_owned()),
            Self::App { window_count, .. } => Some(format!(
                "{window_count} {}",
                if *window_count == 1 {
                    "window"
                } else {
                    "windows"
                }
            )),
        }
    }

    fn is_minimized(&self) -> bool {
        matches!(
            self,
            Self::Window {
                minimized: true,
                ..
            }
        )
    }
}

/// The text of a field with the whitespace removed. A blank field counts
/// as missing.
fn text(field: &Option<String>) -> Option<String> {
    field
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Whether a window belongs to the app that a row names. The pid decides
/// when both have one, because two apps can share a name.
fn same_app(row_pid: Option<u32>, row_app_name: &str, window: &WindowHandle) -> bool {
    match (row_pid, window.pid) {
        (Some(row_pid), Some(window_pid)) => row_pid == window_pid,
        _ => !row_app_name.is_empty() && Some(row_app_name) == text(&window.app_name).as_deref(),
    }
}

/// The rows for a listing, in the order of the listing.
fn rows_from_windows(windows: &[WindowHandle]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for window in windows {
        let target = WindowRef {
            id: window.id,
            pid: window.pid,
        };
        let app_name = text(&window.app_name);
        match (text(&window.title), app_name) {
            (Some(title), app_name) => rows.push(Row::Window {
                target,
                title,
                app_name: app_name.unwrap_or_default(),
                minimized: window.minimized,
            }),
            (None, Some(app_name)) => {
                // A window without a title cannot be told from the other
                // windows of its app, so the app gets one row.
                let listed = rows
                    .iter()
                    .any(|row| same_app(row.target().pid, row.app_name(), window));
                if listed {
                    continue;
                }
                let window_count = windows
                    .iter()
                    .filter(|other| other.title.is_none() && same_app(window.pid, &app_name, other))
                    .count();
                rows.push(Row::App {
                    target,
                    app_name,
                    window_count,
                });
            }
            (None, None) => {}
        }
    }
    rows
}

/// Whether a row matches a filter: every word must match the title, the
/// app name, or the minimized marker. An empty filter matches every row.
fn matches(row: &Row, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return true;
    }
    let mut fields = vec![row.title(), row.app_name()];
    if row.is_minimized() {
        fields.push("minimized");
    }
    needle.split_whitespace().all(|word| {
        fields
            .iter()
            .any(|field| search_match_score(word, &[field]).is_some())
    })
}

/// The rows for one snapshot: the windows that match the filter, then
/// the hints that explain what the list cannot do.
fn rows_for(snapshot: &Snapshot, query: &Query, max_results: usize) -> Vec<SearchResult> {
    let (windows, accessibility_needed) = match snapshot {
        Snapshot::Listed {
            windows,
            accessibility_needed,
        } => (windows, *accessibility_needed),
        Snapshot::Unavailable(reason) => return vec![unavailable_row(reason)],
    };
    let rows = rows_from_windows(windows);
    let mut shown: Vec<&Row> = rows
        .iter()
        .filter(|row| matches(row, &query.filter))
        .collect();
    if query.order == Order::BackFirst {
        shown.reverse();
    }
    let mut results: Vec<SearchResult> = shown
        .iter()
        .enumerate()
        .map(|(position, row)| window_row(row, position))
        .collect();
    if shown.is_empty() {
        let (key, title) = if rows.is_empty() {
            ("no-match", NO_WINDOWS)
        } else {
            ("no-filter-match", NO_FILTER_MATCH)
        };
        results.push(hint_row(key, title, ""));
    } else if accessibility_needed && rows.iter().any(|row| matches!(row, Row::App { .. })) {
        results.push(hint_row("accessibility", ACCESSIBILITY.0, ACCESSIBILITY.1));
    }
    results.truncate(max_results);
    results
}

/// The score of the row at `position`. Scores fall by one point so that
/// the ranking of the launcher keeps the order of the list.
fn score_at(position: usize) -> i32 {
    FRONT_SCORE
        .saturating_sub(i32::try_from(position).unwrap_or(i32::MAX))
        .max(HINT_SCORE + 1)
}

fn window_row(row: &Row, position: usize) -> SearchResult {
    let marker = row
        .is_minimized()
        .then(|| SearchAccessory::new("Minimized").with_tooltip("Enter restores the window"));
    let mut item = ListItem::new(row.title())
        .icon(Icon::Window)
        .accessories(marker);
    item.subtitle = row.subtitle();
    item.build(result_id(row.target()), score_at(position))
}

fn hint_row(key: &str, title: &str, subtitle: &str) -> SearchResult {
    ListItem::new(title)
        .subtitle(subtitle)
        .icon(Icon::System)
        .build(format!("{ID}:{key}"), HINT_SCORE)
}

fn navigation_off_row() -> SearchResult {
    hint_row("navigation-off", NAVIGATION_OFF.0, NAVIGATION_OFF.1)
}

fn unavailable_row(reason: &str) -> SearchResult {
    hint_row(
        "unavailable",
        "Switch Windows is not available here",
        reason,
    )
}

/// The result id of a window: `window:<id>` or `window:<id>:<pid>`.
fn result_id(target: &WindowRef) -> String {
    match target.pid {
        Some(pid) => format!("{ID}:window:{}:{pid}", target.id),
        None => format!("{ID}:window:{}", target.id),
    }
}

/// The window a result id names.
fn window_ref(key: &str) -> Option<WindowRef> {
    let mut parts = key.strip_prefix("window:")?.split(':');
    let id = parts.next()?.parse().ok()?;
    let pid = parts.next().map(str::parse).transpose().ok()?;
    parts.next().is_none().then_some(WindowRef { id, pid })
}

/// The text a hint row shows when the user presses Enter on it.
fn notice(key: &str) -> Option<&'static str> {
    match key {
        "navigation-off" => Some(NAVIGATION_OFF.1),
        "no-match" => Some(NO_WINDOWS),
        "no-filter-match" => Some(NO_FILTER_MATCH),
        "unavailable" => Some("Switch Windows is not available on this desktop"),
        _ => None,
    }
}

#[derive(Default)]
pub struct SwitchWindowsCommand;

corvo_core::register_command!(SwitchWindowsCommand);

/// Lists the windows once at startup, so the first `switch` search does
/// not wait for the OS. The first listing in a process costs seconds
/// while it connects to the window server, and every later listing
/// answers in milliseconds.
pub fn warmup() {
    if !corvo_config::Settings::load().navigation.enabled {
        return;
    }
    smol::spawn(async {
        snapshot_cache().store(fetch_snapshot().await);
    })
    .detach();
}

#[async_trait::async_trait]
impl Command for SwitchWindowsCommand {
    fn id(&self) -> &'static str {
        ID
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["switch", "windows", "window"]
    }

    fn prefix(&self) -> Option<&'static str> {
        Some("switch ")
    }

    /// The "Switch Windows" row of the Navigation pane is the entry to
    /// this list, and `builtin-commands` emits it. A probe for root rows
    /// would put window titles into unrelated searches.
    fn offers_root_rows(&self) -> bool {
        false
    }

    /// A window id lives as long as its window, so a visit per window
    /// would grow the frecency store without ever helping a later search.
    fn records_frecency(&self) -> bool {
        false
    }

    fn actions(&self, result_id: &str) -> Vec<CommandAction> {
        if !result_id.starts_with("switch-windows:") {
            return Vec::new();
        }
        vec![
            CommandAction {
                id: "switch-windows:reverse".into(),
                label: "Reverse Window Order".into(),
                action: Action::OpenLauncherWithQuery("switch sort:oldest ".into()),
                icon: Icon::Svg(phosphor_svgs::style::regular::ARROW_COUNTER_CLOCKWISE),
                group: ActionGroup::Section,
                hotkey: Some("cmd+shift+r"),
            },
            CommandAction {
                id: "switch-windows:settings".into(),
                label: "Navigation Settings".into(),
                action: Action::OpenSettings,
                icon: Icon::Svg(phosphor_svgs::style::regular::GEAR),
                group: ActionGroup::Section,
                hotkey: Some("cmd+,"),
            },
        ]
    }

    async fn search(&self, query: &str, ctx: &SearchContext) -> Vec<SearchResult> {
        let Some(parsed) = parse_query(query) else {
            return Vec::new();
        };
        if !corvo_config::Settings::load().navigation.enabled {
            return vec![navigation_off_row()];
        }
        rows_for(&snapshot().await, &parsed, ctx.max_results)
    }

    async fn execute(
        &self,
        result_id: &str,
        _ctx: &ExecutionContext,
    ) -> Result<Action, CommandError> {
        execute_with(result_id, || {
            corvo_platform::permissions::request(PermissionKind::Accessibility)
        })
        .await
    }
}

/// Runs one result. `request` asks for the Accessibility permission.
async fn execute_with<F>(result_id: &str, request: F) -> Result<Action, CommandError>
where
    F: FnOnce() + Send + 'static,
{
    let key = routing::key(result_id, ID)?;
    if key == "accessibility" {
        smol::unblock(request).await;
        return Ok(Action::CloseWindow);
    }
    if let Some(text) = notice(key) {
        return Ok(Action::ShowToast(text.to_owned()));
    }
    window_ref(key)
        .map(Action::FocusWindow)
        .ok_or(CommandError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64, pid: u32, app: &str, title: &str) -> WindowHandle {
        WindowHandle {
            id,
            pid: Some(pid),
            app_name: Some(app.to_owned()),
            title: Some(title.to_owned()),
            minimized: false,
        }
    }

    fn listed(windows: Vec<WindowHandle>) -> Snapshot {
        Snapshot::Listed {
            windows,
            accessibility_needed: false,
        }
    }

    fn rows(snapshot: &Snapshot, query: &str) -> Vec<SearchResult> {
        rows_for(snapshot, &parse_query(query).unwrap(), 100)
    }

    fn ids(results: &[SearchResult]) -> Vec<&str> {
        results.iter().map(|result| result.id.as_str()).collect()
    }

    #[test]
    fn parses_the_filter_and_the_order() {
        assert_eq!(
            parse_query("switch"),
            Some(Query {
                filter: String::new(),
                order: Order::FrontFirst
            })
        );
        assert_eq!(
            parse_query("SWITCH  Chrome  sort:oldest"),
            Some(Query {
                filter: "Chrome".to_owned(),
                order: Order::BackFirst
            })
        );
        assert_eq!(
            parse_query("switch windows sort:oldest").unwrap().filter,
            "windows"
        );
    }

    #[test]
    fn other_queries_are_not_answered() {
        assert!(parse_query("switcher chrome").is_none());
        assert!(parse_query("kill chrome").is_none());
        assert!(parse_query("").is_none());
        assert!(!SwitchWindowsCommand.offers_root_rows());
    }

    #[test]
    fn front_window_scores_highest_and_keeps_the_order() {
        let snapshot = listed(vec![
            window(11, 1, "Safari", "Docs"),
            window(21, 2, "Code", "lib.rs"),
            window(12, 1, "Safari", "Mail"),
        ]);
        let results = rows(&snapshot, "switch ");
        assert_eq!(
            ids(&results),
            [
                "switch-windows:window:11:1",
                "switch-windows:window:21:2",
                "switch-windows:window:12:1"
            ]
        );
        assert_eq!(results[0].title, "Docs");
        assert_eq!(results[0].subtitle.as_deref(), Some("Safari"));
        assert!(
            results[0].score >= 1800,
            "the launcher shows a short list below 1800"
        );
        assert!(scores_fall(&results));
    }

    #[test]
    fn filter_keeps_the_matching_windows_in_order() {
        let snapshot = listed(vec![
            window(11, 1, "Safari", "Docs"),
            window(21, 2, "Code", "lib.rs"),
            window(12, 1, "Safari", "Mail"),
        ]);
        let results = rows(&snapshot, "switch safari");
        assert_eq!(
            ids(&results),
            ["switch-windows:window:11:1", "switch-windows:window:12:1"]
        );
        assert_eq!(
            ids(&rows(&snapshot, "switch sfr")),
            ["switch-windows:window:11:1", "switch-windows:window:12:1"]
        );
        assert_eq!(
            ids(&rows(&snapshot, "switch code lib")),
            ["switch-windows:window:21:2"]
        );
        assert_eq!(
            ids(&rows(&snapshot, "switch zzzz")),
            ["switch-windows:no-filter-match"]
        );
    }

    #[test]
    fn sort_oldest_runs_the_same_list_back_to_front() {
        let snapshot = listed(vec![
            window(11, 1, "Safari", "Docs"),
            window(21, 2, "Code", "lib.rs"),
            window(12, 1, "Safari", "Mail"),
        ]);
        let results = rows(&snapshot, "switch sort:oldest");
        assert_eq!(
            ids(&results),
            [
                "switch-windows:window:12:1",
                "switch-windows:window:21:2",
                "switch-windows:window:11:1"
            ]
        );
        assert!(scores_fall(&results));
    }

    #[test]
    fn minimized_windows_carry_a_marker() {
        let mut minimized = window(12, 1, "Safari", "Mail");
        minimized.minimized = true;
        let snapshot = listed(vec![window(11, 1, "Safari", "Docs"), minimized]);
        let results = rows(&snapshot, "switch minimized");
        assert_eq!(ids(&results), ["switch-windows:window:12:1"]);
        assert_eq!(results[0].accessories[0].text, "Minimized");
        assert!(rows(&snapshot, "switch ")[0].accessories.is_empty());
    }

    #[test]
    fn unnamed_windows_collapse_into_one_row_per_app() {
        let unnamed = |id: u64, pid: u32, app: &str| WindowHandle {
            title: None,
            ..window(id, pid, app, "")
        };
        let mut anonymous = unnamed(31, 3, "");
        anonymous.pid = None;
        let snapshot = listed(vec![
            unnamed(11, 1, "Safari"),
            unnamed(21, 2, "Code"),
            unnamed(12, 1, "Safari"),
            anonymous,
            window(41, 4, "Notes", "Ideas"),
        ]);
        let results = rows(&snapshot, "switch ");
        assert_eq!(
            ids(&results),
            [
                "switch-windows:window:11:1",
                "switch-windows:window:21:2",
                "switch-windows:window:41:4"
            ]
        );
        assert_eq!(results[0].title, "Safari");
        assert_eq!(results[0].subtitle.as_deref(), Some("2 windows"));
        assert_eq!(results[1].subtitle.as_deref(), Some("1 window"));
    }

    #[test]
    fn the_accessibility_hint_follows_unnamed_rows() {
        let unnamed = WindowHandle {
            title: None,
            ..window(11, 1, "Safari", "")
        };
        let withheld = Snapshot::Listed {
            windows: vec![unnamed.clone()],
            accessibility_needed: true,
        };
        let results = rows(&withheld, "switch ");
        assert_eq!(
            ids(&results),
            ["switch-windows:window:11:1", "switch-windows:accessibility"]
        );
        assert_eq!(results[1].score, HINT_SCORE);
        assert_eq!(
            ids(&rows(&listed(vec![unnamed.clone()]), "switch ")),
            ["switch-windows:window:11:1"]
        );
    }

    #[test]
    fn an_empty_listing_and_an_unavailable_desktop_say_so() {
        assert_eq!(
            ids(&rows(&listed(Vec::new()), "switch ")),
            ["switch-windows:no-match"]
        );
        assert_eq!(
            ids(&rows(&listed(Vec::new()), "switch safari")),
            ["switch-windows:no-match"]
        );
        let unavailable = Snapshot::Unavailable("Wayland hides windows from apps".to_owned());
        let results = rows(&unavailable, "switch ");
        assert_eq!(ids(&results), ["switch-windows:unavailable"]);
        assert_eq!(
            results[0].subtitle.as_deref(),
            Some("Wayland hides windows from apps")
        );
    }

    #[test]
    fn result_ids_name_their_window() {
        let with_pid = WindowRef {
            id: 0x0460_0007,
            pid: Some(1234),
        };
        let without_pid = WindowRef { id: 7, pid: None };
        assert_eq!(
            window_ref(&result_id(&with_pid).replace("switch-windows:", "")).unwrap(),
            with_pid
        );
        assert_eq!(
            window_ref(&result_id(&without_pid).replace("switch-windows:", "")).unwrap(),
            without_pid
        );
    }

    #[test]
    fn execute_routes_windows_and_rejects_malformed_ids() {
        let command = SwitchWindowsCommand;
        let execute = |id: &str| smol::block_on(command.execute(id, &ExecutionContext::default()));
        assert_eq!(
            execute("switch-windows:window:1751:30759").unwrap(),
            Action::FocusWindow(WindowRef {
                id: 1751,
                pid: Some(30759)
            })
        );
        assert_eq!(
            execute("switch-windows:window:1751").unwrap(),
            Action::FocusWindow(WindowRef {
                id: 1751,
                pid: None
            })
        );
        for malformed in [
            "switch-windows:window",
            "switch-windows:window:x",
            "switch-windows:window:1:y",
            "switch-windows:window:1:2:3",
            "switch-windows:unknown",
            "other:window:1",
        ] {
            assert_eq!(
                execute(malformed).unwrap_err(),
                CommandError::NotFound,
                "{malformed}"
            );
        }
    }

    #[test]
    fn execute_turns_hints_into_notices() {
        let command = SwitchWindowsCommand;
        let navigation = smol::block_on(command.execute(
            "switch-windows:navigation-off",
            &ExecutionContext::default(),
        ))
        .unwrap();
        assert_eq!(navigation, Action::ShowToast(NAVIGATION_OFF.1.to_owned()));
        assert_eq!(
            smol::block_on(
                command.execute("switch-windows:no-match", &ExecutionContext::default())
            )
            .unwrap(),
            Action::ShowToast(NO_WINDOWS.to_owned())
        );
        assert_eq!(
            smol::block_on(
                command.execute("switch-windows:no-filter-match", &ExecutionContext::default())
            )
            .unwrap(),
            Action::ShowToast(NO_FILTER_MATCH.to_owned())
        );
    }

    #[test]
    fn execute_asks_for_accessibility_on_its_hint() {
        static REQUESTED: AtomicBool = AtomicBool::new(false);
        let action = smol::block_on(execute_with("switch-windows:accessibility", || {
            REQUESTED.store(true, Ordering::Relaxed)
        }))
        .unwrap();
        assert!(REQUESTED.load(Ordering::Relaxed));
        assert_eq!(action, Action::CloseWindow);
        assert!(smol::block_on(execute_with("other:accessibility", || {})).is_err());
    }

    /// Scores fall by one point from row to row, so the ranking of the
    /// launcher keeps the order of the list.
    fn scores_fall(results: &[SearchResult]) -> bool {
        results.windows(2).all(|pair| pair[0].score > pair[1].score)
    }
}
