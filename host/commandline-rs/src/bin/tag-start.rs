//! `tag-start`: program a configuration into an IDLE tag and start it.
//!
//! Port of `host/commandline/tag-start.cc`. Waits for the tag to report a
//! definite state, optionally syncs its clock (`--set-rtc`), then starts from
//! the configuration the tag already holds. `--config` replaces it with a
//! JSON file, or with `--merge` overlays the file using
//! [`ConfigShape::merge`]: only fields the tag supports and the file speaks
//! for are copied, zeros included. `--start-now` forces `start_delay` to 0.
//! Firmware with synchronous commands answers the start with the state it
//! reached, which is taken as the result. Older firmware only queues it, so
//! the tool then polls until the tag leaves IDLE and prints the resulting
//! status, since that acknowledgement is not proof the tag started.
//!
//! Exits 0 when the tag reached RUNNING or CONFIGURED, was already in one of
//! them (no start is sent), or accepted the start but answered no status read
//! within `--start-timeout` (reported as "not confirmed"); 1 otherwise.
//!
//! Before the start it prints the endurance estimate for the configuration
//! it is about to send (`tagcore::endurance`, as Tag Monitor's Run Time
//! summary): the current, the battery and storage days, and the verdict
//! against the schedule, for the tag's own firmware target, else its type's
//! default target. `--cell` picks the cell (default: the target's own) and
//! `--activity` the activity level (10, 15 or 20 percent; default 20). When
//! the estimate ends the run before the schedule does, a warning goes to
//! stderr; with `--require-endurance` the tool then refuses to start and
//! exits 1, for scripted programming stations.
//!
//! Usage: `tag-start [-d] [-b BUS:DEVICE] [-c|--config FILE [--merge]]
//! [--set-rtc] [--start-now] [--cell ID] [--activity PCT]
//! [--require-endurance] [--start-timeout S] [--settle-timeout S]`
//! (both timeouts default to 10 s; status is polled once a second). The
//! configuration actually sent is printed as protobuf text before the
//! start. A non-IDLE tag other than RUNNING or CONFIGURED is refused with
//! exit 1, as is `--set-rtc` on a tag that is not IDLE. Option errors exit 2
//! (clap). Every failure is explained on stderr; stdout carries the
//! configuration and the final `State:` line.
//!
//! # Hardware side effects
//!
//! The attach resets the tag. `--set-rtc` overwrites its clock with the
//! host's. The start writes the configuration to the tag and begins a run
//! (CONFIGURED until `start_delay` elapses, then RUNNING), which the tool
//! does not end: the tag is left running when it exits. After an accepted
//! start, library link errors are silenced unless `--debug`, because a tag
//! whose next state sleeps at once drops the debug link.
//!
//! This does not erase a previous log: a tag holding data is FINISHED or
//! ABORTED, not IDLE, and must be reset with `tag-reset` first.

use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use clap::Parser;
use log::LevelFilter;
use tag_tools::{
    BaseArgs, exit_on_interrupt, init_logging, select_base, set_log_level, state_name,
};
use tagcore::Tag;
use tagcore::configshape::ConfigShape;
use tagcore::endurance::{self, ActivityLevel, Inputs, Spread, duration_text, range_text};
use tagcore::proto::{self, Config, Status, TagInfo, TagState, TagType};

/// start a configured tag and print the resulting status
#[derive(Parser)]
#[command(name = "tag-start")]
struct Cli {
    /// The shared `--debug` and `--base` options.
    #[command(flatten)]
    base: BaseArgs,

    /// Program this protobuf-JSON configuration before starting
    #[arg(short, long, value_name = "FILE")]
    config: Option<String>,

    /// Overlay --config onto the tag's stored configuration rather than
    /// replacing it: only fields the tag supports are copied
    #[arg(long)]
    merge: bool,

    /// Synchronize the tag clock from the host before starting
    #[arg(long)]
    set_rtc: bool,

    /// Force start_delay to zero so collection begins immediately
    #[arg(long)]
    start_now: bool,

    /// Cell the board is assembled with, by its id in
    /// embedded/tags/common/cells.toml, for the endurance estimate
    /// (default: the target's default cell)
    #[arg(long, value_name = "ID")]
    cell: Option<String>,

    /// Percent of the time the animal is active, for the endurance estimate
    #[arg(long, default_value = "20", value_parser = ["10", "15", "20"], value_name = "PCT")]
    activity: String,

    /// Refuse to start (exit 1) when the endurance estimate ends the run
    /// before the schedule does
    #[arg(long)]
    require_endurance: bool,

    /// Seconds to wait for the tag to leave IDLE after the start is accepted.
    /// Start is posted, not performed: the state machine acts on it later, so
    /// a status read straight afterwards can still say IDLE
    #[arg(long, default_value_t = 10, value_name = "SECONDS")]
    start_timeout: u64,

    /// Seconds to wait after attach for the tag to report a definite state.
    /// Attach connects under reset, so the first status can legitimately be
    /// STATE_UNSPECIFIED while the tag boots
    #[arg(long, default_value_t = 10, value_name = "SECONDS")]
    settle_timeout: u64,
}

/// Interval between status polls while settling and while waiting for the
/// tag to leave IDLE.
const POLL: Duration = Duration::from_secs(1);

/// Loads a Config from a protobuf-JSON file: replacing `cfg`, or with
/// `merge` overlaying only the fields the tag supports and the file speaks
/// for ([`ConfigShape::for_file`], so a stated zero is copied).
fn load_config_json(path: &str, cfg: &mut Config, merge: bool) -> Result<(), String> {
    let text =
        std::fs::read_to_string(path).map_err(|_| format!("Cannot open config file: {path}"))?;
    let parsed: Config =
        proto::from_json(&text).map_err(|e| format!("Config JSON did not parse: {e}"))?;
    if merge {
        let file_shape =
            ConfigShape::for_file(&text).map_err(|e| format!("Config JSON did not parse: {e}"))?;
        let tag_type = TagType::try_from(cfg.tag_type).unwrap_or(TagType::TagUnspecified);
        ConfigShape::for_tag(tag_type).merge(cfg, &parsed, &file_shape);
    } else {
        *cfg = parsed;
    }
    Ok(())
}

/// Polls status until the tag reports a state other than STATE_UNSPECIFIED,
/// which it can legitimately report while booting after the attach reset.
fn settle(tag: &Tag, timeout_s: u64) -> Result<Status, String> {
    let tries = timeout_s.max(1);
    for _ in 0..tries {
        let status = tag
            .status()
            .map_err(|_| format!("GetStatus failed: {}", tag.debug_message()))?;
        if status.state != TagState::StateUnspecified as i32 {
            return Ok(status);
        }
        sleep(POLL);
    }
    Err(format!(
        "tag still reports STATE_UNSPECIFIED after {timeout_s} s; it is not merely settling"
    ))
}

/// Prints the endurance estimate for `cfg` and returns its warning, if the
/// run ends before the schedule does.
///
/// The target is the one `info.source_path` names, else the default target
/// of `cfg`'s tag type. No data, an unknown cell, or no target at all is
/// printed and gives no warning: the estimate informs, and only
/// `--require-endurance` makes its warning binding.
fn endurance_report(cli: &Cli, info: Option<&TagInfo>, cfg: &Config) -> Option<String> {
    let tag_type = TagType::try_from(cfg.tag_type).unwrap_or(TagType::TagUnspecified);
    let target = info
        .and_then(|i| endurance::for_source_path(&i.source_path))
        .or_else(|| endurance::default_for_type(tag_type));
    let Some(target) = target else {
        println!(
            "Endurance: no endurance data for {}",
            tag_type.as_str_name()
        );
        return None;
    };
    let activity = ActivityLevel::ALL
        .into_iter()
        .find(|a| a.percent().to_string() == cli.activity)
        .unwrap_or_default();
    let now = chrono::Utc::now().timestamp();
    let inputs = Inputs {
        cell: cli.cell.as_deref(),
        activity,
        now_epoch_s: now,
        tag_layout_version: None,
    };
    let e = match target.estimate(cfg, &inputs) {
        Ok(e) => e,
        Err(why) => {
            println!("Endurance: {why}");
            return None;
        }
    };
    let figure = |r: &Result<Spread, endurance::Withheld>| match r {
        Ok(days) => duration_text(*days),
        Err(why) => format!("not estimated ({why})"),
    };
    let current = match &e.running_ua {
        Ok(i) => range_text(i.low, i.high, "uA"),
        Err(why) => format!("not estimated ({why})"),
    };
    let assumed = match e.activity {
        Some(a) => format!("{}, {}% active", e.cell.name, a.percent()),
        None => e.cell.name.clone(),
    };
    println!("Endurance ({}, {assumed}):", e.target);
    println!("  current while logging: {current}");
    println!(
        "  battery: {} (an upper bound: nominal capacity)",
        figure(&e.energy_days)
    );
    println!(
        "  storage: {}{}",
        figure(&e.storage_days),
        e.storage_limit
            .as_ref()
            .map(|l| format!(", {l}"))
            .unwrap_or_default()
    );
    println!("  {}", e.verdict_text().0);
    for note in &e.notes {
        println!("  {note}");
    }
    e.start_warning()
}

/// Prints `message` to stderr and returns exit status 1.
fn fail(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}

/// Attaches, settles, optionally sets the clock, starts an IDLE tag with the
/// chosen configuration and polls until it leaves IDLE.
fn main() -> ExitCode {
    tag_tools::restore_sigpipe();
    let cli = Cli::parse();
    init_logging(&cli.base);

    let tag = Tag::new();
    let dev = select_base::<Cli>(&tag, &cli.base);
    if !tag.attach(&dev) {
        return fail("Attach failed");
    }
    exit_on_interrupt();

    // Read status before syncing the clock: the firmware accepts set_rtc
    // only in IDLE, and rejects one sent as the first request after attach.
    let mut status = match settle(&tag, cli.settle_timeout) {
        Ok(status) => status,
        Err(message) => return fail(message),
    };
    let idle = TagState::Idle as i32;

    if cli.set_rtc {
        if status.state != idle {
            return fail(format!(
                "SetRtc skipped: tag is {}, the tag accepts a clock sync only when IDLE",
                state_name(status.state)
            ));
        }
        if tag.set_rtc().is_err() {
            let why = tag.debug_message();
            return fail(if why.is_empty() {
                "SetRtc failed".to_owned()
            } else {
                format!("SetRtc failed: {why}")
            });
        }
        println!("RTC synchronized");
    }

    let mut start_attempted = false;
    let mut start_failed = false;
    // The state the start reply reports, from synchronous firmware.
    let mut confirmed = false;
    if status.state == idle {
        // Starting from a default config would run settings nobody chose.
        let mut cfg = match tag.config() {
            Ok(cfg) => cfg,
            Err(_) => return fail(format!("GetConfig failed: {}", tag.debug_message())),
        };
        if let Some(path) = &cli.config
            && let Err(message) = load_config_json(path, &mut cfg, cli.merge)
        {
            return fail(message);
        }
        if cli.start_now {
            cfg.start_delay = 0;
        }
        print!(
            "Starting with configuration:\n{}",
            proto::debug_string(&cfg)
        );
        let info = tag.tag_info().ok();
        if let Some(warning) = endurance_report(&cli, info.as_ref(), &cfg) {
            if cli.require_endurance {
                return fail(format!("Start refused (--require-endurance): {warning}"));
            }
            eprintln!("Warning: {warning}");
        }
        start_attempted = true;
        if let Ok(reply) = tag.start(&cfg) {
            if let Some(s) = reply {
                status = s;
                confirmed = true;
            }
            // From here the tag may leave the debug link at any moment (a tag
            // whose next state sleeps at once must), so the link errors
            // tagcore would log are expected; keep them unless --debug.
            if !cli.base.debug {
                set_log_level(LevelFilter::Off);
            }
        } else {
            start_failed = true;
            let message = tag.debug_message();
            // On stderr, with the other failures: a script that reports a
            // failed start reads stderr, and saw nothing when this was on
            // stdout (an aborted UIUCTag start on 2026-11-04).
            if message.is_empty() {
                eprintln!("Start failed");
            } else {
                eprintln!("Start failed: {message}");
            }
        }
    } else if status.state == TagState::Running as i32
        || status.state == TagState::Configured as i32
    {
        println!("Start skipped: tag is already {}", state_name(status.state));
    } else {
        // A skipped start is not a success for a tool whose job is to start.
        eprintln!(
            "Start skipped: tag is {}; a start is accepted only in IDLE",
            state_name(status.state)
        );
        println!("State: {}", state_name(status.state));
        return ExitCode::FAILURE;
    }

    if start_attempted && start_failed {
        // The tag refused the start ("Start failed" above).
        println!("Last known state: {}", state_name(status.state));
        return ExitCode::FAILURE;
    }

    // Older firmware answers the start when it is accepted and acts on it
    // later, so poll until the tag has left IDLE. A failed read is not a
    // reason to stop: it is a tag that did not answer in time, which is what
    // the remaining tries are for. A synchronous reply needs no poll.
    let tries = if confirmed {
        0
    } else if start_attempted {
        cli.start_timeout.max(1)
    } else {
        1
    };
    let mut read_ok = confirmed;
    for _ in 0..tries {
        match tag.status() {
            Ok(s) => {
                status = s;
                read_ok = true;
                if !start_attempted || status.state != idle {
                    break;
                }
            }
            // A read that fails after one that still said IDLE is the normal
            // case for a tag that sleeps as soon as it starts (UIUCTag): to
            // sleep it gives up its debug interface, so later reads fail. The
            // last read decides, so this ends as "not confirmed" and exit 0,
            // as the C++ does (host/docs/src/cli/tag-start.md).
            Err(_) => read_ok = false,
        }
        sleep(POLL);
    }

    if !read_ok && start_attempted {
        println!(
            "Start accepted, but no status read succeeded in {} s, so the tag's new state was \
             not confirmed",
            cli.start_timeout
        );
        println!(
            "State: not confirmed (last read: {})",
            state_name(status.state)
        );
        return ExitCode::SUCCESS;
    }
    if !read_ok {
        eprintln!("GetStatus failed: {}", tag.debug_message());
        println!("Last known state: {}", state_name(status.state));
        return ExitCode::FAILURE;
    }
    if start_attempted && status.state == idle {
        eprintln!(
            "Tag did not leave IDLE within {} s of the start being accepted",
            cli.start_timeout
        );
        println!("State: {}", state_name(status.state));
        return ExitCode::FAILURE;
    }
    println!("State: {}", state_name(status.state));
    // Leaving IDLE is not the same as having started: a start that fails in
    // device setup goes IDLE -> ABORTED.
    if start_attempted
        && status.state != TagState::Running as i32
        && status.state != TagState::Configured as i32
    {
        return fail(format!(
            "Start did not lead to RUNNING or CONFIGURED: {}",
            state_name(status.state)
        ));
    }
    ExitCode::SUCCESS
}
