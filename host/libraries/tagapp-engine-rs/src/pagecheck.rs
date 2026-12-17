//! Checks between a page and its engine: the command, query and menu names
//! the page uses, read from its scripts, for an application's tests to
//! compare with the names its engine accepts.
//!
//! The page and the engine meet only through names -- `send("attach")`,
//! `query("menus")`, a menu entry's `id` -- and a name the engine does not
//! know is only logged. These functions let a test catch that before it
//! ships, without running a single command.
//!
//! The scan is textual, and finds a name only where the page writes it as a
//! string literal right after one of these calls:
//!
//! - `send("name"` and `act("name"`: a command (`act` is the page's helper
//!   for a button that sends its command);
//! - `query("name"`, including `opts.query("name"`: a query;
//! - `case "name":`: a menu entry the page handles itself.
//!
//! A name built at run time (`send(e.id)`, `send(cmd)`) is not found; menu
//! ids are checked from the engine's `menus` query instead ([`menu_ids`]).
//! [`check`] compares the two sides and lists every mismatch.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

/// The names a page uses, from its scripts.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PageNames {
    /// Commands: `send("name"` and `act("name"`.
    pub commands: BTreeSet<String>,
    /// Queries: `query("name"`.
    pub queries: BTreeSet<String>,
    /// Menu entries the page handles itself: `case "name":`.
    pub cases: BTreeSet<String>,
}

impl PageNames {
    /// Scans every page script in `ui_dir`: each `*.js` file except the
    /// browser-preview mocks (`mock-*.js`) and vendored minified libraries
    /// (`*.min.js`).
    ///
    /// # Errors
    ///
    /// When the directory or a script cannot be read.
    pub fn scan(ui_dir: &Path) -> std::io::Result<PageNames> {
        let mut names = PageNames::default();
        let mut paths: Vec<_> = std::fs::read_dir(ui_dir)?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<_, _>>()?;
        paths.sort();
        for path in paths {
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !file.ends_with(".js") || file.starts_with("mock") || file.ends_with(".min.js") {
                continue;
            }
            names.add(&std::fs::read_to_string(&path)?);
        }
        Ok(names)
    }

    /// Adds the names used in one script's text.
    pub fn add(&mut self, script: &str) {
        self.commands.extend(calls(script, "send(\""));
        self.commands.extend(calls(script, "act(\""));
        self.queries.extend(calls(script, "query(\""));
        self.cases.extend(calls(script, "case \""));
    }
}

/// The names written as `<call>name"` in `script`, where `call` ends with the
/// opening quote and is not the tail of a longer identifier (`react("` is not
/// `act("`). A name is lower-case letters, digits and underscores.
fn calls(script: &str, call: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in script.match_indices(call) {
        let before = script[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = &script[at + call.len()..];
        let Some(end) = rest.find('"') else { continue };
        let name = &rest[..end];
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            found.push(name.to_owned());
        }
    }
    found
}

/// What an engine accepts, for [`check`].
#[derive(Debug, Default, Clone)]
pub struct EngineNames<'a> {
    /// Every command name the engine accepts.
    pub commands: Vec<&'a str>,
    /// Every query name the engine answers.
    pub queries: Vec<&'a str>,
    /// Its menu entries' ids ([`menu_ids`]), or none when the page builds
    /// its own menus.
    pub menu_ids: BTreeSet<String>,
    /// Commands and queries the engine accepts that the page never uses,
    /// each with the reason: sent by the shell (`quit`), or kept for a
    /// reason the comment beside the list gives.
    pub engine_only: Vec<(&'a str, &'a str)>,
}

/// Compares a page's names with its engine's and returns every mismatch, as
/// sentences; empty when they agree:
///
/// - a command or query the page uses that the engine does not accept;
/// - a menu entry neither the engine accepts as a command nor the page
///   handles itself (`case "id":`);
/// - a command or query the engine accepts that neither the page nor a menu
///   uses, unless it is listed in [`EngineNames::engine_only`];
/// - an `engine_only` name the engine does not accept, or that the page or a
///   menu does use after all (the list is stale).
pub fn check(page: &PageNames, engine: &EngineNames<'_>) -> Vec<String> {
    let mut problems = Vec::new();
    let commands: BTreeSet<&str> = engine.commands.iter().copied().collect();
    let queries: BTreeSet<&str> = engine.queries.iter().copied().collect();
    let engine_only: BTreeSet<&str> = engine.engine_only.iter().map(|(n, _)| *n).collect();
    for name in &page.commands {
        if !commands.contains(name.as_str()) {
            problems.push(format!("the page sends command `{name}`, which the engine does not accept"));
        }
    }
    for name in &page.queries {
        if !queries.contains(name.as_str()) {
            problems.push(format!("the page asks query `{name}`, which the engine does not answer"));
        }
    }
    for id in &engine.menu_ids {
        if !commands.contains(id.as_str()) && !page.cases.contains(id) {
            problems.push(format!(
                "menu entry `{id}` is neither an engine command nor handled by the page"
            ));
        }
    }
    for name in &commands {
        let used = page.commands.contains(*name) || engine.menu_ids.contains(*name);
        if !used && !engine_only.contains(name) {
            problems.push(format!("the engine accepts command `{name}`, which the page never sends"));
        }
        if used && engine_only.contains(name) {
            problems.push(format!("command `{name}` is listed as engine-only, but the page uses it"));
        }
    }
    for name in &queries {
        let used = page.queries.contains(*name);
        if !used && !engine_only.contains(name) {
            problems.push(format!("the engine answers query `{name}`, which the page never asks"));
        }
        if used && engine_only.contains(name) {
            problems.push(format!("query `{name}` is listed as engine-only, but the page uses it"));
        }
    }
    for name in &engine_only {
        if !commands.contains(name) && !queries.contains(name) {
            problems.push(format!("`{name}` is listed as engine-only, but the engine does not accept it"));
        }
    }
    problems
}

/// Every menu entry's `id` in a `menus` query's answer: each object, at any
/// depth, with both a `kind` and an `id`.
pub fn menu_ids(menus: &Value) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    collect_ids(menus, &mut ids);
    ids
}

/// [`menu_ids`]' walk.
fn collect_ids(value: &Value, ids: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("kind")
                && let Some(id) = map.get("id").and_then(Value::as_str)
            {
                ids.insert(id.to_owned());
            }
            map.values().for_each(|v| collect_ids(v, ids));
        }
        Value::Array(items) => items.iter().for_each(|v| collect_ids(v, ids)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_calls_by_kind_and_skips_the_rest() {
        let mut names = PageNames::default();
        names.add(
            r#"send("ready"); await send("set_log_level", { level });
               const a = act("tag_write", "Write"); react("not_a_command");
               this.opts.query("envelope", {}); query("menus");
               switch (e.id) { case "about": break; case "Other": break; }
               send(e.id); send("Has Space"); send(""); resend("x");"#,
        );
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(names.commands, set(&["ready", "set_log_level", "tag_write"]));
        assert_eq!(names.queries, set(&["envelope", "menus"]));
        assert_eq!(names.cases, set(&["about"]));
    }

    #[test]
    fn check_reports_each_kind_of_mismatch() {
        let mut page = PageNames::default();
        page.add(r#"send("ready"); send("gone"); query("menus"); query("lost");
                    case "about": send("quit");"#);
        let engine = EngineNames {
            commands: vec!["ready", "attach", "unused", "quit"],
            queries: vec!["menus", "spare"],
            menu_ids: ["attach", "about", "orphan"].iter().map(|s| s.to_string()).collect(),
            engine_only: vec![("quit", "the shell"), ("vanished", "none")],
        };
        let problems = check(&page, &engine);
        let expect = [
            "the page sends command `gone`, which the engine does not accept",
            "the page asks query `lost`, which the engine does not answer",
            "menu entry `orphan` is neither an engine command nor handled by the page",
            "command `quit` is listed as engine-only, but the page uses it",
            "the engine accepts command `unused`, which the page never sends",
            "the engine answers query `spare`, which the page never asks",
            "`vanished` is listed as engine-only, but the engine does not accept it",
        ];
        for e in expect {
            assert!(problems.iter().any(|p| p == e), "missing: {e}\n{problems:#?}");
        }
        assert_eq!(problems.len(), expect.len(), "{problems:#?}");
    }

    #[test]
    fn menu_ids_are_the_entries() {
        let menus = json!({ "menus": [
            { "title": "Tag", "entries": [
                { "kind": "command", "id": "attach" },
                { "kind": "separator" },
                { "kind": "item", "id": "about" },
            ] },
        ] });
        let ids: Vec<_> = menu_ids(&menus).into_iter().collect();
        assert_eq!(ids, ["about", "attach"]);
    }
}
