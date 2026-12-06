//! `tag-endurance`: what a configuration implies for a tag's run time, with
//! no tag attached.
//!
//! Reads a configuration file (the protobuf JSON Tag Monitor saves) and
//! prints the estimate `tagcore::endurance` makes from the firmware target's
//! `endurance.toml`, built into this program: the current while logging,
//! how long the battery and the storage last, and the verdict against the
//! schedule. It is Tag Monitor's Run Time summary and `tag-start`'s report,
//! for a file.
//!
//! The target is `--target`, else the default target of the file's
//! `tag_type`. `--cell` picks the cell (default: the target's own),
//! `--activity` the activity level: 10, 15 or 20 percent of the time active
//! (default 20), or `still`, the bench's case, which the release check
//! qualifies against. `--now` fixes the time the schedule is read against
//! (seconds since the epoch; default the clock). `--json` prints the report
//! as JSON (`tag_tools::endurance::report_json`) for scripts.
//!
//! Exits 0 when it printed an estimate; 1 when the file cannot be read or
//! parsed, names no tag type with a target, the target has no data, or the
//! cell is not one the target takes, each explained on stderr; 2 on an option
//! error (clap). Touches no hardware.
//!
//! Usage: `tag-endurance -c FILE [--target NAME] [--cell ID]
//! [--activity still|10|15|20] [--now EPOCH] [--json]`

use std::process::ExitCode;

use clap::Parser;
use tagcore::endurance::{self, ActivityLevel, Inputs};
use tagcore::proto::{self, Config, TagType};

/// print what a configuration implies for a tag's battery and storage life
#[derive(Parser)]
#[command(name = "tag-endurance")]
struct Cli {
    /// Configuration file, in the protobuf JSON Tag Monitor saves
    #[arg(short, long, value_name = "FILE")]
    config: String,

    /// Firmware target to estimate for, such as PresTag or IMUTagNandBmp581
    /// (default: the tag type's default target)
    #[arg(long, value_name = "NAME")]
    target: Option<String>,

    /// Cell the board is assembled with, by its id in
    /// embedded/tags/common/cells.toml (default: the target's default cell)
    #[arg(long, value_name = "ID")]
    cell: Option<String>,

    /// Percent of the time the animal is active, or `still` for a tag on a
    /// still bench
    #[arg(long, default_value = "20", value_parser = ["still", "10", "15", "20"], value_name = "PCT")]
    activity: String,

    /// The time to read the schedule against, seconds since the epoch
    /// (default: now)
    #[arg(long, value_name = "EPOCH")]
    now: Option<i64>,

    /// Print the report as JSON
    #[arg(long)]
    json: bool,
}

/// Prints `message` to stderr and returns exit status 1.
fn fail(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}

/// Reads the configuration, picks the target, estimates and prints.
fn main() -> ExitCode {
    tag_tools::restore_sigpipe();
    let cli = Cli::parse();

    let text = match std::fs::read_to_string(&cli.config) {
        Ok(t) => t,
        Err(e) => return fail(format!("Cannot read {}: {e}", cli.config)),
    };
    let config: Config = match proto::from_json(&text) {
        Ok(c) => c,
        Err(e) => {
            return fail(format!(
                "{} did not parse as a configuration: {e}",
                cli.config
            ));
        }
    };
    let tag_type = TagType::try_from(config.tag_type).unwrap_or(TagType::TagUnspecified);

    let target = match &cli.target {
        Some(name) => match endurance::target(name) {
            Some(t) => t,
            None => return fail(format!("No endurance file for target {name}")),
        },
        None => match endurance::default_for_type(tag_type) {
            Some(t) => t,
            None => {
                return fail(format!(
                    "No endurance data for {}: name the tag type in the file, or pass --target",
                    tag_type.as_str_name()
                ));
            }
        },
    };

    let activity = if cli.activity == "still" {
        ActivityLevel::Still
    } else {
        ActivityLevel::ALL
            .into_iter()
            .find(|a| a.percent().to_string() == cli.activity)
            .unwrap_or_default()
    };
    let inputs = Inputs {
        cell: cli.cell.as_deref(),
        activity,
        now_epoch_s: cli.now.unwrap_or_else(|| chrono::Utc::now().timestamp()),
        tag_layout_version: None,
    };
    let estimate = match target.estimate(&config, &inputs) {
        Ok(e) => e,
        Err(why) => return fail(why),
    };

    if cli.json {
        let report = tag_tools::endurance::report_json(target, &estimate);
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    } else {
        print!("{}", tag_tools::endurance::report_text(&estimate));
    }
    ExitCode::SUCCESS
}
