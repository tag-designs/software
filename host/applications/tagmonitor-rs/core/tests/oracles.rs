//! The command and start-check oracles: committed tables the rules must
//! print exactly.
//!
//! The expected files are in `tests/data/`. They began as what
//! `qtmonitor --check-*` printed, which proved the port equivalent; since
//! qtmonitor's retirement they are this crate's own. A change to a rule
//! changes its table here, with an entry in `expected-differences.md`.

use std::fs;
use std::path::PathBuf;

use tagmonitor_core::model::commands::action_state_table;
use tagmonitor_core::model::startchecks::start_check_table;

/// A file in `tests/data/`.
fn qtmon_test_file(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The command rule, against action-states.txt.
#[test]
fn action_states_match_qtmonitor() {
    assert_eq!(action_state_table(), qtmon_test_file("action-states.txt"));
}

/// The start checks, against start-checks.txt.
#[test]
fn start_checks_match_qtmonitor() {
    assert_eq!(start_check_table(), qtmon_test_file("start-checks.txt"));
}
