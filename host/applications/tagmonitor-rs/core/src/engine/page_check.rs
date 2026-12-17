//! The page and the engine agree on names: every command and query the
//! page (ui/app.js) uses, and every menu entry, is one the engine accepts, and
//! every name the engine accepts is used. A name the engine does not know is
//! only logged when the app runs, so this is where a typo or a removed
//! command shows. See `tagapp_engine::pagecheck`.

use std::path::Path;

use tagapp_engine::pagecheck::{EngineNames, PageNames, check, menu_ids};

use super::monitor::{UiCommand, UiQuery};
use super::view::menus_json;
use crate::model::commands::{ALL_COMMANDS, command_name};

/// Names the engine accepts that the page never uses, and why.
const ENGINE_ONLY: &[(&str, &str)] = &[];

#[test]
fn page_and_engine_agree() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui");
    let page = PageNames::scan(&ui).expect("the page's scripts");
    let engine = EngineNames {
        commands: UiCommand::ALL
            .iter()
            .map(|c| c.name())
            .chain(ALL_COMMANDS.iter().map(|c| command_name(*c)))
            .collect(),
        queries: UiQuery::ALL.iter().map(|q| q.name()).collect(),
        menu_ids: menu_ids(&menus_json()),
        engine_only: ENGINE_ONLY.to_vec(),
    };
    let problems = check(&page, &engine);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
