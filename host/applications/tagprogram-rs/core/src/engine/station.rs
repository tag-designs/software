//! The station: qtprogram's `Station` (`station.cpp`), ported.
//!
//! Eight checks gate programming; the base and the tag are found, attached
//! and polled; the firmware, tag type and record are chosen; prompts ask the
//! UI for decisions. Texts and rules are qtprogram's except where the
//! contract says otherwise (probe-rs instead of STM32_Programmer_CLI).
//!
//! # State and ownership
//!
//! One [`Station`] holds all of the engine's state and is owned by the
//! engine thread (the toolkit's loop, started by `super::spawn`). Its methods run only there. Work that would
//! block that thread for seconds -- listing and downloading releases, the
//! SWD connect check, programming and the flash read-back -- runs through
//! [`Station::spawn_work`], whose result comes back as a [`Done`]
//! closure, so no state is ever touched off the engine thread. A worker
//! that owns the base sets [`Station::worker_busy`] so that nothing else
//! opens the ST-LINK meanwhile.
//!
//! Monitor traffic to the tag (`tagcore::Tag`: attach, status, stop, erase,
//! SetRtc, self-tests) is synchronous and runs on the engine thread, as on
//! qtprogram's GUI thread.
//!
//! # Attaching resets the tag
//!
//! Both the SWD connect check (`tagprobe::connect_check`) and the monitor
//! attach go through reset, so every [`Station::attach`] ends whatever the
//! tag was doing. The engine never attaches on its own unless the user
//! turned on automatic attach; with it off, the SWD row asks the user to
//! press Attach and says that it resets the tag.
//!
//! # Files
//!
//! This file holds the types, the station's construction, its
//! infrastructure (checks, workers, prompts, timers, settings), the command
//! and query dispatch and start-up. The rest of `Station` is in further
//! `impl Station` blocks, one per concern:
//!
//! - `station/attach.rs`: the base and the tag -- finding a base,
//!   attaching, the status poll, the supply check, and the tag row's
//!   buttons;
//! - `station/firmware.rs`: the release catalog, choosing firmware and the
//!   tag type, loading the image, and the Firmware check;
//! - `station/record.rs`: the record file and the Record check;
//! - `station/program.rs`: the programming gate and the Program dialog's
//!   preview and label checks.
//!
//! The programming session (`session.rs`) adds the program/retest step
//! machine in the same way; the view (`view.rs`) adds `view_state`, which
//! reads these fields to build the contract's JSON. See `design/engine.md`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{error, info, warn};
use serde_json::{Value, json};
use tagapp_engine::arg::{self, ArgError};
use tagapp_engine::{EngineState, Poster, Prompts, Ready, query_error, set_log_level};
use tagcore::proto::{Status, TagInfo, TagState, TestResult};
use tagcore::{Tag, UsbDev};
use tagprobe::{Connect, DEV_L432, DEV_U375};

use super::session::{SessionState, Step};
use super::{Done, EngineConfig};
use crate::model::catalog::Catalog;
use crate::model::image::FirmwareImage;
use crate::model::record::RecordLog;
use crate::model::settings::{self as key, Settings};

mod attach;
mod firmware;
mod program;
mod record;

tagapp_engine::names! {
    /// The commands the page sends; see the UI-engine contract.
    pub(crate) enum UiCommand {
        /// The page has loaded, or reloaded: the first one starts the station; every one resends the view state.
        Ready = "ready",
        /// The answer to the front prompt.
        Answer = "answer",
        /// A window close or Cmd-Q: quits, or asks first while a tag is being programmed.
        Quit = "quit",
        /// An item from the firmware list (a `release:` or `file:` id).
        ChooseFirmware = "choose_firmware",
        /// Program a local ELF file.
        ChooseFile = "choose_file",
        /// The tag type to program.
        ChooseTarget = "choose_target",
        /// Station > Refresh Firmware Releases.
        RefreshReleases = "refresh_releases",
        /// The Attach button.
        Attach = "attach",
        /// The Next Tag button.
        NextTag = "next_tag",
        /// The tag row's Stop button.
        StopTag = "stop_tag",
        /// The tag row's Erase button, once the page has confirmed it.
        EraseTag = "erase_tag",
        /// The Sync button.
        SyncClock = "sync_clock",
        /// Program the attached tag with this label, after the Program dialog.
        Program = "program",
        /// Retest the attached tag with this label, after the Retest dialog.
        Retest = "retest",
        /// The session's Retry button.
        RetryConnect = "retry_connect",
        /// The session's Cancel (or Give Up) button.
        CancelSession = "cancel_session",
        /// Station > Attach Automatically.
        SetAutoAttach = "set_auto_attach",
        /// Station > Choose Base...
        ListBases = "list_bases",
        /// Station > Choose Record File...
        ChooseRecord = "choose_record",
        /// The log pane's level.
        SetLogLevel = "set_log_level",
        /// Save Error Log: write the page's text to a file.
        SaveText = "save_text",
    }
}

tagapp_engine::names! {
    /// The queries the page asks; see the UI-engine contract.
    pub(crate) enum UiQuery {
        /// What the Program dialog shows, or why it cannot open.
        ProgramPreview = "program_preview",
        /// Warnings about the label as typed.
        LabelNotes = "label_notes",
        /// The warning when the record holds the label for another tag, or null.
        LabelConflict = "label_conflict",
        /// The last label recorded for the attached tag.
        RetestDefaultLabel = "retest_default_label",
        /// Help > About.
        About = "about",
        /// Help > User Guide's URL.
        UserGuideUrl = "user_guide_url",
        /// The menu bar.
        Menus = "menus",
    }
}

/// The STM32L432's absolute maximum VDD, in volts. A higher supply on an
/// L432 fails the Supply check and so blocks programming (qtprogram's
/// `kL432MaxVolts`). The U375 boards run from 3.7 V and are not limited.
const L432_MAX_VOLTS: f32 = 3.6;
/// The supply, in volts, below which the Supply check warns that
/// programming may fail. A warning only: it does not block programming.
const LOW_VOLTS: f32 = 1.8;
/// Consecutive failed status polls after which the tag is forgotten and
/// the user is asked to attach again.
const MISSED_POLLS: u32 = 5;
/// Monitor attach attempts after a successful SWD connect check. The
/// ST-LINK can still be held for a moment after probe-rs lets it go (on
/// macOS the first open fails), so an attach that reached nothing is retried.
const ATTACH_TRIES: u32 = 10;
/// The wait between monitor attach attempts.
const ATTACH_RETRY: Duration = Duration::from_millis(200);
/// The tag clock offset, in seconds, beyond which the view shows the clock
/// in amber with "(press Sync)".
pub(crate) const CLOCK_TOLERANCE_S: f64 = 2.0;
/// How often USB is listed for a base while none is found.
const BASE_POLL: Duration = Duration::from_millis(1000);
/// How often an attached tag's status is read while no session runs.
const STATUS_POLL: Duration = Duration::from_millis(400);
/// How long a tag may go without a host request and still be assumed awake.
///
/// UIUCTags with fw-v0.6 or earlier end the monitor session 5 s after the
/// last host request (their session clock switch ran the tick 12x fast) and
/// an IDLE one then shuts down; other tags allow 60 s. Shut down, a tag
/// answers no SWD access until it is reset. The status poll is what keeps an
/// attached tag awake, so a gap at least this long means it may be asleep.
/// See `docs/shared/monitor-interface.md`.
const TAG_QUIET_SLEEP: Duration = Duration::from_secs(4);

/// The station checks, in display order.
///
/// The discriminant indexes [`Station::checks`] and [`CHECK_NAMES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check {
    /// The programming path: always OK, reporting the probe-rs version (there
    /// is no external programmer to find, unlike qtprogram's
    /// STM32_Programmer_CLI).
    Programmer = 0,
    /// The USB base (ST-LINK): found, chosen and identified (`F6 99`).
    Base,
    /// The SWD connect check: the part's device id and name, or why it
    /// failed.
    Swd,
    /// The target voltage the ST-LINK measured, against the part's limits.
    Supply,
    /// The tag's firmware: its board and commit when it answers the monitor,
    /// else a warning that it is blank or in its bootloader.
    Tag,
    /// The tag's monitor state, and whether programming would lose a log or
    /// stop a deployment.
    TagState,
    /// The chosen image: downloaded, for this tag type and part, and
    /// qualified.
    Firmware,
    /// The record CSV: open and writable, with its row count.
    Record,
}

/// The checks' names as the view shows them, indexed by [`Check`].
pub(crate) const CHECK_NAMES: [&str; 8] = [
    "Programmer",
    "Base",
    "SWD",
    "Supply",
    "Tag",
    "Tag state",
    "Firmware",
    "Record",
];

/// A check's level: the light the view shows beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    /// Not decided yet, or waiting on something (grey).
    Pending,
    /// Passed (green).
    Ok,
    /// Passed with a caveat the user should read (amber). A warning never
    /// blocks programming; [`Station::can_program`] requires Programmer,
    /// Base, SWD and Record to be OK and Supply and Firmware not to fail.
    Warn,
    /// Failed (red).
    Fail,
}

impl Level {
    /// The level's name in the view state: `pending`, `ok`, `warn` or `fail`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Level::Pending => "pending",
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Fail => "fail",
        }
    }
}

/// One check's state: a level and the final text the view shows.
#[derive(Debug, Clone)]
pub(crate) struct CheckStatus {
    /// The light.
    pub level: Level,
    /// The text beside it, final; empty while pending with nothing to say.
    pub text: String,
}

/// A question for the UI (`state.prompt`), queued in [`Station::prompts`].
///
/// The view sends the front one with its id; the page answers it with
/// `answer {id, button, index?, path?}`, applied by [`Station::answer`].
#[derive(Debug)]
pub(crate) enum PromptKind {
    /// A message box with OK.
    Alert {
        /// The box's title.
        title: String,
        /// The message.
        text: String,
        /// `warning` or `info`.
        style: &'static str,
    },
    /// First run: attach automatically? `ok` is Yes.
    AutoAttach,
    /// Which record file to use: `default`, or `open` or `create` with a
    /// `path`.
    RecordFile {
        /// The default record path, offered first.
        default_path: PathBuf,
        /// Whether a file is already there.
        exists: bool,
    },
    /// Which of several bases to use: `ok` with the `index` of one.
    ChooseBase {
        /// The text above the list.
        label: &'static str,
        /// The bases as listed, in the list's order, so the answer's index
        /// names the base the operator saw: one plugged or unplugged while
        /// the prompt was open cannot shift the choice.
        bases: Vec<UsbDev>,
        /// The index preselected: the saved base's, else 0.
        current: usize,
    },
    /// The window was closed while a tag is being programmed: `quit` quits
    /// anyway; anything else keeps programming.
    ConfirmQuit,
}

/// Station state, owned by the engine thread.
///
/// qtprogram's `Station` plus the parts of its `MainWindow` that held state
/// (the batch counts, the last result, the outstanding dialog). The session
/// (`session.rs`) and the view (`view.rs`) are further `impl` blocks on this
/// type. See the module documentation for the threading rules.
pub(crate) struct Station {
    /// Where files live, from [`super::spawn`].
    pub(crate) cfg: EngineConfig,
    /// The engine thread's own channel, for [`Self::spawn_work`] results and
    /// for the deferred record open in [`Self::begin_checks`].
    tx: Poster<Done>,
    /// The settings file, written through at every change.
    pub(crate) settings: Settings,
    /// The release catalog. Shared with the workers that refresh it and
    /// download into it; the engine thread re-`load`s it when they finish.
    pub(crate) catalog: Arc<Catalog>,
    /// A catalog refresh (the GitHub listing) is running on a worker.
    pub(crate) refreshing: bool,
    /// Why the last refresh failed, shown by the Firmware check when the
    /// chosen release is not cached.
    pub(crate) refresh_error: Option<String>,
    /// The release being downloaded on a worker, if any; one at a time.
    pub(crate) fetching: Option<String>,
    /// Why each failed download failed, by release tag, until it is retried.
    pub(crate) fetch_errors: HashMap<String, String>,

    /// The eight checks, indexed by [`Check`].
    pub(crate) checks: Vec<CheckStatus>,
    /// The chosen base as last found on USB. Its bus address can change on a
    /// replug; [`Self::find_base`] re-finds it by serial.
    pub(crate) base: Option<UsbDev>,
    /// The base's `F6 99` identity string (`key=value;...`), or `None` for an
    /// older base firmware that does not answer it; picks the probe
    /// [`Driver`](tagprobe::Driver).
    pub(crate) base_identity: Option<String>,
    /// A base has been chosen and is usable.
    pub(crate) have_base: bool,
    /// The last successful SWD connect check: part, device id and target
    /// voltage. Cleared by Next Tag and by a failed check.
    pub(crate) connect: Option<Connect>,
    /// The monitor link to the tag, through the base.
    pub(crate) tag: Tag,
    /// The attached tag's `TagInfo` (UUID, commit, board), while its
    /// firmware answers.
    pub(crate) info: Option<TagInfo>,
    /// The last status read from the tag.
    pub(crate) status: Option<Status>,
    /// The tag clock minus the host clock at the last status read, in
    /// seconds.
    pub(crate) offset: Option<f64>,
    /// Consecutive failed status polls (see [`MISSED_POLLS`]).
    missed: u32,
    /// When the tag last answered a status read; `None` when no tag is
    /// attached. See [`TAG_QUIET_SLEEP`].
    last_answer: Option<Instant>,
    /// The next monitor attach attempt and the tries left, while attaching.
    attach_retry: Option<(Instant, u32)>,
    /// The next USB listing, while no base is found.
    base_poll: Option<Instant>,
    /// The next status poll, while a tag is attached and no session runs.
    status_poll: Option<Instant>,
    /// A worker owns the base (connect check, programming, read-back). While it
    /// is set nothing else opens the ST-LINK: polls, attaches and Choose Base
    /// wait.
    pub(crate) worker_busy: bool,

    /// The loaded image for the chosen release and tag type, or file.
    pub(crate) image: Option<FirmwareImage>,
    /// The tag type (a release target name such as `BitTag`); empty for
    /// none.
    pub(crate) target: String,
    /// [`Self::target`] came from the attached tag rather than the user.
    pub(crate) target_detected: bool,
    /// The open record CSV.
    pub(crate) record: Option<RecordLog>,
    /// The last label programmed or retested, shown when the attached tag
    /// has none recorded and offered by the Program dialog.
    pub(crate) last_label: String,
    /// Rows recorded OK since the app started (the batch line).
    pub(crate) ok_count: u32,
    /// Rows recorded not OK since the app started.
    pub(crate) failed_count: u32,
    /// The last session's result line and whether it was OK (`None`: no
    /// result to show). Cleared by Next Tag and by starting a session.
    pub(crate) result: (String, Option<bool>),

    /// The current or last session. It stays after the session ends, so its
    /// message stays on the step line until Next Tag.
    pub(crate) session: Option<SessionState>,
    /// Questions waiting for the UI, oldest first; the front one is shown.
    pub(crate) prompts: Prompts<PromptKind>,
    /// The engine has agreed to quit: the loop sends [`super::Event::Exit`]
    /// and the shell closes the window.
    pub(crate) exit: bool,
    /// The `ready` guard: the first `ready` starts the station, every one
    /// resends the whole view state.
    ready: Ready,
    /// [`Self::begin_checks`] has run; it runs once.
    checks_begun: bool,
}

/// The toolkit's engine loop runs a `Station` (see [`super::spawn`]).
impl EngineState for Station {
    type Msg = Done;

    /// [`Station::command`].
    fn command(&mut self, cmd: &str, args: &Value) {
        Station::command(self, cmd, args);
    }

    /// [`Station::query`].
    fn query(&mut self, name: &str, args: &Value) -> Value {
        Station::query(self, name, args)
    }

    /// [`Station::view_state`].
    fn view_state(&mut self) -> Value {
        Station::view_state(self)
    }

    /// Applies a worker's result or progress to the station.
    fn message(&mut self, done: Done) {
        done(self);
    }

    /// [`Station::next_deadline`].
    fn next_deadline(&self) -> Option<Instant> {
        Station::next_deadline(self)
    }

    /// [`Station::fire_timers`].
    fn fire_timers(&mut self, now: Instant) {
        Station::fire_timers(self, now);
    }

    /// True once after each `ready`.
    fn take_republish(&mut self) -> bool {
        self.ready.take_republish()
    }

    /// True once after the engine agreed to quit.
    fn take_exit(&mut self) -> bool {
        std::mem::take(&mut self.exit)
    }
}

/// Milliseconds since the Unix epoch, now; 0 if the clock is before it.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The protobuf name of a tag state, as `TagState_Name` gives it, or the
/// number for a value this build does not know.
pub(crate) fn state_name(state: i32) -> String {
    TagState::try_from(state)
        .map(|s| s.as_str_name().to_owned())
        .unwrap_or_else(|_| state.to_string())
}

/// The protobuf name of a test result, as `TestResult_Name` gives it, or
/// the number for a value this build does not know.
pub(crate) fn test_name(result: i32) -> String {
    TestResult::try_from(result)
        .map(|s| s.as_str_name().to_owned())
        .unwrap_or_else(|_| result.to_string())
}

/// The family an image's flash page size implies: 4 KB pages are the
/// STM32U375, anything else the STM32L432.
pub(crate) fn mcu_for_page(page_size: u32) -> &'static str {
    if page_size == 4096 {
        "STM32U375"
    } else {
        "STM32L432"
    }
}

/// The family name for an SWD device id, for the Firmware check's
/// mismatch text.
fn mcu_for_device(device_id: u16) -> &'static str {
    match device_id {
        DEV_U375 => "STM32U375",
        DEV_L432 => "STM32L432",
        _ => "unknown part",
    }
}

/// The value of one `key=` field of a base identity string
/// (`base=...;fw=...`), or `None` when the key is absent.
pub(crate) fn identity_field<'a>(identity: &'a str, key: &str) -> Option<&'a str> {
    identity
        .split(';')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

impl Station {
    /// Builds the station from the settings file and the cached catalog.
    ///
    /// Runs on the thread that calls [`super::spawn`], before the station
    /// moves to the engine thread. Loads the settings (absent file: defaults)
    /// and restores the last label and tag type; every check starts pending.
    /// Touches no USB device: that waits for `ready`.
    pub(crate) fn new(cfg: EngineConfig, tx: Poster<Done>) -> Self {
        let settings = Settings::load(&cfg.settings_path);
        let catalog = Arc::new(Catalog::new(&cfg.cache_dir));
        let last_label = settings.string(key::LAST_LABEL);
        let target = settings.string(key::TARGET);
        Self {
            cfg,
            tx,
            settings,
            catalog,
            refreshing: false,
            refresh_error: None,
            fetching: None,
            fetch_errors: HashMap::new(),
            checks: vec![
                CheckStatus {
                    level: Level::Pending,
                    text: String::new()
                };
                8
            ],
            base: None,
            base_identity: None,
            have_base: false,
            connect: None,
            tag: Tag::new(),
            info: None,
            status: None,
            offset: None,
            missed: 0,
            last_answer: None,
            attach_retry: None,
            base_poll: None,
            status_poll: None,
            worker_busy: false,
            image: None,
            target,
            target_detected: false,
            record: None,
            last_label,
            ok_count: 0,
            failed_count: 0,
            result: (String::new(), None),
            session: None,
            prompts: Prompts::default(),
            exit: false,
            ready: Ready::default(),
            checks_begun: false,
        }
    }

    // ---- infrastructure ----------------------------------------------

    /// Sets one check's level and text.
    pub(crate) fn set(&mut self, check: Check, level: Level, text: impl Into<String>) {
        self.checks[check as usize] = CheckStatus {
            level,
            text: text.into(),
        };
    }

    /// One check's level.
    pub(crate) fn level(&self, check: Check) -> Level {
        self.checks[check as usize].level
    }

    /// One check's text.
    pub(crate) fn text(&self, check: Check) -> &str {
        &self.checks[check as usize].text
    }

    /// Runs `work` on a worker thread and applies its result on the engine
    /// thread with `apply`.
    ///
    /// The result is posted back as a [`Done`], so `apply` sees the station
    /// as it is when the message is handled, not as it was when the work began:
    /// it must re-check anything that may have changed meanwhile. The caller sets
    /// any busy flag (such as [`Self::worker_busy`]) and `apply` clears it.
    ///
    /// If the engine thread has gone, the result is dropped. If `work`
    /// panics, `apply` never runs; [`Self::worker_panicked`] runs instead, so
    /// the busy flags are cleared and the operator is told.
    pub(crate) fn spawn_work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut Station, T) + Send + 'static,
    ) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let done: Done = match tagapp_engine::catch_panic(work) {
                Ok(result) => Box::new(move |s: &mut Station| apply(s, result)),
                Err(what) => Box::new(move |s: &mut Station| s.worker_panicked(&what)),
            };
            tx.post(done);
        });
    }

    /// Recovers from a worker whose work panicked: clears every flag a worker
    /// can hold (the base, a catalog refresh, a download), ends a running
    /// session as FAILED, and tells the operator. Without this the station
    /// stayed busy until restart.
    fn worker_panicked(&mut self, what: &str) {
        error!("Internal error in a background task: {what}");
        self.worker_busy = false;
        self.refreshing = false;
        self.fetching = None;
        if self.session_running() {
            self.finish(
                &format!("FAILED: internal error ({what})"),
                &format!(
                    "An internal error stopped this step ({what}). The tag may be part-programmed: program it again."
                ),
            );
        } else {
            self.alert(
                "Internal Error",
                &format!("A background task failed ({what}). Try again; the log has the details."),
            );
        }
        self.check_firmware();
    }

    /// A poster for progress messages from a worker, which posts them as
    /// [`Done`] closures (as `run_programmer` does with probe-rs progress).
    pub(crate) fn sender(&self) -> Poster<Done> {
        self.tx.clone()
    }

    /// Queues a prompt behind any already waiting.
    pub(crate) fn ask(&mut self, kind: PromptKind) {
        self.prompts.ask(kind);
    }

    /// Queues an `alert` prompt: a message box with OK, in `style`
    /// (`warning` or `info`).
    pub(crate) fn alert_styled(&mut self, title: &str, text: &str, style: &'static str) {
        self.ask(PromptKind::Alert {
            title: title.to_owned(),
            text: text.to_owned(),
            style,
        });
    }

    /// Queues a warning-style `alert` prompt: a message box with OK.
    pub(crate) fn alert(&mut self, title: &str, text: &str) {
        self.alert_styled(title, text, "warning");
    }

    /// The nearest armed timer, for the engine loop's wait; `None` when no
    /// timer is armed.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        [
            self.base_poll,
            self.status_poll,
            self.attach_retry.map(|(t, _)| t),
            self.session.as_ref().and_then(|s| s.tick_at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Fires every timer due at `now`, re-arming the periodic ones first.
    ///
    /// The base poll and status poll re-arm themselves before running, so a
    /// poll that disarms its own timer (by forgetting the tag, or finding the
    /// base) wins. The attach retry is one-shot. The session tick re-arms for
    /// 1 s later, then runs a step, which may stop or restart it.
    pub(crate) fn fire_timers(&mut self, now: Instant) {
        if self.base_poll.is_some_and(|t| t <= now) {
            self.base_poll = Some(now + BASE_POLL);
            self.check_base();
        }
        if self.status_poll.is_some_and(|t| t <= now) {
            self.status_poll = Some(now + STATUS_POLL);
            self.poll();
        }
        if let Some((t, tries)) = self.attach_retry
            && t <= now
        {
            self.attach_retry = None;
            self.attach_tag(tries);
        }
        if self
            .session
            .as_ref()
            .and_then(|s| s.tick_at)
            .is_some_and(|t| t <= now)
        {
            if let Some(s) = self.session.as_mut() {
                s.tick_at = Some(now + Duration::from_secs(1));
            }
            self.session_tick();
        }
    }

    /// A session is running (not merely kept for its final message).
    pub(crate) fn session_running(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.running)
    }

    /// The monitor link to a tag is open.
    pub(crate) fn attached(&self) -> bool {
        self.tag.is_attached()
    }

    /// Something owns the base or the tag: a session, a worker, or an
    /// attach in progress. Base checks, attaches and Next Tag wait for it.
    fn busy(&self) -> bool {
        self.session_running() || self.worker_busy || self.attach_retry.is_some()
    }

    /// Sets a setting and saves the file, logging a failure to save it.
    pub(crate) fn save_setting(&mut self, name: &str, value: impl Into<Value>) {
        if let Err(e) = self.settings.set(name, value) {
            warn!("{e}");
        }
    }

    /// Removes a setting and saves the file, logging a failure.
    fn remove_setting(&mut self, name: &str) {
        if let Err(e) = self.settings.remove(name) {
            warn!("{e}");
        }
    }

    // ---- commands and queries ----------------------------------------

    /// True while probe-rs is erasing, programming and verifying a tag: the
    /// one step a quit would interrupt mid-write.
    fn programming(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.running && s.step == Step::Programming)
    }

    /// The window's close or Cmd-Q (the shell's `quit`): quits at once,
    /// except while a tag is being programmed, when it asks first
    /// (`confirmQuit`, answered with the button `quit` or any other). Quitting
    /// then ends probe-rs mid-write and can leave the tag with a partial
    /// image; the choice stays with the user, so a stuck job cannot trap the
    /// program.
    fn quit(&mut self) {
        if self.programming() {
            self.ask(PromptKind::ConfirmQuit);
        } else {
            self.exit = true;
        }
    }

    /// Applies one UI command (the contract's command table).
    ///
    /// Runs on the engine thread. An unknown command, or one whose required
    /// argument is missing or of the wrong type ([`arg`]), is logged as a
    /// warning and dropped. `answer` answers the front prompt
    /// ([`Self::answer`]). `save_text` writes the file synchronously and
    /// raises an alert if it cannot.
    pub(crate) fn command(&mut self, cmd: &str, args: &Value) {
        let Some(ui) = UiCommand::from_name(cmd) else {
            warn!("Unknown command {cmd}");
            return;
        };
        if let Err(e) = self.run_command(ui, args) {
            warn!("{cmd}: {e}");
        }
    }

    /// Runs one named command with its arguments ([`Self::command`]).
    ///
    /// # Errors
    ///
    /// [`ArgError`] when a required argument is missing or of the wrong
    /// type; the command has then done nothing.
    fn run_command(&mut self, ui: UiCommand, args: &Value) -> Result<(), ArgError> {
        match ui {
            UiCommand::Ready => {
                if self.ready.ready() {
                    self.begin();
                }
            }
            UiCommand::Answer => self.answer(args),
            UiCommand::Quit => self.quit(),
            UiCommand::ChooseFirmware => {
                let id = arg::string(args, "id")?;
                if let Some(tag) = id.strip_prefix("release:") {
                    self.choose_release(tag);
                } else if let Some(path) = id.strip_prefix("file:") {
                    self.choose_file(path);
                }
            }
            UiCommand::ChooseFile => self.choose_file(arg::string(args, "path")?),
            UiCommand::ChooseTarget => self.choose_target(arg::string(args, "name")?),
            UiCommand::RefreshReleases => self.refresh_catalog(),
            UiCommand::Attach => self.attach(),
            UiCommand::NextTag => self.next_tag(),
            UiCommand::StopTag => self.stop_tag(),
            UiCommand::EraseTag => self.erase_tag(),
            UiCommand::SyncClock => self.sync_clock(),
            UiCommand::Program => self.program(arg::string(args, "label")?),
            UiCommand::Retest => self.retest(arg::string(args, "label")?),
            UiCommand::RetryConnect => self.session_retry_connect(),
            UiCommand::CancelSession => self.session_cancel(),
            UiCommand::SetAutoAttach => self.set_auto_attach(arg::boolean(args, "on")?),
            UiCommand::ListBases => self.list_bases(),
            UiCommand::ChooseRecord => self.raise_record_prompt(),
            UiCommand::SetLogLevel => set_log_level(arg::string(args, "level")?),
            UiCommand::SaveText => {
                let (path, text) = (arg::string(args, "path")?, arg::string(args, "text")?);
                if let Err(e) = std::fs::write(path, text) {
                    self.alert("Error", &format!("Cannot open file: {e}"));
                }
            }
        }
        Ok(())
    }

    /// The page's answer to the front prompt: `{id, button, index?, path?}`.
    ///
    /// An answer whose `id` is not the front prompt's -- one the page sent
    /// for a prompt it has stopped showing -- is dropped, so it cannot act on
    /// the wrong question. Each kind's buttons are in [`PromptKind`]; any
    /// other button cancels.
    fn answer(&mut self, args: &Value) {
        let Some(answer) = self.prompts.answer(args) else {
            info!("Ignored an answer to a prompt that is no longer shown");
            return;
        };
        let ok = answer.ok();
        let (button, index, path) = (answer.button, answer.index, answer.path);
        match answer.kind {
            PromptKind::Alert { .. } => {}
            PromptKind::AutoAttach => {
                self.set_auto_attach(ok);
                self.begin_checks();
            }
            PromptKind::RecordFile { .. } => match (button.as_str(), path) {
                ("default", _) => {
                    let path = self.default_record_path();
                    self.open_or_create_record(&path);
                }
                ("open", Some(path)) => self.open_record(Path::new(&path)),
                ("create", Some(path)) => self.open_or_create_record(Path::new(&path)),
                _ => {}
            },
            PromptKind::ChooseBase { bases, .. } => {
                if ok && let Some(base) = index.and_then(|i| bases.get(i)) {
                    self.use_base(base.clone());
                }
            }
            PromptKind::ConfirmQuit => {
                if button == "quit" {
                    self.exit = true;
                }
            }
        }
    }

    /// Opens the record at `path` if a file is there, else creates it.
    fn open_or_create_record(&mut self, path: &Path) {
        if path.exists() {
            self.open_record(path)
        } else {
            self.create_record(path)
        }
    }

    /// Answers one UI query (the contract's query table).
    ///
    /// Runs on the engine thread and changes no state. An unknown name, or a
    /// required argument missing or of the wrong type ([`arg`]), answers
    /// `{ "error": ... }`.
    pub(crate) fn query(&mut self, name: &str, args: &Value) -> Value {
        let Some(q) = UiQuery::from_name(name) else {
            return query_error(&format!("unknown query {name}"));
        };
        match q {
            UiQuery::ProgramPreview => self.program_preview(),
            UiQuery::LabelNotes => match arg::string(args, "label") {
                Ok(label) => json!(self.label_notes(label)),
                Err(e) => query_error(&format!("{name}: {e}")),
            },
            UiQuery::LabelConflict => match arg::string(args, "label") {
                Ok(label) => {
                    let uuid = self.info.as_ref().map(|i| i.uuid.as_str()).unwrap_or("");
                    json!(self.label_conflict(label, uuid))
                }
                Err(e) => query_error(&format!("{name}: {e}")),
            },
            UiQuery::RetestDefaultLabel => json!(self.retest_default_label()),
            UiQuery::About => json!({
                "title": "About Tag Programmer",
                "text": "Tag Programmer v2.0\n\nProgram and test a batch of tags through a USB base, recording each one."
            }),
            UiQuery::UserGuideUrl => json!(self.cfg.user_guide_url),
            UiQuery::Menus => super::view::menus(),
        }
    }

    // ---- start-up ----------------------------------------------------

    /// Starts the station once: qtprogram's `Station::begin`.
    ///
    /// Runs on the first `ready` only. On first run (no `autoAttach`
    /// setting) it raises the `autoAttach` prompt and waits; its answer then
    /// calls [`Self::begin_checks`]. Otherwise it begins the checks at once.
    fn begin(&mut self) {
        if !self.settings.contains(key::AUTO_ATTACH) {
            self.ask(PromptKind::AutoAttach);
            return;
        }
        self.begin_checks();
    }

    /// Runs the first checks: Programmer, Base (which may attach, and so reset
    /// the tag, when automatic attach is on), a catalog refresh, the image, and
    /// the record.
    ///
    /// With no record path saved it raises the `recordFile` prompt. With one,
    /// it sets the Record row to "Opening..." and opens the file in a
    /// [`Done`] posted to its own channel, so the open runs on the next pass
    /// of the loop -- after this pass has published the view. On macOS the
    /// first open of a file under Documents blocks until the user answers the
    /// system's folder-access (TCC) prompt; deferring it means the window is
    /// already drawn, with the Record row explaining, while that question is
    /// up. A failed open is logged and raises the `recordFile` prompt.
    fn begin_checks(&mut self) {
        if self.checks_begun {
            return;
        }
        self.checks_begun = true;
        self.set(
            Check::Programmer,
            Level::Ok,
            format!("probe-rs {}", tagprobe::PROBE_RS_VERSION),
        );
        self.check_base();
        self.refresh_catalog();
        self.load_image();
        let path = self.settings.string(key::RECORD_PATH);
        if path.is_empty() {
            self.check_record();
            self.raise_record_prompt();
            return;
        }
        // Opening the record can wait on the user: macOS holds the first
        // open() in Documents until the app is allowed in. Show the window
        // first, then open it on the next pass of the engine loop.
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.set(
            Check::Record,
            Level::Pending,
            format!(
                "Opening {name}. If the system asks, allow access to the folder that holds it."
            ),
        );
        self.tx.post(Box::new(move |s: &mut Station| {
            let mut record = RecordLog::new();
            match record.open(Path::new(&path)) {
                Ok(()) => s.record = Some(record),
                Err(e) => warn!("{e}"),
            }
            s.check_record();
            if s.record.is_none() {
                s.raise_record_prompt();
            }
        }));
    }

    /// The Attach Automatically setting; off when never set.
    pub(crate) fn auto_attach(&self) -> bool {
        self.settings.bool(key::AUTO_ATTACH, false)
    }

    /// Saves Attach Automatically, and turning it on attaches at once when a
    /// base is ready and no tag is attached (qtprogram's `setAutoAttach`).
    fn set_auto_attach(&mut self, on: bool) {
        self.save_setting(key::AUTO_ATTACH, on);
        if on && self.have_base && !self.attached() && self.ready.started() {
            self.attach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A station whose settings and cache live in a fresh temporary
    /// directory. Creating it opens a libusb context but sends nothing on USB.
    fn station(name: &str) -> Station {
        let dir = std::env::temp_dir().join(format!("tagprogram-{name}-{}", std::process::id()));
        let cfg = EngineConfig {
            cache_dir: dir.join("cache"),
            settings_path: dir.join("settings.json"),
            documents_dir: dir,
            user_guide_url: None,
        };
        let (_engine, poster, _inbox) =
            tagapp_engine::channel::<Done>(std::time::Duration::from_secs(1), |_| {});
        Station::new(cfg, poster)
    }

    /// The front prompt's id and kind name, as the page sees them.
    fn front(st: &Station) -> Option<(u64, String)> {
        let p = st.prompt_json();
        p.get("id")
            .and_then(Value::as_u64)
            .map(|id| (id, p["kind"].as_str().unwrap_or("").to_owned()))
    }

    /// Quit exits at once with no session; while a tag is being programmed
    /// it asks first, and only the `quit` button (for that prompt) exits.
    #[test]
    fn quit_asks_only_while_programming() {
        let mut st = station("quit");
        st.command("quit", &json!({}));
        assert!(st.exit && st.prompts.is_empty());

        let mut st = station("quit-programming");
        let mut session = SessionState::new("T1", None, false);
        session.step = Step::Programming;
        st.session = Some(session);
        st.command("quit", &json!({}));
        assert!(!st.exit, "quit while programming exited without asking");
        let (id, kind) = front(&st).expect("a prompt");
        assert_eq!(kind, "confirmQuit");
        st.command("answer", &json!({ "id": id, "button": "cancel" }));
        assert!(!st.exit && st.prompts.is_empty());
        st.command("quit", &json!({}));
        let (id, _) = front(&st).expect("a prompt");
        st.command("answer", &json!({ "id": id, "button": "quit" }));
        assert!(st.exit);
    }

    /// A command whose required argument is missing or of the wrong type
    /// does nothing, where it once read the argument as `false`.
    #[test]
    fn a_bad_argument_drops_the_command() {
        let mut st = station("bad-argument");
        st.command("set_auto_attach", &json!({ "on": true }));
        assert!(st.auto_attach());
        st.command("set_auto_attach", &json!({}));
        assert!(st.auto_attach(), "a missing argument read as false");
        st.command("set_auto_attach", &json!({ "on": "no" }));
        assert!(st.auto_attach(), "a string argument read as false");
        st.command("set_auto_attach", &json!({ "on": false }));
        assert!(!st.auto_attach());
    }

    /// Prompts queue: a second waits behind the first instead of replacing
    /// it, and an answer for any prompt but the front one is dropped.
    #[test]
    fn prompts_queue_and_stale_answers_are_dropped() {
        let mut st = station("prompt-ids");
        st.alert("First", "one");
        st.alert("Second", "two");
        let (first, _) = front(&st).expect("a prompt");
        st.command("answer", &json!({ "id": first + 1, "button": "ok" }));
        assert_eq!(
            front(&st).map(|p| p.0),
            Some(first),
            "an answer to a waiting prompt was taken"
        );
        st.command("answer", &json!({ "id": first, "button": "ok" }));
        let (second, _) = front(&st).expect("the second prompt was lost");
        assert_eq!(second, first + 1);
        st.command("answer", &json!({ "button": "ok" }));
        assert!(!st.prompts.is_empty(), "an answer without an id was taken");
        st.command("answer", &json!({ "id": second, "button": "ok" }));
        assert!(st.prompts.is_empty());
    }

    /// `ready` starts the station once; a second `ready` asks only for the
    /// whole state again.
    #[test]
    fn ready_starts_once() {
        let mut st = station("ready");
        st.command("ready", &json!({}));
        assert!(st.take_republish());
        let first = front(&st);
        assert_eq!(first.as_ref().map(|p| p.1.as_str()), Some("autoAttach"));
        st.command("ready", &json!({}));
        assert!(st.take_republish());
        assert_eq!(
            front(&st),
            first,
            "a second ready started the station again"
        );
    }
}
