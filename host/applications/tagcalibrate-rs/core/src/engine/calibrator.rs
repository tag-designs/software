//! The engine thread's state and rules: qtcalibrate's `MainWindow`, without
//! its widgets.
//!
//! [`Calibrator`] owns the calibration session, the sample capture, the
//! display settings, the prompts and the timers. Each UI command,
//! tag report and timer changes it; `view.rs` turns it into the view state.
//! Every behaviour names the qtcalibrate method it follows.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use calibsession::{Orientation, Session, SessionError};
use log::{debug, error, info, warn};
use serde_json::{Value, json};
use tagcore::UsbDev;
use tagcore::proto::{CalibrationConstants, TagInfo, calibration_constants};

use super::EngineConfig;
use super::capture::{self, Capture, CaptureSample, Replay};
use super::tagthread::{Report, Sample, TagCmd};
use tagapp_engine::arg::{self, ArgError};
use tagapp_engine::{EngineState, Prompts, Ready, query_error, set_log_level};

tagapp_engine::names! {
    /// The commands the page sends; see the UI-engine contract.
    pub(crate) enum UiCommand {
        /// The page is listening: start the replay or attach the first time; resend the state every time.
        Ready = "ready",
        /// Find the bases and attach.
        Attach = "attach",
        /// Detach, ending any capture and stream.
        Detach = "detach",
        /// The Stream box.
        SetStream = "set_stream",
        /// Start collecting samples.
        Start = "start",
        /// Stop collecting samples.
        Stop = "stop",
        /// Discard the samples, the fit and the capture.
        Clear = "clear",
        /// Append the constants to the tag.
        TagWrite = "tag_write",
        /// Install the tag's last stored constants.
        TagRead = "tag_read",
        /// Ask where, then write the capture.
        SaveCapture = "save_capture",
        /// Degrees east, added to the heading.
        SetDeclination = "set_declination",
        /// Which end of the tag is forward.
        SetBatteryForward = "set_battery_forward",
        /// The log pane's level.
        SetLogLevel = "set_log_level",
        /// Save Log: write the page's text to a file.
        SaveText = "save_text",
        /// The answer to the shown prompt.
        Answer = "answer",
        /// File > Quit or a window close.
        Quit = "quit",
    }
}

tagapp_engine::names! {
    /// The queries the page asks; see the UI-engine contract.
    pub(crate) enum UiQuery {
        /// The menu bar.
        Menus = "menus",
        /// Help > About.
        About = "about",
        /// Help > User Guide's URL.
        UserGuideUrl = "user_guide_url",
    }
}

/// How often the quality figures are recomputed while collecting from a tag:
/// qtcalibrate's 200 ms quality timer, one update every two samples.
const QUALITY_PERIOD: Duration = Duration::from_millis(200);

/// In a replay, the quality update runs every this many samples instead, so
/// the result depends on the capture alone (qtcalibrate's
/// `kReplayQualityInterval`).
const REPLAY_QUALITY_INTERVAL: usize = 2;

/// How long Quit waits for the tag thread to stop the stream and detach
/// before exiting anyway: [`STOP_SETTLE`](super::tagthread) and the detach,
/// with room to spare.
const QUIT_WAIT: Duration = Duration::from_secs(5);

/// A dialog the engine is waiting on.
#[derive(Debug)]
pub(crate) enum PromptKind {
    /// A message with an OK button.
    Alert {
        /// Window title.
        title: String,
        /// The message.
        text: String,
        /// "warning" or "info".
        style: &'static str,
    },
    /// Choose one of several bases.
    ChooseBase(Vec<(UsbDev, Option<String>)>),
    /// Where to save the sample capture.
    SaveCapture,
}

/// The live compass, as the last sample with an accelerometer gave it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Live {
    /// The solved orientation.
    pub orientation: Orientation,
    /// The raw acceleration magnitude, mg (qtcalibrate shows the unfiltered
    /// reading as Gravity).
    pub gravity: f32,
}

/// The engine thread's state.
pub(crate) struct Calibrator {
    /// Paths and options.
    pub config: EngineConfig,
    /// The tag thread's command channel.
    tag_tx: Sender<TagCmd>,
    /// The calibration (the C++ session).
    pub session: Session,
    /// Attached to a tag, or replaying a capture.
    pub attached: bool,
    /// Between Attach and the tag thread's answer.
    pub attaching: bool,
    /// The attached tag's identity.
    pub info: Option<TagInfo>,
    /// Streaming samples (qtcalibrate's Stream check box).
    pub streaming: bool,
    /// Collecting calibration samples (between Start and Stop).
    pub collecting: bool,
    /// The capture Start records.
    pub capture: Capture,
    /// Calibration-log reads since the capture began: each sample's
    /// `batch_index` (qtcalibrate's `captureBatchIndex`).
    capture_batch: i32,
    /// The replay, when there is one.
    pub replay: Option<Replay>,
    /// When the next replayed sample is due.
    replay_due: Option<Instant>,
    /// When the next quality update is due, while collecting from a tag.
    quality_due: Option<Instant>,
    /// Whether any quality update has run since the last clear, so the
    /// figures read "--" before the first.
    pub quality_shown: bool,
    /// The live compass, while streaming.
    pub live: Option<Live>,
    /// The newest collected sample as plotted: calibrated once a calibration
    /// exists, raw before.
    pub newest: Option<[f32; 3]>,
    /// Declination added to the heading, degrees east.
    pub declination: f64,
    /// Whether the tag is shown battery forward.
    pub battery_forward: bool,
    /// The prompts waiting for the page; the front one is on screen.
    pub prompts: Prompts<PromptKind>,
    /// The `ready` guard: the first `ready` starts, every one resends.
    ready: Ready,
    /// Set when Quit is confirmed.
    exit: bool,
    /// While Quit waits for the tag thread to detach: when to exit anyway.
    quit_due: Option<Instant>,
}

impl Calibrator {
    /// A calibrator with an empty session.
    ///
    /// # Errors
    ///
    /// When the calibration library cannot make a session.
    pub fn new(config: EngineConfig, tag_tx: Sender<TagCmd>) -> Result<Calibrator, SessionError> {
        Ok(Calibrator {
            config,
            tag_tx,
            session: Session::new()?,
            attached: false,
            attaching: false,
            info: None,
            streaming: false,
            collecting: false,
            capture: Capture::default(),
            capture_batch: 0,
            replay: None,
            replay_due: None,
            quality_due: None,
            quality_shown: false,
            live: None,
            newest: None,
            declination: 0.0,
            battery_forward: true,
            prompts: Prompts::default(),
            ready: Ready::default(),
            exit: false,
            quit_due: None,
        })
    }

    /// Sends a command to the tag thread.
    ///
    /// The thread catches its own panics ([`Report::Fault`]), so a failed
    /// send means it ended some other way; that is logged, and the command
    /// dropped.
    fn send(&self, cmd: TagCmd) {
        if self.tag_tx.send(cmd).is_err() {
            error!("The tag thread has stopped: restart Tag Calibrator");
        }
    }

    /// Queues a prompt; it shows once those before it are answered.
    fn ask(&mut self, kind: PromptKind) {
        self.prompts.ask(kind);
    }

    /// Shows an alert.
    fn alert(&mut self, title: &str, text: &str, style: &'static str) {
        self.ask(PromptKind::Alert {
            title: title.into(),
            text: text.into(),
            style,
        });
    }

    /// Whether the window is replaying a capture rather than talking to a tag.
    pub fn replaying(&self) -> bool {
        self.replay.is_some()
    }

    /// Takes the exit request, once.
    pub fn take_exit(&mut self) -> bool {
        std::mem::take(&mut self.exit)
    }

    /// The earliest timer due.
    pub fn next_deadline(&self) -> Option<Instant> {
        [self.replay_due, self.quality_due, self.quit_due]
            .into_iter()
            .flatten()
            .min()
    }

    // ---- Commands -----------------------------------------------------------

    /// Applies one UI command.
    ///
    /// An unknown command, or one whose required argument is missing or of
    /// the wrong type ([`arg`]), is logged as a warning and dropped.
    pub fn command(&mut self, cmd: &str, args: &Value) {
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
            UiCommand::Ready => self.ready(),
            UiCommand::Attach => self.attach(),
            UiCommand::Detach => self.detach(),
            UiCommand::SetStream => self.set_stream(arg::boolean(args, "on")?),
            UiCommand::Start => self.start(),
            UiCommand::Stop => self.stop(),
            UiCommand::Clear => self.clear(),
            UiCommand::TagWrite => self.tag_write(),
            UiCommand::TagRead => {
                if self.attached && !self.streaming && !self.replaying() {
                    self.send(TagCmd::ReadCalibration);
                }
            }
            UiCommand::SaveCapture => {
                if self.capture.ready() {
                    self.ask(PromptKind::SaveCapture);
                }
            }
            UiCommand::SetDeclination => self.declination = arg::number(args, "degrees")?,
            UiCommand::SetBatteryForward => self.battery_forward = arg::boolean(args, "on")?,
            UiCommand::SetLogLevel => set_log_level(arg::string(args, "level")?),
            UiCommand::SaveText => {
                let (path, text) = (arg::string(args, "path")?, arg::string(args, "text")?);
                if let Err(e) = std::fs::write(path, text) {
                    self.alert("Error", &format!("Cannot open file: {e}"), "warning");
                }
            }
            UiCommand::Answer => self.answer(args),
            UiCommand::Quit => {
                // Exit only once the tag thread has stopped the stream and
                // detached: exiting at once left the tag calibrating, and a
                // calibrating tag refuses everything but Stop, through the
                // reset of the next attach.
                let tag_attached = self.attached && !self.replaying();
                self.detach();
                if tag_attached {
                    self.quit_due = Some(Instant::now() + QUIT_WAIT);
                } else {
                    self.exit = true;
                }
            }
        }
        Ok(())
    }

    /// The page is up: the whole view state is sent again, and the first
    /// time, start the replay or attach as qtcalibrate does on opening. A
    /// reloaded page does not attach again.
    fn ready(&mut self) {
        if !self.ready.ready() {
            return;
        }
        if let Some(path) = self.config.replay.clone() {
            self.start_replay(&path);
        } else if self.config.auto_attach {
            self.attach();
        }
    }

    /// Loads a capture and looks attached to it (qtcalibrate's
    /// `setupReplayTag`).
    fn start_replay(&mut self, path: &Path) {
        match capture::load(path) {
            Ok(replay) => {
                info!(
                    "Loaded replay capture {} with {} samples",
                    path.display(),
                    replay.samples.len()
                );
                self.replay = Some(replay);
                self.attached = true;
                self.clear();
                info!("Using replay capture instead of USB tag");
            }
            Err(e) => self.alert("Replay", &e, "warning"),
        }
    }

    /// Attach: find the bases, choosing when there are several.
    fn attach(&mut self) {
        if self.attached || self.attaching {
            return;
        }
        self.attaching = true;
        self.send(TagCmd::FindBases);
    }

    /// Detach (qtcalibrate's `Detach`): ends a capture and the stream.
    fn detach(&mut self) {
        self.capture.finish();
        self.collecting = false;
        self.streaming = false;
        self.quality_due = None;
        self.replay_due = None;
        self.live = None;
        if self.replaying() {
            self.replay = None;
            self.attached = false;
        } else if self.attached {
            self.send(TagCmd::Detach);
        }
    }

    /// The Stream check box (`on_streamCheckBox_toggled`). Off acts as Stop
    /// first, so a capture is not lost by ending the stream.
    fn set_stream(&mut self, on: bool) {
        if !self.attached || on == self.streaming {
            return;
        }
        if on {
            self.streaming = true;
            if let Some(replay) = self.replay.as_mut() {
                if replay.cursor >= replay.samples.len() {
                    replay.cursor = 0;
                }
                self.replay_due = Some(Instant::now() + self.config.replay_period);
            } else {
                self.send(TagCmd::Stream(true));
            }
        } else {
            if self.collecting || self.capture.active {
                self.collecting = false;
                self.capture.finish();
            }
            self.streaming = false;
            self.quality_due = None;
            self.replay_due = None;
            self.live = None;
            if !self.replaying() {
                self.send(TagCmd::Stream(false));
            }
        }
    }

    /// Start (`on_startButton_clicked`): begins the capture and collection.
    fn start(&mut self) {
        if !self.streaming || self.collecting {
            return;
        }
        self.capture.begin();
        self.capture_batch = 0;
        info!("Calibration sample capture started");
        self.collecting = true;
        if !self.replaying() {
            self.quality_due = Some(Instant::now() + QUALITY_PERIOD);
        }
    }

    /// Stop (`on_stopButton_clicked`).
    fn stop(&mut self) {
        if !self.collecting {
            return;
        }
        self.collecting = false;
        self.quality_due = None;
        self.capture.finish();
    }

    /// Clear (`on_clearButton_clicked`): the session, the figures and the
    /// capture.
    fn clear(&mut self) {
        self.session.clear();
        self.quality_shown = false;
        self.newest = None;
        self.capture = Capture::default();
    }

    /// Tag Write (`on_saveButton_clicked`): the magnetometer constants, and
    /// the accelerometer offset beside them -- zero, meaning no correction,
    /// when there is no fit.
    fn tag_write(&mut self) {
        if !self.attached || self.streaming || self.replaying() {
            return;
        }
        let c = self.session.constants();
        if !c.valid {
            info!("save failed");
            return;
        }
        let [v0, v1, v2] = c.offset;
        let [[a00, a01, a02], [a10, a11, a12], [a20, a21, a22]] = c.mapping;
        let fit = self.session.accel_fit();
        let [o0, o1, o2] = if fit.valid {
            fit.offset
        } else {
            info!("No accelerometer fit: saving a zero accelerometer offset");
            [0.0; 3]
        };
        let constants = CalibrationConstants {
            timestamp: (capture::now_ms() / 1000) as i32,
            magnetometer: Some(calibration_constants::MagConstants {
                v0,
                v1,
                v2,
                a00,
                a01,
                a02,
                a10,
                a11,
                a12,
                a20,
                a21,
                a22,
            }),
            accelerometer: Some(calibration_constants::AccelConstants { o0, o1, o2 }),
        };
        self.send(TagCmd::WriteCalibration(Box::new(constants)));
    }

    /// Installs constants read from a tag (`on_loadButton_clicked`).
    fn load_constants(&mut self, c: &CalibrationConstants) {
        let Some(m) = &c.magnetometer else { return };
        self.session.set_constants(
            [m.v0, m.v1, m.v2],
            [
                [m.a00, m.a01, m.a02],
                [m.a10, m.a11, m.a12],
                [m.a20, m.a21, m.a22],
            ],
        );
        if let Some(a) = &c.accelerometer {
            self.session.set_accel_offset([a.o0, a.o1, a.o2]);
        }
        info!("Read timestamp {}", c.timestamp);
    }

    /// The page's answer to the prompt on screen: `{id, button, index?,
    /// path?}`. An answer to any other id is stale and ignored.
    fn answer(&mut self, args: &Value) {
        let Some(answer) = self.prompts.answer(args) else {
            return;
        };
        let ok = answer.ok();
        match answer.kind {
            PromptKind::Alert { .. } => {}
            PromptKind::ChooseBase(bases) => {
                match answer.index.and_then(|i| bases.get(i)).filter(|_| ok) {
                    Some((base, _)) => self.send(TagCmd::Attach(base.clone())),
                    None => self.attaching = false,
                }
            }
            PromptKind::SaveCapture => {
                if let (true, Some(path)) = (ok, answer.path) {
                    self.save_capture(&path);
                }
            }
        }
    }

    /// Writes the capture (`saveSampleCapture`); `.json` is added to a name
    /// without an extension.
    fn save_capture(&mut self, path: &str) {
        let mut path = PathBuf::from(path);
        if path.extension().is_none() {
            path.set_extension("json");
        }
        let tag = match &self.replay {
            Some(r) => r.tag.clone(),
            None => self.info.as_ref().map(capture::tag_json),
        };
        let calibration = self.calibration_json();
        let doc = capture::document(&self.capture, tag.as_ref(), calibration);
        match capture::write(&path, &doc) {
            Ok(()) => info!("Saved calibration sample capture {}", path.display()),
            Err(e) => self.alert(
                "Error",
                &format!("Cannot save sample capture file: {e}"),
                "warning",
            ),
        }
    }

    /// The capture's "calibration" block: the constants, and after a quality
    /// update the accelerometer fit and the quality figures, as qtcalibrate
    /// records them.
    fn calibration_json(&mut self) -> Value {
        let c = self.session.constants();
        if !c.valid {
            return json!({ "valid": false });
        }
        self.session.update_quality();
        let num = capture::num;
        let mut block = json!({
            "valid": true,
            "field": num(c.field),
            "offset": c.offset.map(num),
            "mapping": c.mapping.map(|r| r.map(num)),
        });
        let fit = self.session.accel_fit();
        if fit.valid {
            block["accelerometer"] = json!({
                "offset": fit.offset.map(num),
                "radius": num(fit.radius),
                "residual": num(fit.residual),
                "samples": fit.samples,
                "patches_seen": fit.patches_seen,
                "patches": fit.patches,
            });
        }
        let q = self.session.quality();
        let mut quality = json!({
            "field": num(q.field),
            "fit_error_percent": num(q.fit_error),
            "residual_spread_percent": num(q.residual_spread),
            "residual_p95_percent": num(q.residual_p95),
            "residual_hard_iron": num(q.residual_hard_iron),
            "patches_seen": q.patches_seen,
            "patches": q.mag_patches,
            "isotropy": num(q.isotropy),
        });
        if q.have_accel_metrics {
            quality["dip_degrees"] = num(q.dip_mean_deg);
            quality["dip_spread_degrees"] = num(q.dip_spread_deg);
        }
        block["quality"] = quality;
        block
    }

    // ---- Samples, timers and reports ----------------------------------------

    /// One calibration sample (`processCalibrationSample`): the live compass
    /// from it, then, while collecting, the capture and the session.
    fn sample(&mut self, batch_index: i32, sample_index: i32, sample: Sample) {
        let (mag, accel) = sample;
        if let Some(a) = accel
            && let Some(orientation) = self.session.orientation(mag, a)
        {
            let gravity = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
            self.live = Some(Live {
                orientation,
                gravity,
            });
        }
        if self.collecting {
            if self.capture.active {
                self.capture.samples.push(CaptureSample {
                    batch_index,
                    sample_index,
                    sample,
                });
            }
            if self.session.add_sample(mag, accel) {
                debug!("new calibration, B={:.2} uT", self.session.field());
            }
            self.newest = Some(if self.session.has_calibration() {
                self.session.calibrate(mag)
            } else {
                mag
            });
        }
    }

    /// The quality update (`TriggerQualityUpdate`), with qtcalibrate's four
    /// `DEBUG` lines in its format.
    fn quality_update(&mut self) {
        self.session.update_quality();
        self.quality_shown = true;
        let m = self.session.quality();
        if m.have_accel_metrics {
            debug!(
                "magquality: coverage {}/{} isotropy {:.3} attitude {:.2} ({} cells over {} patches) \
                 dip {:.2} +/- {:.2} deg (p95 {:.2}, {} of {} in gate)",
                m.patches_seen,
                m.mag_patches,
                m.isotropy,
                m.attitude_diversity,
                m.attitude_cells,
                m.attitude_patches,
                m.dip_mean_deg,
                m.dip_spread_deg,
                m.dip_p95_deg,
                m.dip_samples,
                m.accel_samples
            );
        } else {
            debug!(
                "magquality: coverage {}/{} isotropy {:.3} (no accelerometer)",
                m.patches_seen, m.mag_patches, m.isotropy
            );
        }
        debug!(
            "residual: field {:.2} uT fit {:.2}% spread {:.2}% p95 {:.2}% hard iron {:.2} uT ({} samples)",
            m.field,
            m.fit_error,
            m.residual_spread,
            m.residual_p95,
            m.residual_hard_iron,
            m.samples
        );
        let g = self.session.accel_fit();
        if g.valid {
            let [x, y, z] = g.offset;
            debug!(
                "gravity: offset {x:+.2} {y:+.2} {z:+.2} = {:.2} mg radius {:.1} residual {:.2} \
                 ({} held over {}/{} patches, isotropy {:.3}, {} offered {} gated)",
                x.hypot(y).hypot(z),
                g.radius,
                g.residual,
                g.samples,
                g.patches_seen,
                g.patches,
                g.isotropy,
                g.offered,
                g.gated
            );
        } else {
            debug!(
                "gravity: no fit ({} held over {}/{} patches, isotropy {:.3}, {} offered {} gated)",
                g.samples, g.patches_seen, g.patches, g.isotropy, g.offered, g.gated
            );
        }
        let e = self.session.evictions();
        debug!(
            "retention: {} evictions ({} by leverage, {} as outliers)",
            e.total, e.leverage, e.outlier
        );
    }

    /// Runs the timers that are due: the replay's next sample, and the
    /// quality update while collecting from a tag.
    pub fn fire_timers(&mut self, now: Instant) {
        if self.quit_due.is_some_and(|d| now >= d) {
            warn!("The tag did not detach in time; quitting anyway");
            self.quit_due = None;
            self.exit = true;
        }
        if self.replay_due.is_some_and(|d| now >= d) {
            self.replay_due = Some(now + self.config.replay_period);
            self.replay_tick();
        }
        if self.quality_due.is_some_and(|d| now >= d) {
            self.quality_due = Some(now + QUALITY_PERIOD);
            self.quality_update();
        }
    }

    /// One replay tick (`TriggerUpdate` in replay): the next sample, a quality
    /// update every second one, and at the end a last update and the stream
    /// off.
    fn replay_tick(&mut self) {
        let Some(replay) = self.replay.as_mut() else {
            return;
        };
        if replay.cursor < replay.samples.len() {
            let i = replay.cursor;
            let sample = replay.samples[i];
            replay.cursor += 1;
            let cursor = replay.cursor;
            self.sample(i as i32, 0, sample);
            if cursor % REPLAY_QUALITY_INTERVAL == 0 {
                self.quality_update();
            }
        } else {
            self.quality_update();
            self.set_stream(false);
            info!("replay complete");
        }
    }

    /// Applies one report from the tag thread.
    pub fn report(&mut self, report: Report) {
        match report {
            Report::BasesFound(bases) => match bases.len() {
                0 => {
                    self.attaching = false;
                    info!("No Tag Bases Found");
                    self.alert("Warning", "No Tag Bases Found", "warning");
                }
                1 => self.send(TagCmd::Attach(bases[0].0.clone())),
                _ => self.ask(PromptKind::ChooseBase(bases)),
            },
            Report::Attached(info, constants) => {
                self.attaching = false;
                self.attached = true;
                self.streaming = false;
                self.clear();
                self.info = Some(*info);
                if let Some(c) = constants {
                    self.load_constants(&c);
                }
                info!("Attach succeeded");
            }
            Report::AttachFailed(why) => {
                self.attaching = false;
                info!("{why}");
                self.alert("Warning", &why, "warning");
            }
            Report::Detached => {
                if self.quit_due.take().is_some() {
                    self.exit = true;
                }
                self.attached = false;
                self.streaming = false;
                self.collecting = false;
                self.info = None;
                self.live = None;
            }
            Report::Samples(samples) => {
                if self.streaming {
                    let batch = self.capture_batch;
                    self.capture_batch += 1;
                    for (i, s) in samples.into_iter().enumerate() {
                        self.sample(batch, i as i32, s);
                    }
                }
            }
            Report::Wrote(why) => {
                if why.is_empty() {
                    info!("Calibration written to the tag");
                } else {
                    info!("WriteCalibration failed: {why}");
                    self.alert("Tag Write", &why, "warning");
                }
            }
            Report::Read(Ok(c)) => self.load_constants(&c),
            Report::Read(Err(why)) => {
                info!("Read calibration failed: {why}");
                self.alert("Tag Read", &why, "warning");
            }
            Report::Fault(what) => {
                self.attaching = false;
                self.report(Report::Detached);
                self.alert(
                    "Internal Error",
                    &format!(
                        "The connection to the tag failed with an internal error ({what}), and \
                         the tag was detached. Attach it again."
                    ),
                    "error",
                );
            }
        }
    }

    // ---- Queries ------------------------------------------------------------

    /// Answers one UI query.
    pub fn query(&self, name: &str, _args: &Value) -> Value {
        let Some(q) = UiQuery::from_name(name) else {
            return query_error(&format!("unknown query {name}"));
        };
        match q {
            UiQuery::Menus => super::view::menus(),
            UiQuery::About => json!({
                "title": "About Tag Calibrator",
                "text": format!(
                    "{}\n\nCollect magnetometer samples from a tag through its USB base, fit its \
                     magnetometer calibration, and save it to the tag.",
                    super::view::title()
                ),
            }),
            UiQuery::UserGuideUrl => json!(self.config.user_guide_url),
        }
    }
}

/// The engine loop's view of the calibrator (`tagapp-engine`): each method
/// is the calibrator's own, and tag reports are its messages.
impl EngineState for Calibrator {
    type Msg = Report;

    /// [`Calibrator::command`].
    fn command(&mut self, cmd: &str, args: &Value) {
        Calibrator::command(self, cmd, args);
    }

    /// [`Calibrator::query`].
    fn query(&mut self, name: &str, args: &Value) -> Value {
        Calibrator::query(self, name, args)
    }

    /// [`Calibrator::view_state`].
    fn view_state(&mut self) -> Value {
        Calibrator::view_state(self)
    }

    /// [`Calibrator::report`]: a report from the tag thread.
    fn message(&mut self, report: Report) {
        self.report(report);
    }

    /// [`Calibrator::next_deadline`].
    fn next_deadline(&self) -> Option<Instant> {
        Calibrator::next_deadline(self)
    }

    /// [`Calibrator::fire_timers`].
    fn fire_timers(&mut self, now: Instant) {
        Calibrator::fire_timers(self, now);
    }

    /// True once after each `ready`.
    fn take_republish(&mut self) -> bool {
        self.ready.take_republish()
    }

    /// [`Calibrator::take_exit`].
    fn take_exit(&mut self) -> bool {
        Calibrator::take_exit(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A tag-thread fault leaves the window detached, not attaching, with an
    /// error saying so; a quit waiting on the detach goes ahead.
    #[test]
    fn a_fault_detaches_and_says_so() {
        let (tx, _rx) = mpsc::channel();
        let config = EngineConfig {
            home_dir: std::env::temp_dir(),
            user_guide_url: None,
            auto_attach: false,
            replay: None,
            replay_period: super::super::REPLAY_PERIOD,
        };
        let mut c = Calibrator::new(config, tx).expect("a calibration session");
        c.attached = true;
        c.attaching = true;
        c.quit_due = Some(Instant::now() + Duration::from_secs(5));
        c.report(Report::Fault("boom".into()));
        assert!(!c.attached && !c.attaching);
        assert!(c.take_exit(), "the pending quit goes ahead");
        match &c.prompts.front().expect("an alert").kind {
            PromptKind::Alert { title, text, style } => {
                assert_eq!(title, "Internal Error");
                assert!(text.contains("(boom)"), "{text}");
                assert_eq!(*style, "error");
            }
            other => panic!("not an alert: {other:?}"),
        }
    }
}
