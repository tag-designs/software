//! The engine: the Qt sensorviz's `MainWindow` behaviour, with no UI.
//!
//! [`spawn`] starts the engine and returns an [`Engine`] handle. The UI talks
//! to it only through [`Engine::command`] and [`Engine::query`], and hears
//! from it only through the [`Event`] sink: the whole view state after every
//! change, and log lines. The handle, the event type, the engine loop and the
//! logger are the shared engine toolkit's (`tagapp-engine`); this module
//! supplies the state. Tag View has no prompts to answer and never asks to
//! exit: its window closes without asking the engine.
//!
//! # Threading
//!
//! One thread, the **engine thread**, owns all state in one [`Viewer`]: the
//! open log's [`Session`], the per-tag [`Preferences`], the status line and
//! the outstanding message. Commands and queries are applied on it in the
//! order they arrive. [`Session`] is `Send` and not `Sync`, which this keeps.
//!
//! # Commands
//!
//! The names in these tables are `UiCommand` and `UiQuery`. The page
//! check (`page_check`, at the end of this file) fails when the page uses a
//! name the engine does not accept, or the engine accepts one the page never
//! uses.
//!
//! | Command | Arguments | Does |
//! | --- | --- | --- |
//! | `ready` | | The first time, opens [`EngineConfig::initial_log`] and loads [`EngineConfig::initial_preferences`], if set; every time (a reloaded page), resends the whole view state |
//! | `open` | `path` | File > Load: remembers the open log's display choices, then opens the log and applies its tag's preferences |
//! | `set_visible_streams` | `ids` | View > Visible Streams |
//! | `set_stream_range` | `id`, `lower`, `upper` | View > Ranges: the range and the ranges linked to it |
//! | `reset_zoom` | | View > Reset Zoom: clears the custom ranges |
//! | `set_break_at_gaps` | `on` | View > Break Lines at Gaps |
//! | `set_cursors_visible` | `on` | View > Show Cursors |
//! | `set_utc_offset` | `hours` | Configuration > UTC Offset |
//! | `set_parameter` | `id`, `value` | A transform parameter (Sea-level Pressure, Declination, Battery Forward) |
//! | `set_title`, `set_title_visible` | `text`, `on` | The graph title |
//! | `set_colors`, `set_axis_sides` | `colors` / `sides`: id to `#rrggbb` / `left`/`right` | Stream Colors, Axis Sides |
//! | `load_preferences`, `store_preferences` | `path` | File > Preferences > Load, Store |
//! | `load_default_preferences` | | File > Preferences > Load Defaults |
//! | `save_file` | `path`, `base64` | Writes bytes the page made (File > Export PDF) |
//!
//! # Queries
//!
//! | Query | Arguments | Answer |
//! | --- | --- | --- |
//! | `envelope` | `t0`, `t1`, `width` | `{traces: {id: {t, v}}, ms}`: each drawn trace's M4 envelope at `width` columns; a gap marker's value is `null` |
//! | `hover` | `t` | `{time, rows: [{text}]}`: the hover readout |
//! | `range` | `id` | `{lower, upper}`: where the range dialog starts |
//! | `compass` | `t` | The compass panel at `t`, from the sample at or after it: `{time, heading, pitch, roll, dip, field, gravity, declination, batteryForward}`, angles as the Qt panel shows them; null without a compass |
//! | `about` | | `{title, version, userGuide, previewDialog}` |

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine as _;
use sensorviz_session::{OrientationSample, Preferences, Session, Side};
use serde_json::{Map, Value, json};
use tagapp_engine::arg::{self, ArgError};
use tagapp_engine::{EngineState, Ready};

/// Where the engine starts, and what it tells Help.
#[derive(Debug, Clone, Default)]
pub struct EngineConfig {
    /// The user's home folder, where the file dialogs start before a log is open.
    pub home_dir: PathBuf,
    /// The user manual page for Help > User Guide, if one is installed.
    pub user_guide_url: Option<String>,
    /// A log to open on `ready`, as the Qt app's `--load-log` does.
    pub initial_log: Option<PathBuf>,
    /// A preference file to load on `ready`, as `--load-preferences` does.
    pub initial_preferences: Option<PathBuf>,
    /// A dialog for the page to open once the log is drawn (`visible`,
    /// `sides`, `colors`, `calibration`), for screenshots of the app.
    pub preview_dialog: Option<String>,
}

pub use tagapp_engine::{Engine, Event, LOGGER, StartError, UiLogger};

tagapp_engine::names! {
    /// The commands the page sends; see the UI-engine contract.
    pub(crate) enum UiCommand {
        /// The page has loaded, or reloaded.
        Ready = "ready",
        /// File > Load.
        Open = "open",
        /// View > Visible Streams.
        SetVisibleStreams = "set_visible_streams",
        /// View > Ranges: one stream's range.
        SetStreamRange = "set_stream_range",
        /// View > Reset Zoom.
        ResetZoom = "reset_zoom",
        /// View > Break Lines at Gaps.
        SetBreakAtGaps = "set_break_at_gaps",
        /// View > Show Cursors.
        SetCursorsVisible = "set_cursors_visible",
        /// Configuration > UTC Offset.
        SetUtcOffset = "set_utc_offset",
        /// A transform parameter.
        SetParameter = "set_parameter",
        /// The graph title's text.
        SetTitle = "set_title",
        /// Whether the graph title shows.
        SetTitleVisible = "set_title_visible",
        /// Stream Colors.
        SetColors = "set_colors",
        /// Axis Sides.
        SetAxisSides = "set_axis_sides",
        /// File > Preferences > Load.
        LoadPreferences = "load_preferences",
        /// File > Preferences > Store.
        StorePreferences = "store_preferences",
        /// File > Preferences > Load Defaults.
        LoadDefaultPreferences = "load_default_preferences",
        /// Write bytes the page made (File > Export PDF).
        SaveFile = "save_file",
    }
}

tagapp_engine::names! {
    /// The queries the page asks; see the UI-engine contract.
    pub(crate) enum UiQuery {
        /// Each drawn trace's envelope over a time span.
        Envelope = "envelope",
        /// The hover readout at a time.
        Hover = "hover",
        /// Where a stream's range dialog starts.
        Range = "range",
        /// The compass panel at a time.
        Compass = "compass",
        /// Help > About.
        About = "about",
    }
}

/// How long [`Engine::query`] waits: a large log can take this long to open
/// ahead of a query.
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);

/// Starts the engine thread and returns its handle. Nothing is opened until
/// the page sends `ready`. Log lines at `INFO` and above reach the sink.
///
/// # Errors
///
/// [`StartError::Library`] if the sensorViz library cannot make a session
/// (built from another version of its header, or out of memory), and
/// [`StartError::Thread`] if the thread cannot be started.
pub fn spawn(
    config: EngineConfig,
    sink: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Engine, StartError> {
    let (engine, _poster, inbox) = tagapp_engine::channel::<()>(QUERY_TIMEOUT, sink);
    let viewer = Viewer::new(config).map_err(|e| StartError::Library {
        what: "The sensorViz library",
        source: Box::new(e),
    })?;
    tagapp_engine::spawn("sensorviz-engine", viewer, inbox)?;
    Ok(engine)
}

/// A message for the page to show once: a failed load, a refused file.
#[derive(Debug, Clone, PartialEq)]
struct Message {
    /// Increases with each message, so the page shows each once.
    seq: u64,
    /// Dialog title, e.g. `Load Failed`.
    title: String,
    /// The message.
    text: String,
}

/// Everything the engine thread owns.
pub struct Viewer {
    /// Where the engine starts and what Help says.
    config: EngineConfig,
    /// The open log, its view state and transforms.
    session: Session,
    /// Per-tag display preferences; outlive logs.
    preferences: Preferences,
    /// The last message for the page, if any.
    message: Option<Message>,
    /// The directory of the last file opened or saved, where dialogs start.
    last_dir: PathBuf,
    /// The open log's compass samples, for the compass panel; empty without one.
    compass: Vec<OrientationSample>,
    /// The `ready` guard: the first `ready` opens the startup files, every
    /// one resends the view state.
    ready: Ready,
}

/// An optional number argument, if it is one; required arguments are read
/// through [`arg`].
fn arg_f64(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}

/// `#rrggbb` as 0xRRGGBB.
fn parse_color(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

impl Viewer {
    /// A viewer with no log open.
    ///
    /// # Errors
    ///
    /// The library's error when it cannot make a session or a preference
    /// store.
    pub fn new(config: EngineConfig) -> Result<Self, sensorviz_session::Error> {
        Ok(Viewer {
            last_dir: config.home_dir.clone(),
            session: Session::new()?,
            preferences: Preferences::new()?,
            message: None,
            compass: Vec::new(),
            ready: Ready::default(),
            config,
        })
    }

    /// Queues a message for the page.
    fn tell(&mut self, title: &str, text: impl Into<String>) {
        let seq = self.message.as_ref().map_or(1, |m| m.seq + 1);
        self.message = Some(Message {
            seq,
            title: title.into(),
            text: text.into(),
        });
    }

    /// Remembers `path`'s directory for the next dialog.
    fn remember_dir(&mut self, path: &Path) {
        if let Some(dir) = path.parent() {
            self.last_dir = dir.to_path_buf();
        }
    }

    /// Whether a log is open.
    fn has_log(&mut self) -> bool {
        self.session
            .catalog()
            .map(|c| !c.path.is_empty())
            .unwrap_or(false)
    }

    /// Applies one command; see the module's table.
    ///
    /// An unknown command, or one whose required argument is missing or of
    /// the wrong type ([`arg`]), is logged as a warning and dropped.
    pub fn command(&mut self, cmd: &str, args: &Value) {
        let Some(ui) = UiCommand::from_name(cmd) else {
            log::warn!("Unknown command {cmd}");
            return;
        };
        if let Err(e) = self.run_command(ui, args) {
            log::warn!("{cmd}: {e}");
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
                // A reloaded page sends ready again: it gets the state, but
                // the startup files are not reopened over what is open now.
                if !self.ready.ready() {
                    return Ok(());
                }
                if let Some(path) = self.config.initial_log.clone() {
                    self.open(&path);
                }
                if let Some(path) = self.config.initial_preferences.clone() {
                    self.load_preferences(&path);
                }
            }
            UiCommand::Open => self.open(Path::new(arg::string(args, "path")?)),
            UiCommand::SetVisibleStreams => {
                let ids: Vec<&str> = arg::array(args, "ids")?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let _ = self.session.set_visible_streams(&ids);
            }
            UiCommand::SetStreamRange => {
                let id = arg::string(args, "id")?;
                // Not numbers when the user typed none: nothing to set.
                let (Some(lower), Some(upper)) = (arg_f64(args, "lower"), arg_f64(args, "upper"))
                else {
                    return Ok(());
                };
                if lower >= upper {
                    self.tell("Set Range", "Minimum must be less than maximum.");
                    return Ok(());
                }
                self.session.set_stream_range(id, lower, upper);
            }
            UiCommand::ResetZoom => {
                self.session.reset_zoom();
            }
            UiCommand::SetBreakAtGaps => {
                self.session.set_break_at_gaps(arg::boolean(args, "on")?);
            }
            UiCommand::SetCursorsVisible => {
                self.session.set_cursors_visible(arg::boolean(args, "on")?);
            }
            UiCommand::SetUtcOffset => {
                let hours = arg::number(args, "hours")?;
                self.session
                    .set_utc_offset(hours.round().clamp(-12.0, 12.0) as i32);
            }
            UiCommand::SetParameter => {
                let (id, value) = (arg::string(args, "id")?, arg::number(args, "value")?);
                if let Err(e) = self.session.set_parameter(id, value) {
                    log::warn!("{id}: {e}");
                }
            }
            UiCommand::SetTitle => {
                let _ = self.session.set_title(arg::string(args, "text")?);
            }
            UiCommand::SetTitleVisible => {
                self.session.set_title_visible(arg::boolean(args, "on")?);
            }
            UiCommand::SetColors => {
                let colors: Vec<(String, u32)> = arg::object(args, "colors")?
                    .iter()
                    .filter_map(|(id, c)| Some((id.clone(), parse_color(c.as_str()?)?)))
                    .collect();
                let refs: Vec<(&str, u32)> =
                    colors.iter().map(|(id, c)| (id.as_str(), *c)).collect();
                let _ = self.session.set_colors(&refs);
            }
            UiCommand::SetAxisSides => {
                let sides: Vec<(String, Side)> = arg::object(args, "sides")?
                    .iter()
                    .map(|(id, s)| {
                        let side = if s.as_str() == Some("right") {
                            Side::Right
                        } else {
                            Side::Left
                        };
                        (id.clone(), side)
                    })
                    .collect();
                let refs: Vec<(&str, Side)> =
                    sides.iter().map(|(id, s)| (id.as_str(), *s)).collect();
                let _ = self.session.set_axis_sides(&refs);
            }
            UiCommand::LoadPreferences => self.load_preferences(Path::new(arg::string(args, "path")?)),
            UiCommand::StorePreferences => {
                self.store_preferences(Path::new(arg::string(args, "path")?))
            }
            UiCommand::LoadDefaultPreferences => {
                if self.has_log() {
                    self.session.forget_preferences(&mut self.preferences);
                    self.session.apply_preferences(&self.preferences);
                }
            }
            UiCommand::SaveFile => {
                let path = PathBuf::from(arg::string(args, "path")?);
                let written = base64::engine::general_purpose::STANDARD
                    .decode(arg::string(args, "base64")?)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
                match written {
                    Ok(()) => {
                        self.remember_dir(&path);
                        log::info!("Saved {}", path.display());
                    }
                    Err(e) => self.tell(
                        "Save Failed",
                        format!("Could not write {}: {e}", path.display()),
                    ),
                }
            }
        }
        Ok(())
    }

    /// File > Load: remembers the open log's display choices for its tag,
    /// then opens `path` and applies its tag's preferences.
    fn open(&mut self, path: &Path) {
        if self.has_log() {
            self.session.remember_preferences(&mut self.preferences);
        }
        let started = Instant::now();
        match self.session.open(path, Some(&self.preferences)) {
            Ok(()) => {
                self.remember_dir(path);
                self.compass = self.session.compass_samples();
                log::info!(
                    "Loaded {} in {} ms",
                    path.display(),
                    started.elapsed().as_millis()
                );
                if let Ok(catalog) = self.session.catalog() {
                    for failure in catalog.transform_failures {
                        if failure.transform == "compass" {
                            self.tell("Compass Streams", failure.error);
                        } else {
                            log::warn!("{}: {}", failure.transform, failure.error);
                        }
                    }
                }
            }
            Err(e) => self.tell("Load Failed", e.to_string()),
        }
    }

    /// File > Preferences > Load: replaces every entry from the file, then
    /// applies the open log's.
    fn load_preferences(&mut self, path: &Path) {
        let loaded = std::fs::read_to_string(path)
            .map_err(|e| format!("Could not open {}: {e}", path.display()))
            .and_then(|text| {
                self.preferences
                    .load(&text, &path.to_string_lossy())
                    .map_err(|e| e.to_string())
            });
        match loaded {
            Ok(()) => {
                self.remember_dir(path);
                if self.has_log() {
                    self.session.apply_preferences(&self.preferences);
                }
                log::info!("Loaded sensorViz preferences from {}", path.display());
            }
            Err(e) => self.tell("Load Preferences Failed", e),
        }
    }

    /// File > Preferences > Store: remembers the open log's choices, then
    /// writes every entry.
    fn store_preferences(&mut self, path: &Path) {
        if self.has_log() {
            self.session.remember_preferences(&mut self.preferences);
        }
        let text = self.preferences.save();
        match std::fs::write(path, text) {
            Ok(()) => {
                self.remember_dir(path);
                log::info!("Saved sensorViz preferences to {}", path.display());
            }
            Err(e) => self.tell(
                "Save Preferences Failed",
                format!("Could not write {}: {e}", path.display()),
            ),
        }
    }

    /// Answers one query; see the module's table.
    pub fn query(&mut self, name: &str, args: &Value) -> Value {
        let Some(q) = UiQuery::from_name(name) else {
            return tagapp_engine::query_error(&format!("unknown query {name}"));
        };
        match q {
            UiQuery::Envelope => self.envelope(args),
            UiQuery::Hover => {
                let t = arg_f64(args, "t").unwrap_or(0.0);
                let rows = self.session.hover(t).unwrap_or_default();
                let mut rows = rows.into_iter();
                let time = rows.next().unwrap_or_default();
                json!({ "time": time, "rows": rows.map(|text| json!({ "text": text })).collect::<Vec<_>>() })
            }
            UiQuery::Range => match arg::string(args, "id") {
                Ok(id) => match self.session.range_for_dialog(id) {
                    Some((lower, upper)) => json!({ "lower": lower, "upper": upper }),
                    None => Value::Null,
                },
                Err(e) => tagapp_engine::query_error(&format!("{name}: {e}")),
            },
            UiQuery::Compass => self.compass_at(arg_f64(args, "t")),
            UiQuery::About => json!({
                "title": "Tag View",
                "version": env!("CARGO_PKG_VERSION"),
                "userGuide": self.config.user_guide_url,
                "previewDialog": self.config.preview_dialog,
            }),
        }
    }

    /// The compass panel at `t` (the first sample if none is given), as the
    /// Qt app's MyCompass.qml shows it: from the sample at or after `t` (the
    /// last after the end), its display angles (the core's), the
    /// declination added to the heading, and with the battery aft the
    /// heading turned 180 degrees and pitch and roll negated.
    fn compass_at(&mut self, t: Option<f64>) -> Value {
        if self.compass.is_empty() {
            return Value::Null;
        }
        let i = t
            .map_or(0, |t| self.compass.partition_point(|s| s.time < t))
            .min(self.compass.len() - 1);
        let sample = self.compass[i];
        let angles = calibsession::display_angles(sample.q);
        let parameters = self
            .session
            .view()
            .map(|v| v.parameters)
            .unwrap_or_default();
        let declination = parameters
            .get("compass.declination_deg")
            .copied()
            .unwrap_or(0.0);
        let forward = parameters
            .get("compass.battery_forward")
            .copied()
            .unwrap_or(1.0)
            != 0.0;
        let (mut heading, mut pitch, mut roll) =
            (angles.yaw + declination, angles.pitch, angles.roll);
        if !forward {
            heading += 180.0;
            pitch = -pitch;
            roll = -roll;
        }
        heading = (heading + 360.0) % 360.0;
        json!({
            "time": sample.time,
            "heading": heading, "pitch": pitch, "roll": roll,
            "dip": sample.dip, "field": sample.field, "gravity": sample.mg,
            "declination": declination, "batteryForward": forward,
        })
    }

    /// Every drawn trace's envelope over `[t0, t1]` at `width` columns.
    fn envelope(&mut self, args: &Value) -> Value {
        let started = Instant::now();
        let Ok(spec) = self.session.spec() else {
            return json!({ "traces": {}, "ms": 0 });
        };
        let t0 = arg_f64(args, "t0").unwrap_or(f64::NEG_INFINITY);
        let t1 = arg_f64(args, "t1").unwrap_or(f64::INFINITY);
        let width = arg_f64(args, "width").unwrap_or(1.0).round().max(1.0) as i32;
        let mut traces = Map::new();
        for trace in &spec.traces {
            let envelope = self
                .session
                .envelope(trace.stream, t0, t1, width, spec.break_at_gaps);
            traces.insert(
                trace.id.clone(),
                json!({ "t": envelope.time, "v": envelope.value }),
            );
        }
        json!({ "traces": traces, "ms": started.elapsed().as_secs_f64() * 1000.0 })
    }

    /// The whole view state the page draws from.
    pub fn view_state(&mut self) -> Value {
        let [catalog, view, spec] = self.session.state_json();
        let catalog: Value = serde_json::from_str(&catalog).unwrap_or(Value::Null);
        let view: Value = serde_json::from_str(&view).unwrap_or(Value::Null);
        let has_log = catalog["path"].as_str().is_some_and(|p| !p.is_empty());
        let parameters = if has_log {
            self.session
                .parameters()
                .map(|ps| {
                    ps.into_iter()
                        .map(|p| {
                            json!({
                                "id": p.id, "title": p.title, "prompt": p.prompt, "units": p.units,
                                "kind": p.kind, "minimum": p.minimum, "maximum": p.maximum,
                                "decimals": p.decimals, "value": p.value,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let path = catalog["path"].as_str().unwrap_or("").to_owned();
        json!({
            "title": "Tag View",
            "hasLog": has_log,
            "path": path,
            "fileName": Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()),
            "dialogDir": self.last_dir,
            "status": status_line(&catalog, &view, has_log),
            "fileInfo": if has_log { file_info(&catalog) } else { String::new() },
            "timeDomain": catalog["timeDomain"],
            "hasCompass": catalog["compassSource"].as_str().is_some_and(|s| !s.is_empty()),
            "hasCalibration": catalog["compassCalibration"]["present"],
            "calibration": catalog["compassCalibration"],
            "spec": if has_log { serde_json::from_str(&spec).unwrap_or(Value::Null) } else { Value::Null },
            "view": if has_log { view } else { Value::Null },
            "parameters": parameters,
            "message": self.message.as_ref().map(|m| json!({ "seq": m.seq, "title": m.title, "text": m.text })),
        })
    }
}

/// The status line, as the Qt app's `updateMetadata()` writes it.
fn status_line(catalog: &Value, view: &Value, has_log: bool) -> String {
    if !has_log {
        return "No log loaded".into();
    }
    let streams = view["streams"].as_array().map_or(0, Vec::len);
    let sets = catalog["recordSets"].as_array().map_or(0, Vec::len);
    if sets == 0 {
        format!("{streams} streams loaded")
    } else {
        format!("{streams} streams, {sets} record sets loaded")
    }
}

/// The File Info pane, line for line as the Qt app's `updateMetadata()`
/// writes it: the file, tag type, profile, record sets, the compass
/// calibration, the compass source, then the info rows but for the large
/// `config` and `info` blobs.
fn file_info(catalog: &Value) -> String {
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let mut lines = Vec::new();
    let path = text(&catalog["path"]);
    lines.push(
        Path::new(&path)
            .file_name()
            .map_or(path.clone(), |n| n.to_string_lossy().into_owned()),
    );
    let tag_type = text(&catalog["tagType"]);
    if !tag_type.is_empty() {
        lines.push(format!("Tag type: {tag_type}"));
    }
    let profile = text(&catalog["profileName"]);
    if !profile.is_empty() {
        lines.push(format!("Profile: {profile}"));
    }
    if let Some(sets) = catalog["recordSets"].as_array().filter(|s| !s.is_empty()) {
        let labels: Vec<String> = sets.iter().map(|s| text(&s["label"])).collect();
        lines.push(format!("Record sets: {}", labels.join(", ")));
    }
    let calibration = &catalog["compassCalibration"];
    let warning = text(&calibration["warning"]);
    if calibration["present"].as_bool() == Some(true) {
        lines.push("Compass calibration: loaded".into());
        lines.push(format!(
            "Compass calibration epoch: {}",
            calibration["epoch"]
        ));
        if !warning.is_empty() {
            lines.push(format!("Compass calibration warning: {warning}"));
        }
    } else if !warning.is_empty() {
        lines.push(format!("Compass calibration: {warning}"));
    }
    let source = text(&catalog["compassSource"]);
    if !source.is_empty() {
        lines.push(format!("Compass orientation: {source}"));
    }
    if let Some(info) = catalog["info"].as_object() {
        for (field, value) in info {
            if field == "config" || field == "info" {
                continue;
            }
            lines.push(format!("{field}: {}", value.as_str().unwrap_or("")));
        }
    }
    lines.join("\n")
}

/// The engine loop's view of the viewer (`tagapp-engine`): each method is the
/// viewer's own. It has no messages of its own, no timers and no exit.
impl EngineState for Viewer {
    type Msg = ();

    /// [`Viewer::command`].
    fn command(&mut self, cmd: &str, args: &Value) {
        Viewer::command(self, cmd, args);
    }

    /// [`Viewer::query`].
    fn query(&mut self, name: &str, args: &Value) -> Value {
        Viewer::query(self, name, args)
    }

    /// [`Viewer::view_state`].
    fn view_state(&mut self) -> Value {
        Viewer::view_state(self)
    }

    /// True once after each `ready`.
    fn take_republish(&mut self) -> bool {
        self.ready.take_republish()
    }
}

/// The page and the engine agree on names: every command and query the page
/// (ui/app.js, ui/plot.js) uses is one the engine accepts, and every name the
/// engine accepts is used. A name the engine does not know is only logged
/// when the app runs. Tag View's menus are the page's own, so there are no
/// menu ids to check. See `tagapp_engine::pagecheck`.
#[cfg(test)]
mod page_check {
    use std::collections::BTreeSet;
    use std::path::Path;

    use tagapp_engine::pagecheck::{EngineNames, PageNames, check};

    use super::{UiCommand, UiQuery};

    /// Names the engine accepts that the page never uses, and why.
    const ENGINE_ONLY: &[(&str, &str)] = &[];

    #[test]
    fn page_and_engine_agree() {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui");
        let page = PageNames::scan(&ui).expect("the page's scripts");
        let engine = EngineNames {
            commands: UiCommand::ALL.iter().map(|c| c.name()).collect(),
            queries: UiQuery::ALL.iter().map(|q| q.name()).collect(),
            menu_ids: BTreeSet::new(),
            engine_only: ENGINE_ONLY.to_vec(),
        };
        let problems = check(&page, &engine);
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }
}
