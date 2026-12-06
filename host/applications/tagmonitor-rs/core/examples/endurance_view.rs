//! Prints the Run Time summary (the state's `config.endurance`) for a tag
//! type's default configuration, as JSON, with no tag attached and the
//! session's default assumptions: the sample `ui/mock-engine.js` shows.
//!
//! ```sh
//! cargo run -p tagmonitor-core --example endurance_view -- PRESTAG
//! ```

use tagcore::configshape::ConfigShape;
use tagcore::proto::TagType;
use tagmonitor_core::model::endurance::{Assumptions, summarize};

/// Prints the summary for the tag type named on the command line (BITTAG_LE
/// by default) at the clock `form_view` uses, so the output does not change
/// from run to run.
fn main() {
    let name = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "BITTAG_LE".into());
    let Some(tag_type) = TagType::from_str_name(&name) else {
        eprintln!("unknown tag type {name}");
        std::process::exit(2);
    };
    let Some(config) = ConfigShape::default_config(tag_type) else {
        eprintln!("{name} has no default configuration");
        std::process::exit(1);
    };
    // 2026-10-08 12:22:03 UTC, the probe cases' clock.
    let now = 1_791_460_923;
    let summary = summarize(&config, tag_type, None, None, &Assumptions::default(), now);
    println!(
        "{}",
        serde_json::to_string_pretty(&summary.view()).expect("JSON")
    );
}
