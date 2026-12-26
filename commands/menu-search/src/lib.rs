//! Search the frontmost application's menu bar. Type `menu` to list the
//! pressable items, then add words to narrow the list by title or path.
//!
//! Behind the Navigation toggle, like Switch Windows. macOS Accessibility
//! is required; without it the command shows an explicit hint.

use std::sync::OnceLock;
use std::time::Duration;

use corvo_core::{
    phosphor_svgs, search_match_score, Action, ActionGroup, Command, CommandAction, CommandError,
    ExecutionContext, Icon, SearchContext, SearchResult,
};
use corvo_ext::cache::TtlCache;
use corvo_ext::list::ListItem;
use corvo_platform::{MenuEntry, MenuSnapshot};

const ID: &str = "menu-search";
const PREFIX: &str = "menu";
const PATH_SEPARATOR: &str = " > ";
const SNAPSHOT_TTL: Duration = Duration::from_secs(1);

/// The first row scores above the launcher's full-list threshold.
const FRONT_SCORE: i32 = 2000;
const HINT_SCORE: i32 = 1;

const NAVIGATION_OFF: (&str, &str) = (
    "Search Menu Bar Items is off",
    "Turn on Navigation in Settings > Navigation",
);
const ACCESSIBILITY: (&str, &str) = (
    "Show menu items",
    "Allow Corvo in Settings > Privacy & Security > Accessibility",
);

fn snapshot_cache() -> &'static TtlCache<MenuSnapshot> {
    static CACHE: OnceLock<TtlCache<MenuSnapshot>> = OnceLock::new();
    CACHE.get_or_init(TtlCache::new)
}

fn snapshot() -> MenuSnapshot {
    if let Some(recent) = snapshot_cache().get(SNAPSHOT_TTL) {
        return recent;
    }
    let fetched = corvo_platform::menu_bar_items();
    snapshot_cache().store(fetched.clone());
    fetched
}

/// The filter text after the `menu` prefix.
fn parse_filter(query: &str) -> Option<String> {
    let mut words = query.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    Some(words.collect::<Vec<_>>().join(" "))
}

/// The stable result id for one menu path.
fn result_id(path: &[String]) -> String {
    format!("{ID}:{}", path.join(PATH_SEPARATOR))
}

/// Every word of `needle` must match either the item title or its full path.
fn matches(entry: &MenuEntry, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return true;
    }
    let title = entry.path.last().map(String::as_str).unwrap_or_default();
    let path = entry.path.join(PATH_SEPARATOR);
    needle.split_whitespace().all(|word| {
        search_match_score(word, &[title])
            .or_else(|| search_match_score(word, &[&path]))
            .is_some()
    })
}

fn hint_row(key: &str, title: &str, subtitle: &str) -> SearchResult {
    ListItem::new(title)
        .subtitle(subtitle)
        .icon(Icon::System)
        .section("Menu Bar")
        .build(format!("{ID}:{key}"), HINT_SCORE)
}

fn menu_row(entry: &MenuEntry, position: usize) -> SearchResult {
    let (title, subtitle) = match entry.path.split_last() {
        Some((title, parents)) if parents.is_empty() => (title.clone(), entry.app_name.clone()),
        Some((title, parents)) => (title.clone(), parents.join(PATH_SEPARATOR)),
        None => (entry.app_name.clone(), String::new()),
    };
    let score = FRONT_SCORE
        .saturating_sub(position as i32)
        .max(HINT_SCORE + 1);
    ListItem::new(title)
        .subtitle(subtitle)
        .icon(Icon::System)
        .accessory(entry.app_name.clone())
        .section("Menu Bar")
        .build(result_id(&entry.path), score)
}

#[derive(Default)]
pub struct MenuSearchCommand;

#[async_trait::async_trait]
impl Command for MenuSearchCommand {
    fn id(&self) -> &'static str {
        ID
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["menu bar", "menubar", "menu items"]
    }

    fn prefix(&self) -> Option<&'static str> {
        Some(PREFIX)
    }

    fn priority(&self) -> u8 {
        45
    }

    fn actions(&self, result_id: &str) -> Vec<CommandAction> {
        let Some(raw) = result_id.strip_prefix(&format!("{ID}:")) else {
            return Vec::new();
        };
        if raw == "navigation-off" || raw == "accessibility" || raw == "unavailable" {
            return vec![CommandAction {
                id: "menu-search:settings".into(),
                label: "Navigation Settings".into(),
                action: Action::OpenSettings,
                icon: Icon::Svg(phosphor_svgs::style::regular::GEAR),
                group: ActionGroup::Section,
                hotkey: Some("cmd+,"),
            }];
        }
        if raw == "no-filter-match" {
            return Vec::new();
        }
        vec![CommandAction {
            id: "menu-search:copy-path".into(),
            label: "Copy Menu Path".into(),
            action: Action::Copy(raw.replace(PATH_SEPARATOR, " > ")),
            icon: Icon::Svg(phosphor_svgs::style::regular::COPY),
            group: ActionGroup::Standard,
            hotkey: None,
        }]
    }

    async fn search(&self, query: &str, ctx: &SearchContext) -> Vec<SearchResult> {
        let Some(filter) = parse_filter(query) else {
            return Vec::new();
        };
        if !corvo_config::Settings::load().navigation.enabled {
            return vec![hint_row("navigation-off", NAVIGATION_OFF.0, NAVIGATION_OFF.1)];
        }
        match snapshot() {
            MenuSnapshot::AccessibilityNeeded => {
                vec![hint_row("accessibility", ACCESSIBILITY.0, ACCESSIBILITY.1)]
            }
            MenuSnapshot::Unavailable(reason) => {
                vec![hint_row("unavailable", "Menu bar is not available", &reason)]
            }
            MenuSnapshot::Items(items) => {
                let mut results: Vec<SearchResult> = items
                    .iter()
                    .filter(|entry| matches(entry, &filter))
                    .take(ctx.max_results)
                    .enumerate()
                    .map(|(position, entry)| menu_row(entry, position))
                    .collect();
                if results.is_empty() {
                    results.push(hint_row(
                        "no-filter-match",
                        "No menu item matches the filter",
                        "",
                    ));
                }
                results
            }
        }
    }

    async fn execute(
        &self,
        result_id: &str,
        _ctx: &ExecutionContext,
    ) -> Result<Action, CommandError> {
        let raw = result_id
            .strip_prefix(&format!("{ID}:"))
            .ok_or(CommandError::NotFound)?;
        if raw == "navigation-off" || raw == "accessibility" || raw == "unavailable" {
            return Ok(Action::ShowToast("Open Settings to enable menu search".into()));
        }
        if raw == "no-filter-match" {
            return Err(CommandError::NotFound);
        }
        let path: Vec<String> = raw.split(PATH_SEPARATOR).map(str::to_owned).collect();
        let pid = match snapshot() {
            MenuSnapshot::Items(items) => items
                .iter()
                .find(|entry| entry.path == path)
                .map(|entry| entry.pid)
                .or_else(corvo_platform::frontmost_app_pid),
            _ => corvo_platform::frontmost_app_pid(),
        }
        .ok_or(CommandError::NotFound)?;
        Ok(Action::RunMenu { pid, path })
    }
}

corvo_core::register_command!(MenuSearchCommand);

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &[&str]) -> MenuEntry {
        MenuEntry {
            pid: 42,
            app_name: "Safari".into(),
            path: path.iter().map(|part| (*part).to_owned()).collect(),
        }
    }

    #[test]
    fn parses_only_the_menu_prefix() {
        assert_eq!(parse_filter("menu"), Some(String::new()));
        assert_eq!(parse_filter("MENU export pdf"), Some("export pdf".into()));
        assert_eq!(parse_filter("menubar"), None);
    }

    #[test]
    fn filters_by_title_or_full_path() {
        let item = entry(&["File", "Export As", "PDF"]);
        assert!(matches(&item, "pdf"));
        assert!(matches(&item, "file export"));
        assert!(!matches(&item, "edit"));
    }

    #[test]
    fn result_id_roundtrips_the_path() {
        let path = vec!["File".to_owned(), "Export As".to_owned(), "PDF".to_owned()];
        let id = result_id(&path);
        let restored: Vec<String> = id
            .strip_prefix("menu-search:")
            .unwrap()
            .split(PATH_SEPARATOR)
            .map(str::to_owned)
            .collect();
        assert_eq!(restored, path);
    }
}
