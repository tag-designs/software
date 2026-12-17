//! The page and the engine agree on names: every command and query the
//! page (ui/app.js) uses, and every menu entry, is one the engine accepts, and
//! every name the engine accepts is used. A name the engine does not know is
//! only logged when the app runs, so this is where a typo or a removed
//! command shows. See `tagapp_engine::pagecheck`.

use std::path::Path;

use tagapp_engine::pagecheck::{EngineNames, PageNames, check, menu_ids};

use super::station::{UiCommand, UiQuery};
use super::view::menus;

/// Names the engine accepts that the page never uses, and why.
const ENGINE_ONLY: &[(&str, &str)] = &[
    ("quit", "the shell sends it for a window close and Cmd-Q"),
];

#[test]
fn page_and_engine_agree() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui");
    let page = PageNames::scan(&ui).expect("the page's scripts");
    let engine = EngineNames {
        commands: UiCommand::ALL.iter().map(|c| c.name()).collect(),
        queries: UiQuery::ALL.iter().map(|q| q.name()).collect(),
        menu_ids: menu_ids(&menus()),
        engine_only: ENGINE_ONLY.to_vec(),
    };
    let problems = check(&page, &engine);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
