//! Endurance estimates: what a [`Config`] implies for how long a tag can run,
//! on its battery and in its storage.
//!
//! Each firmware target has an `embedded/tags/<target>/endurance.toml` beside
//! its source, and the battery cells are listed once in
//! `embedded/tags/common/cells.toml`. `build.rs` embeds them all, so a tool
//! always carries the figures of the source it was built from. A file is
//! either a model, measured parameters for a fixed set of laws, or a
//! `no_data` reason, so that a target with nothing to show says so.
//!
//! A model's running current is the sum of its [`EnergyTerm`]s:
//!
//! - `constant`: a fixed current;
//! - `per_record`: a charge per record over the record interval, optionally
//!   only `when` a boolean option is set;
//! - `table`: a current interpolated over a numeric or enum field, refusing
//!   to extrapolate;
//! - `activity`: a charge per bout, interpolated over the inactivity count,
//!   times the bout rate of the user's [`ActivityLevel`].
//!
//! Storage is a record rate against the declared limits. The schedule
//! (`active_interval`, `hibernate`, `start_delay`) decides when each current
//! applies: the idle current before the start, the running current while
//! collecting, and the hibernation current, or the running current when the
//! file has none, inside a hibernation window. Storage fills only while
//! collecting.
//!
//! Every figure is a [`Spread`]: its low end from the worst parameters on
//! record, its high end from the best. Capacities are nominal, so every
//! energy figure is an upper bound. [`Target::estimate`] is pure: no I/O, and
//! the time is an input.
//!
//! Each model also states, in `[effects]`, what every Config path of its tag
//! type does to run time. The loader refuses a model that leaves a path out,
//! names a path the tag lacks, or reads a path in its laws that `[effects]`
//! does not tie to that budget; the unit tests require every file to load
//! and every built target to have a file.
//!
//! A model's `[[manual]]` rows are representative settings for the user
//! manual: [`Target::manual_table`] renders them, and a unit test keeps the
//! tables in `host/docs/src/apps/tagmonitor.md` equal to the rendering. The
//! design is `docs/shared/design/run-time-estimates.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::LazyLock;

use prost_reflect::{DynamicMessage, FieldDescriptor, Kind, ReflectMessage, Value};
use serde::Deserialize;

use crate::configshape::ConfigShape;
use crate::proto::{Config, TagType};

/// Every target's endurance.toml: (target directory name, text), by name.
const EMBEDDED_FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/endurancefiles.rs"));

/// The text of `embedded/tags/common/cells.toml`.
const EMBEDDED_CELLS: &str = include!(concat!(env!("OUT_DIR"), "/cells.rs"));

/// The only schema version of either file this code reads.
const SCHEMA: u32 = 1;

/// Microcoulombs in one milliampere-hour.
const UC_PER_MAH: f64 = 3.6e6;

/// Seconds in a day.
const DAY_S: f64 = 86_400.0;

/// `active_interval.end_epoch` meaning "no end": the firmware's `INT32_MAX`.
const OPEN_END: i32 = i32::MAX;

/// Seconds in one unit of `Config.start_delay`, which counts minutes
/// (`proto/tagdata.proto`).
const START_DELAY_UNIT_S: i64 = 60;

// ---------------------------------------------------------------------------
// The files' contents
// ---------------------------------------------------------------------------

/// One battery cell from `cells.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    /// What endurance files call it, such as `"MS621FE"`.
    pub id: String,
    /// What a user is shown, such as `"MS621FE-FL11E, 5.5 mAh"`.
    pub name: String,
    /// Chemistry and nominal voltage, as free text.
    pub chemistry: String,
    /// Nominal capacity, mAh, with no derating.
    pub capacity_mah: f64,
    /// Mass, mg, where known.
    #[serde(default)]
    pub mass_mg: Option<f64>,
    /// Where the capacity comes from.
    pub source: String,
}

/// `cells.toml` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellsFile {
    /// Must be [`SCHEMA`].
    schema: u32,
    /// The cells, in the file's order.
    cell: Vec<Cell>,
}

/// A measured figure: the value to quote, the spread on record, and where it
/// was measured.
///
/// `low` and `high` default to `value`; the loader requires
/// `low <= value <= high`, all finite and not negative.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    /// The figure to quote.
    pub value: f64,
    /// The smallest figure on record, if it differs from `value`.
    #[serde(default)]
    pub low: Option<f64>,
    /// The largest figure on record, if it differs from `value`.
    #[serde(default)]
    pub high: Option<f64>,
    /// The results entry or document the figure comes from.
    pub source: String,
}

impl Param {
    /// The figure as a [`Spread`] of the parameter itself (low is smallest).
    fn spread(&self) -> Spread {
        Spread {
            low: self.low.unwrap_or(self.value),
            value: self.value,
            high: self.high.unwrap_or(self.value),
        }
    }
}

/// One measured point of an interpolated term: the figure at `at`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    /// The field's value the point was measured at (an enum's number).
    pub at: f64,
    /// The figure to quote there.
    pub value: f64,
    /// The smallest figure on record there, if it differs.
    #[serde(default)]
    pub low: Option<f64>,
    /// The largest figure on record there, if it differs.
    #[serde(default)]
    pub high: Option<f64>,
}

impl Point {
    /// The point's figure as a [`Spread`] (low is smallest).
    fn spread(&self) -> Spread {
        Spread {
            low: self.low.unwrap_or(self.value),
            value: self.value,
            high: self.high.unwrap_or(self.value),
        }
    }
}

/// A number a law needs: either fixed in the file, or read from a Config
/// field.
///
/// Exactly one of `fixed` and `path` is given. A numeric or boolean field is
/// read as its value (a boolean as 0 or 1); an enum field as its number,
/// unless `table` maps the enum's value names to the figure, as
/// `bittag_log`'s record periods are.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quantity {
    /// A fixed figure.
    #[serde(default)]
    pub fixed: Option<f64>,
    /// The dotted Config path to read, such as `"period"`.
    #[serde(default)]
    pub path: Option<String>,
    /// For an enum field: the figure for each enum value name.
    #[serde(default)]
    pub table: Option<BTreeMap<String, f64>>,
}

/// Bouts of activity per second at each [`ActivityLevel`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoutRates {
    /// Bouts per second at 10% of the time active.
    #[serde(rename = "10%")]
    pub active10: f64,
    /// Bouts per second at 15% of the time active.
    #[serde(rename = "15%")]
    pub active15: f64,
    /// Bouts per second at 20% of the time active.
    #[serde(rename = "20%")]
    pub active20: f64,
}

impl BoutRates {
    /// The bout rate for `level`, per second.
    fn at(&self, level: ActivityLevel) -> f64 {
        match level {
            ActivityLevel::Active10 => self.active10,
            ActivityLevel::Active15 => self.active15,
            ActivityLevel::Active20 => self.active20,
            ActivityLevel::Still => 0.0,
        }
    }
}

/// One term of a model's running current; the terms are summed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EnergyTerm {
    /// A fixed current, such as the floor between samples.
    Constant {
        /// The current, µA.
        current_ua: Param,
    },
    /// A charge spent once per record: `charge_uc / interval_s`.
    PerRecord {
        /// A boolean Config path: the term counts only when it is set.
        #[serde(default)]
        when: Option<String>,
        /// The charge per record, µC.
        charge_uc: Param,
        /// Seconds between records.
        interval_s: Quantity,
        /// The shortest interval the law holds for; shorter is not
        /// estimated.
        #[serde(default)]
        min_interval_s: Option<f64>,
        /// The longest interval the law holds for; longer is not estimated.
        #[serde(default)]
        max_interval_s: Option<f64>,
    },
    /// A current measured at several values of one field, interpolated
    /// linearly between them; a value outside the points is not estimated.
    Table {
        /// The dotted Config path the current depends on.
        path: String,
        /// The measured points, µA, in increasing `at`.
        current_ua: Vec<Point>,
        /// Where the points were measured.
        source: String,
    },
    /// Activity: a charge per bout times the bout rate of the user's
    /// activity level.
    Activity {
        /// The Config path of the inactivity count the charge depends on.
        inactivity: String,
        /// The charge per bout, µC, at measured inactivity counts in
        /// increasing `at`. Interpolated between them; outside them, the
        /// nearest is used and the estimate says so.
        charge_per_bout_uc: Vec<Point>,
        /// Bouts per second at each activity level.
        bouts_per_s: BoutRates,
        /// Where the charges and rates come from, and what is assumed.
        source: String,
    },
}

/// A current that applies in one part of the schedule.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct SegmentFile {
    /// The current, µA.
    current_ua: Param,
}

/// One limit on how many records a tag can store.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    /// What fills, as shown to a user, such as `"external flash"`.
    pub name: String,
    /// Records it holds, on the board the figures describe.
    pub records: u64,
    /// Records in each page of the tag's data log, in the format this limit
    /// applies to. With a tag attached, the limit is the tag's own page count
    /// ([`TagStorage::pages`]) times this; without one, or without this,
    /// `records` is used. `records` must be a whole number of pages.
    #[serde(default)]
    pub records_per_page: Option<u64>,
    /// A boolean Config path: the limit applies only when it is set.
    #[serde(default)]
    pub when: Option<String>,
    /// A boolean Config path: the limit applies only when it is not set.
    #[serde(default)]
    pub unless: Option<String>,
    /// Where the capacity comes from.
    pub source: String,
}

/// One row of the user manual's table, as written: a label and the settings
/// that differ from the tag type's default configuration.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManualRowFile {
    /// The row's first cell, such as `"60 s period"`.
    label: String,
    /// Config path to value: a number, a boolean, or an enum value's name.
    #[serde(default)]
    set: BTreeMap<String, toml::Value>,
    /// Percent of the time active, for a model with an activity term
    /// (default 20).
    #[serde(default)]
    activity: Option<u32>,
}

/// One row of the user manual's run-time table: a representative setting.
#[derive(Debug, Clone, PartialEq)]
pub struct ManualRow {
    /// The row's first cell.
    pub label: String,
    /// The tag type's default configuration with the row's settings, an
    /// open-ended schedule starting at once, and no hibernation.
    pub config: Config,
    /// The activity level assumed.
    pub activity: ActivityLevel,
}

/// How fast a tag stores records, and what it stores them in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    /// Seconds between records; exclusive with `records_per_s`.
    #[serde(default)]
    pub interval_s: Option<Quantity>,
    /// Records per second; exclusive with `interval_s`.
    #[serde(default)]
    pub records_per_s: Option<Quantity>,
    /// The limits; every one that applies is checked, and the first to fill
    /// binds.
    pub limit: Vec<Limit>,
}

/// An endurance.toml as written: a model, or a `no_data` reason.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetFile {
    /// Must be [`SCHEMA`].
    schema: u32,
    /// The target directory's name.
    target: String,
    /// The TagType name the target builds; absent only for a program that
    /// is not a tag.
    #[serde(default)]
    tag_type: Option<String>,
    /// Whether this target speaks for its tag type when no tag is attached.
    #[serde(default)]
    default_for_type: bool,
    /// Why there is no model; exclusive with every model field.
    #[serde(default)]
    no_data: Option<String>,
    /// The `TAG_IDENTITY_DATA_LAYOUT_VERSION` the storage figures describe.
    #[serde(default)]
    data_layout_version: Option<u32>,
    /// The newest firmware the figures were measured on.
    #[serde(default)]
    measured_firmware: Option<String>,
    /// The supply the figures were measured at, V.
    #[serde(default)]
    supply_v: Option<f64>,
    /// The cell ids the board accepts.
    #[serde(default)]
    cells: Vec<String>,
    /// The cell assumed until the user picks another.
    #[serde(default)]
    default_cell: Option<String>,
    /// The current before the start and after the end.
    #[serde(default)]
    idle: Option<SegmentFile>,
    /// The current while hibernating, if measured.
    #[serde(default)]
    hibernate: Option<SegmentFile>,
    /// The running current's terms.
    #[serde(default)]
    energy: Vec<EnergyTerm>,
    /// The storage model.
    #[serde(default)]
    storage: Option<Storage>,
    /// What each Config path does to run time, unparsed.
    #[serde(default)]
    effects: BTreeMap<String, String>,
    /// The user manual's table: representative settings, in order.
    #[serde(default)]
    manual: Vec<ManualRowFile>,
}

// ---------------------------------------------------------------------------
// The validated table
// ---------------------------------------------------------------------------

/// What a Config path does to a tag's run time, from a model's `[effects]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectKind {
    /// It changes the running current.
    Energy,
    /// It changes how fast storage fills, or how much it holds.
    Storage,
    /// It changes when the tag collects.
    Schedule,
    /// It changes neither; the reason gives the evidence.
    None,
    /// It may change run time, but the model does not know how; the reason
    /// says why.
    Unmodelled,
}

/// One `[effects]` entry, parsed from `"energy, storage"` or
/// `"none: <reason>"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    /// What the path changes. `None` and `Unmodelled` stand alone.
    pub kinds: BTreeSet<EffectKind>,
    /// The text after `": "`; required for `none` and `unmodelled`.
    pub reason: Option<String>,
}

/// A target with a model: everything [`Target::estimate`] needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The `TAG_IDENTITY_DATA_LAYOUT_VERSION` the storage figures describe.
    pub data_layout_version: u32,
    /// The newest firmware the figures were measured on.
    pub measured_firmware: String,
    /// The supply the figures were measured at, V.
    pub supply_v: f64,
    /// The cell ids the board accepts, all present in `cells.toml`.
    pub cells: Vec<String>,
    /// The cell assumed until the user picks another; one of `cells`.
    pub default_cell: String,
    /// The current before the start and after the end, µA.
    pub idle_ua: Param,
    /// The current while hibernating, µA; `None` when not measured, when
    /// hibernation is charged at the running current.
    pub hibernate_ua: Option<Param>,
    /// The running current's terms, summed.
    pub energy: Vec<EnergyTerm>,
    /// The storage model.
    pub storage: Storage,
    /// What every Config path of the tag type does to run time.
    pub effects: BTreeMap<String, Effect>,
    /// The user manual's table rows ([`Target::manual_table`]); empty when
    /// the manual shows no table for the target.
    pub manual: Vec<ManualRow>,
}

impl Model {
    /// Whether the running current depends on the user's activity level.
    pub fn has_activity(&self) -> bool {
        self.energy
            .iter()
            .any(|t| matches!(t, EnergyTerm::Activity { .. }))
    }
}

/// What a target's file holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    /// A model.
    Model(Box<Model>),
    /// No model, and why, as a user should be told it.
    NoData(String),
}

/// One firmware target's endurance file, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The target directory's name, such as `"PresTag"`.
    pub name: String,
    /// The tag type it builds; `None` for a program that is not a tag.
    pub tag_type: Option<TagType>,
    /// Whether it speaks for its tag type when no tag is attached.
    pub default_for_type: bool,
    /// Its model, or why it has none.
    pub data: Data,
}

/// Everything read from the embedded files.
struct Table {
    /// The cells, in `cells.toml`'s order.
    cells: Vec<Cell>,
    /// The targets that loaded, by name.
    targets: BTreeMap<String, Target>,
    /// One message per file, or per problem in `cells.toml`, that failed.
    errors: Vec<String>,
}

/// The table, built from the embedded files on first use.
static TABLE: LazyLock<Table> = LazyLock::new(build_table);

/// Reads `cells.toml` and every endurance file into a [`Table`].
///
/// A file that does not parse or validate is skipped, and noted on stderr
/// and in `errors`, rather than failing the whole table; the unit tests
/// require `errors` to be empty. So is a second `default_for_type` target
/// for one tag type.
fn build_table() -> Table {
    let mut errors = Vec::new();
    let cells = match toml::from_str::<CellsFile>(EMBEDDED_CELLS) {
        Ok(f) if f.schema == SCHEMA => f.cell,
        Ok(f) => {
            errors.push(format!("cells.toml: schema {} is not {SCHEMA}", f.schema));
            Vec::new()
        }
        Err(e) => {
            errors.push(format!("cells.toml: {e}"));
            Vec::new()
        }
    };
    let mut targets = BTreeMap::new();
    let mut defaults: BTreeMap<i32, String> = BTreeMap::new();
    for (dir, text) in EMBEDDED_FILES {
        match load_target(dir, text, &cells) {
            Ok(target) => {
                if target.default_for_type
                    && let Some(t) = target.tag_type
                    && let Some(other) = defaults.insert(t as i32, target.name.clone())
                {
                    errors.push(format!(
                        "{dir}/endurance.toml: {} already has a default target, {other}",
                        t.as_str_name()
                    ));
                    continue;
                }
                targets.insert(target.name.clone(), target);
            }
            Err(e) => errors.push(format!("{dir}/endurance.toml: {e}")),
        }
    }
    for e in &errors {
        eprintln!("endurance: skipping {e}");
    }
    Table {
        cells,
        targets,
        errors,
    }
}

/// Parses and validates one endurance file found in directory `dir`.
fn load_target(dir: &str, text: &str, cells: &[Cell]) -> Result<Target, String> {
    let f: TargetFile = toml::from_str(text).map_err(|e| e.to_string())?;
    if f.schema != SCHEMA {
        return Err(format!("schema {} is not {SCHEMA}", f.schema));
    }
    if f.target != dir {
        return Err(format!("target {:?} is not its directory's name", f.target));
    }
    let tag_type = match &f.tag_type {
        None => None,
        Some(name) => Some(
            TagType::from_str_name(name)
                .filter(|t| *t != TagType::TagUnspecified)
                .ok_or_else(|| format!("no tag type {name}"))?,
        ),
    };
    let default_for_type = f.default_for_type;
    if default_for_type && tag_type.is_none() {
        return Err("default_for_type needs a tag_type".into());
    }
    let data = match f.no_data {
        Some(reason) => {
            let has_model = f.data_layout_version.is_some()
                || f.measured_firmware.is_some()
                || f.supply_v.is_some()
                || !f.cells.is_empty()
                || f.default_cell.is_some()
                || f.idle.is_some()
                || f.hibernate.is_some()
                || !f.energy.is_empty()
                || f.storage.is_some()
                || !f.effects.is_empty()
                || !f.manual.is_empty();
            if has_model {
                return Err("no_data excludes every model field".into());
            }
            if reason.trim().is_empty() {
                return Err("no_data needs a reason".into());
            }
            Data::NoData(reason)
        }
        None => {
            let tag_type = tag_type.ok_or("a model needs a tag_type")?;
            Data::Model(Box::new(load_model(f, tag_type, cells)?))
        }
    };
    Ok(Target {
        name: dir.to_owned(),
        tag_type,
        default_for_type,
        data,
    })
}

/// The field a dotted Config path names, or `None` when it names none.
fn field_at(path: &str) -> Option<FieldDescriptor> {
    let mut message = Config::default().descriptor();
    let mut segs = path.split('.').peekable();
    while let Some(seg) = segs.next() {
        let field = message.get_field_by_name(seg)?;
        if segs.peek().is_none() {
            return Some(field);
        }
        message = field.kind().as_message()?.clone();
    }
    None
}

/// What [`check_path`] requires of a field.
#[derive(Clone, Copy, PartialEq)]
enum Need {
    /// A boolean, for `when` and `unless`.
    Bool,
    /// A number or an enum, for a [`Quantity`] or a table.
    Number,
    /// An enum, for a [`Quantity`] with a `table`.
    Enum,
}

/// Checks that `path` is a field of `shape`, not under a repeated field,
/// of the kind `need` asks for, and that `[effects]` ties it to `budget`.
fn check_path(
    path: &str,
    need: Need,
    budget: EffectKind,
    shape: &ConfigShape,
    effects: &BTreeMap<String, Effect>,
) -> Result<(), String> {
    if !ConfigShape::is_config_path(path) || !shape.has(path) {
        return Err(format!("{path} is not a field of this tag type"));
    }
    let field = field_at(path).ok_or_else(|| format!("{path} is not a Config field"))?;
    if field.is_list() || path.starts_with("hibernate") {
        return Err(format!("{path} is a repeated field"));
    }
    let ok = matches!(
        (need, field.kind()),
        (Need::Bool, Kind::Bool)
            | (Need::Enum, Kind::Enum(_))
            | (
                Need::Number,
                Kind::Enum(_)
                    | Kind::Uint32
                    | Kind::Int32
                    | Kind::Uint64
                    | Kind::Int64
                    | Kind::Float
                    | Kind::Double
                    | Kind::Fixed32
                    | Kind::Fixed64
                    | Kind::Sfixed32
                    | Kind::Sfixed64
                    | Kind::Sint32
                    | Kind::Sint64,
            )
    );
    if !ok {
        return Err(format!("{path} is not the kind of field this use needs"));
    }
    match effect_for(path, effects) {
        Some(e) if e.kinds.contains(&budget) => Ok(()),
        _ => Err(format!(
            "{path} is read by the {} model, but [effects] does not say so",
            if budget == EffectKind::Energy {
                "energy"
            } else {
                "storage"
            }
        )),
    }
}

/// The `[effects]` entry for `path`, or for its nearest ancestor.
fn effect_for<'a>(path: &str, effects: &'a BTreeMap<String, Effect>) -> Option<&'a Effect> {
    let mut p = path;
    loop {
        if let Some(e) = effects.get(p) {
            return Some(e);
        }
        p = &p[..p.rfind('.')?];
    }
}

/// Parses one `[effects]` value.
fn parse_effect(text: &str) -> Result<Effect, String> {
    let (head, reason) = match text.split_once(':') {
        Some((h, r)) => (h, Some(r.trim().to_owned()).filter(|r| !r.is_empty())),
        None => (text, None),
    };
    let mut kinds = BTreeSet::new();
    for word in head.split(',').map(str::trim) {
        kinds.insert(match word {
            "energy" => EffectKind::Energy,
            "storage" => EffectKind::Storage,
            "schedule" => EffectKind::Schedule,
            "none" => EffectKind::None,
            "unmodelled" => EffectKind::Unmodelled,
            _ => return Err(format!("unknown effect {word:?}")),
        });
    }
    let alone = kinds.contains(&EffectKind::None) || kinds.contains(&EffectKind::Unmodelled);
    if alone && kinds.len() > 1 {
        return Err(format!("{text:?}: none and unmodelled stand alone"));
    }
    if alone && reason.is_none() {
        return Err(format!("{text:?}: none and unmodelled need a reason"));
    }
    Ok(Effect { kinds, reason })
}

/// Checks a [`Param`]: finite, not negative, `low <= value <= high`, and a
/// source.
fn check_param(name: &str, p: &Param) -> Result<(), String> {
    check_spread(name, &p.spread())?;
    if p.source.trim().is_empty() {
        return Err(format!("{name} has no source"));
    }
    Ok(())
}

/// Checks a figure's spread: finite, not negative, `low <= value <= high`.
fn check_spread(name: &str, s: &Spread) -> Result<(), String> {
    let finite = [s.low, s.value, s.high]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0);
    if !finite || s.low > s.value || s.value > s.high {
        return Err(format!(
            "{name} must be finite, not negative, and low <= value <= high"
        ));
    }
    Ok(())
}

/// Checks interpolation points: at least one, `at` strictly increasing,
/// each figure valid.
fn check_points(name: &str, points: &[Point]) -> Result<(), String> {
    if points.is_empty() {
        return Err(format!("{name} has no points"));
    }
    if points.windows(2).any(|w| w[0].at >= w[1].at) {
        return Err(format!("{name}: points must be in increasing `at`"));
    }
    points
        .iter()
        .try_for_each(|p| check_spread(&format!("{name} at {}", p.at), &p.spread()))
}

/// Checks a [`Quantity`]: one of `fixed` or `path`, a positive fixed figure,
/// a `table` only on an enum and only with names the enum has.
fn check_quantity(
    name: &str,
    q: &Quantity,
    budget: EffectKind,
    shape: &ConfigShape,
    effects: &BTreeMap<String, Effect>,
) -> Result<(), String> {
    match (&q.fixed, &q.path, &q.table) {
        (Some(v), None, None) if v.is_finite() && *v > 0.0 => Ok(()),
        (None, Some(path), None) => check_path(path, Need::Number, budget, shape, effects),
        (None, Some(path), Some(table)) => {
            check_path(path, Need::Enum, budget, shape, effects)?;
            let field = field_at(path).ok_or("unreachable")?;
            let en = field.kind().as_enum().cloned().ok_or("unreachable")?;
            for (key, v) in table {
                if en.get_value_by_name(key).is_none() {
                    return Err(format!("{name}: {path} has no value {key}"));
                }
                if !(v.is_finite() && *v > 0.0) {
                    return Err(format!("{name}: {key} must be positive"));
                }
            }
            Ok(())
        }
        _ => Err(format!(
            "{name} needs either a positive `fixed`, or a `path` (with an optional `table`)"
        )),
    }
}

/// Validates a model's fields against `cells` and the shape of `tag_type`.
fn load_model(f: TargetFile, tag_type: TagType, cells: &[Cell]) -> Result<Model, String> {
    let shape = ConfigShape::for_tag(tag_type);
    if shape.paths().is_empty() {
        return Err(format!(
            "{} has no default configuration",
            tag_type.as_str_name()
        ));
    }

    // Effects first: the laws' paths are checked against them.
    let mut effects = BTreeMap::new();
    for (path, text) in &f.effects {
        if !ConfigShape::is_config_path(path) || !shape.has(path) {
            return Err(format!("[effects] names {path}, which this tag type lacks"));
        }
        effects.insert(
            path.clone(),
            parse_effect(text).map_err(|e| format!("[effects] {path}: {e}"))?,
        );
    }
    let uncovered: Vec<&String> = shape
        .paths()
        .iter()
        .filter(|p| {
            let leaf = !shape.paths().iter().any(|q| {
                q.len() > p.len() && q.starts_with(p.as_str()) && q.as_bytes()[p.len()] == b'.'
            });
            leaf && effect_for(p, &effects).is_none()
        })
        .collect();
    if !uncovered.is_empty() {
        return Err(format!(
            "[effects] says nothing about {}",
            uncovered
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let missing = |what: &str| format!("a model needs {what}");
    let data_layout_version = f
        .data_layout_version
        .ok_or_else(|| missing("data_layout_version"))?;
    let measured_firmware = f
        .measured_firmware
        .ok_or_else(|| missing("measured_firmware"))?;
    let supply_v = f.supply_v.ok_or_else(|| missing("supply_v"))?;
    if f.cells.is_empty() {
        return Err(missing("cells"));
    }
    if let Some(c) = f.cells.iter().find(|c| !cells.iter().any(|k| &k.id == *c)) {
        return Err(format!("cell {c} is not in cells.toml"));
    }
    let default_cell = f.default_cell.ok_or_else(|| missing("default_cell"))?;
    if !f.cells.contains(&default_cell) {
        return Err(format!("default_cell {default_cell} is not in cells"));
    }
    let idle_ua = f.idle.ok_or_else(|| missing("[idle]"))?.current_ua;
    check_param("idle current", &idle_ua)?;
    let hibernate_ua = f.hibernate.map(|h| h.current_ua);
    if let Some(h) = &hibernate_ua {
        check_param("hibernate current", h)?;
    }

    if f.energy.is_empty() {
        return Err(missing("[[energy]] terms"));
    }
    let energy = EffectKind::Energy;
    for (i, term) in f.energy.iter().enumerate() {
        let name = format!("[[energy]] {}", i + 1);
        match term {
            EnergyTerm::Constant { current_ua } => check_param(&name, current_ua)?,
            EnergyTerm::PerRecord {
                when,
                charge_uc,
                interval_s,
                min_interval_s,
                max_interval_s,
            } => {
                if let Some(w) = when {
                    check_path(w, Need::Bool, energy, shape, &effects)?;
                }
                check_param(&name, charge_uc)?;
                check_quantity(&name, interval_s, energy, shape, &effects)?;
                if let (Some(lo), Some(hi)) = (min_interval_s, max_interval_s)
                    && lo > hi
                {
                    return Err(format!("{name}: min_interval_s exceeds max_interval_s"));
                }
            }
            EnergyTerm::Table {
                path,
                current_ua,
                source,
            } => {
                check_path(path, Need::Number, energy, shape, &effects)?;
                check_points(&name, current_ua)?;
                if source.trim().is_empty() {
                    return Err(format!("{name} has no source"));
                }
            }
            EnergyTerm::Activity {
                inactivity,
                charge_per_bout_uc,
                bouts_per_s,
                source,
            } => {
                check_path(inactivity, Need::Number, energy, shape, &effects)?;
                check_points(&name, charge_per_bout_uc)?;
                let rates = [
                    bouts_per_s.active10,
                    bouts_per_s.active15,
                    bouts_per_s.active20,
                ];
                if rates.iter().any(|r| !(r.is_finite() && *r >= 0.0)) {
                    return Err(format!("{name}: bout rates must not be negative"));
                }
                if source.trim().is_empty() {
                    return Err(format!("{name} has no source"));
                }
            }
        }
    }

    let storage = f.storage.ok_or_else(|| missing("[storage]"))?;
    let sto = EffectKind::Storage;
    match (&storage.interval_s, &storage.records_per_s) {
        (Some(q), None) => check_quantity("[storage] interval_s", q, sto, shape, &effects)?,
        (None, Some(q)) => check_quantity("[storage] records_per_s", q, sto, shape, &effects)?,
        _ => return Err("[storage] needs one of interval_s and records_per_s".into()),
    }
    if storage.limit.is_empty() {
        return Err(missing("[[storage.limit]]"));
    }
    for limit in &storage.limit {
        for p in limit.when.iter().chain(&limit.unless) {
            check_path(p, Need::Bool, sto, shape, &effects)?;
        }
        if limit.records == 0 || limit.source.trim().is_empty() {
            return Err(format!(
                "storage limit {:?} needs records and a source",
                limit.name
            ));
        }
    }
    // Every limit that counts pages must count the same pages.
    let mut pages = BTreeSet::new();
    for limit in &storage.limit {
        if let Some(per) = limit.records_per_page {
            if per == 0 || limit.records % per != 0 {
                return Err(format!(
                    "storage limit {:?}: records is not a whole number of {per}-record pages",
                    limit.name
                ));
            }
            pages.insert(limit.records / per);
        }
    }
    if pages.len() > 1 {
        return Err(format!(
            "the storage limits count different numbers of pages: {pages:?}"
        ));
    }

    let has_activity = f
        .energy
        .iter()
        .any(|t| matches!(t, EnergyTerm::Activity { .. }));
    let manual = f
        .manual
        .into_iter()
        .map(|row| manual_row(row, tag_type, &effects, has_activity))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Model {
        data_layout_version,
        measured_firmware,
        supply_v,
        cells: f.cells,
        default_cell,
        idle_ua,
        hibernate_ua,
        energy: f.energy,
        storage,
        effects,
        manual,
    })
}

/// Validates one `[[manual]]` row and builds its configuration: the tag
/// type's default with the row's settings, started at once, never ending,
/// with no hibernation, so the figures count from the start of logging.
fn manual_row(
    row: ManualRowFile,
    tag_type: TagType,
    effects: &BTreeMap<String, Effect>,
    has_activity: bool,
) -> Result<ManualRow, String> {
    let what = format!("[[manual]] {:?}", row.label);
    if row.label.trim().is_empty() {
        return Err("[[manual]] needs a label".into());
    }
    let mut config = ConfigShape::default_config(tag_type)
        .ok_or_else(|| format!("{what}: the tag type has no default configuration"))?;
    let mut dynamic = config.transcode_to_dynamic();
    for (path, value) in &row.set {
        if !effects.contains_key(path) {
            return Err(format!("{what} sets {path}, which [effects] does not list"));
        }
        set_field(&mut dynamic, path, value).map_err(|e| format!("{what} {path}: {e}"))?;
    }
    config = dynamic
        .transcode_to::<Config>()
        .map_err(|e| format!("{what}: {e}"))?;
    config.start_delay = 0;
    config.active_interval = Some(crate::proto::config::Interval {
        start_epoch: 0,
        end_epoch: OPEN_END,
    });
    config.hibernate.clear();
    let activity = match row.activity {
        None => ActivityLevel::default(),
        Some(_) if !has_activity => {
            return Err(format!(
                "{what} sets activity, which the model does not use"
            ));
        }
        Some(p) => ActivityLevel::ALL
            .into_iter()
            .find(|a| a.percent() == p)
            .ok_or_else(|| format!("{what}: activity {p} is not 10, 15 or 20"))?,
    };
    Ok(ManualRow {
        label: row.label,
        config,
        activity,
    })
}

/// Sets the field at dotted `path` in `message` to `value`, converted to the
/// field's type: an integer or float for a number, a boolean, or a value name
/// for an enum. Intermediate messages are created as needed.
fn set_field(message: &mut DynamicMessage, path: &str, value: &toml::Value) -> Result<(), String> {
    let (head, rest) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path, None),
    };
    let field = message
        .descriptor()
        .get_field_by_name(head)
        .ok_or_else(|| format!("no field {head}"))?;
    if let Some(rest) = rest {
        return match message.get_field_mut(&field) {
            Value::Message(m) => set_field(m, rest, value),
            _ => Err(format!("{head} is not a message")),
        };
    }
    let wrong = || format!("{value} does not fit a {:?} field", field.kind());
    let int = || value.as_integer().ok_or_else(wrong);
    let float = || {
        value
            .as_float()
            .or_else(|| value.as_integer().map(|i| i as f64))
            .ok_or_else(wrong)
    };
    let v = match field.kind() {
        Kind::Bool => Value::Bool(value.as_bool().ok_or_else(wrong)?),
        Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => {
            Value::I32(i32::try_from(int()?).map_err(|_| wrong())?)
        }
        Kind::Uint32 | Kind::Fixed32 => Value::U32(u32::try_from(int()?).map_err(|_| wrong())?),
        Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => Value::I64(int()?),
        Kind::Uint64 | Kind::Fixed64 => Value::U64(u64::try_from(int()?).map_err(|_| wrong())?),
        Kind::Float => Value::F32(float()? as f32),
        Kind::Double => Value::F64(float()?),
        Kind::Enum(e) => {
            let name = value.as_str().ok_or_else(wrong)?;
            let v = e
                .get_value_by_name(name)
                .ok_or_else(|| format!("{} has no value {name}", e.name()))?;
            Value::EnumNumber(v.number())
        }
        _ => return Err(wrong()),
    };
    message.set_field(&field, v);
    Ok(())
}

// ---------------------------------------------------------------------------
// Looking targets up
// ---------------------------------------------------------------------------

/// Every cell in `cells.toml`, in its order.
pub fn cells() -> &'static [Cell] {
    &TABLE.cells
}

/// The cell with id `id`.
pub fn cell(id: &str) -> Option<&'static Cell> {
    TABLE.cells.iter().find(|c| c.id == id)
}

/// Every target with an endurance file that loaded, by name.
pub fn targets() -> impl Iterator<Item = &'static Target> {
    TABLE.targets.values()
}

/// The target named `name`, such as `"PresTag"`.
pub fn target(name: &str) -> Option<&'static Target> {
    TABLE.targets.get(name)
}

/// The target a tag reports in `TagInfo.source_path`, the repository-relative
/// path of the target it was built from (`"embedded/tags/PresTag"`): the last
/// path component names it. `None` when that names no target with a file.
pub fn for_source_path(source_path: &str) -> Option<&'static Target> {
    let name = source_path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    target(name)
}

/// The target that speaks for `tag_type` when no tag is attached (its file
/// sets `default_for_type`), which may itself have no data.
pub fn default_for_type(tag_type: TagType) -> Option<&'static Target> {
    TABLE
        .targets
        .values()
        .find(|t| t.default_for_type && t.tag_type == Some(tag_type))
}

/// One message per file, or per problem in `cells.toml`, that failed to
/// load, naming the file and the reason; empty when everything loaded.
pub fn load_errors() -> &'static [String] {
    &TABLE.errors
}

// ---------------------------------------------------------------------------
// Estimating
// ---------------------------------------------------------------------------

/// How active the animal is assumed to be: the share of the time it is
/// moving. A model with an `activity` term turns this into a bout rate.
///
/// [`ActivityLevel::ALL`] lists the levels a user chooses from; `Still` is
/// not one of them. It is the bench's case, no movement at all, which the
/// release check qualifies against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityLevel {
    /// Never active: the tag on a still bench.
    Still,
    /// 10% of the time active.
    Active10,
    /// 15% of the time active.
    Active15,
    /// 20% of the time active, the default.
    #[default]
    Active20,
}

impl ActivityLevel {
    /// The levels a user chooses from, least active first; not `Still`.
    pub const ALL: [ActivityLevel; 3] = [Self::Active10, Self::Active15, Self::Active20];

    /// The share of the time active, percent.
    pub fn percent(self) -> u32 {
        match self {
            Self::Still => 0,
            Self::Active10 => 10,
            Self::Active15 => 15,
            Self::Active20 => 20,
        }
    }
}

/// What an estimate assumes beyond the configuration.
#[derive(Debug, Clone, Default)]
pub struct Inputs<'a> {
    /// The cell id; `None` for the target's default cell.
    pub cell: Option<&'a str>,
    /// How active the animal is assumed to be.
    pub activity: ActivityLevel,
    /// The time the estimate is made, seconds since the epoch.
    pub now_epoch_s: i64,
    /// What the attached tag's identity record says about its data log;
    /// `None` when no tag is attached or it has no record, when the file's
    /// figures are assumed.
    pub tag_storage: Option<TagStorage>,
}

/// The attached tag's data log, from its firmware identity record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagStorage {
    /// `TAG_IDENTITY_DATA_LAYOUT_VERSION`: storage is estimated only when it
    /// is the file's `data_layout_version`.
    pub layout_version: u32,
    /// Pages the data log can fill
    /// ([`IdentityRecord::storage_pages`](crate::recovery::IdentityRecord::storage_pages)),
    /// when the record says.
    pub pages: Option<u64>,
}

impl TagStorage {
    /// The storage facts in `record`; `None` when it has no data format.
    pub fn from_identity(record: &crate::recovery::IdentityRecord) -> Option<Self> {
        Some(Self {
            layout_version: record.data_format?.layout_version,
            pages: record.storage_pages(),
        })
    }
}

/// A figure as a range: `low` from the worst parameters on record, `high`
/// from the best, `value` from the quoted ones.
///
/// For a current, `low` is the smallest current; for days, `low` is the
/// fewest days. Every energy figure rests on nominal capacity, so it is an
/// upper bound however it is read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    /// The worst end (fewest days; smallest parameter).
    pub low: f64,
    /// From the quoted parameters.
    pub value: f64,
    /// The best end (most days; largest parameter).
    pub high: f64,
}

impl Spread {
    /// A figure with no spread.
    fn exact(v: f64) -> Spread {
        Spread {
            low: v,
            value: v,
            high: v,
        }
    }

    /// The sum of two spreads, end by end.
    fn plus(self, o: Spread) -> Spread {
        Spread {
            low: self.low + o.low,
            value: self.value + o.value,
            high: self.high + o.high,
        }
    }

    /// Every end times `k`, which is not negative.
    fn times(self, k: f64) -> Spread {
        Spread {
            low: self.low * k,
            value: self.value * k,
            high: self.high * k,
        }
    }
}

/// Why a figure was not estimated, as a user should be told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withheld {
    /// The reason, a sentence fragment such as `"lsm6.odr 50 is outside the
    /// measured 100-1600"`.
    pub reason: String,
}

impl fmt::Display for Withheld {
    /// Writes the reason.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Withheld {}

/// A [`Withheld`] with `reason`.
fn withheld(reason: impl Into<String>) -> Withheld {
    Withheld {
        reason: reason.into(),
    }
}

/// Which budget runs out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    /// The cell empties.
    Energy,
    /// Storage fills.
    Storage,
}

/// When the tag collects, from the configuration and the time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// When collection starts, seconds since the epoch: the later of now plus
    /// `start_delay` and `active_interval.start_epoch`.
    pub start_epoch_s: i64,
    /// When collection ends, or `None` when the schedule has no end.
    pub end_epoch_s: Option<i64>,
    /// The hibernation windows from the start on, merged and in order, as
    /// `(start, end)` seconds since the epoch, clipped to the schedule.
    pub hibernation: Vec<(i64, i64)>,
}

impl Schedule {
    /// The scheduled span from start to end, days; `None` when open-ended.
    pub fn span_days(&self) -> Option<f64> {
        self.end_epoch_s
            .map(|e| (e - self.start_epoch_s) as f64 / DAY_S)
    }
}

/// How a run on this configuration ends, judged on the worst end of each
/// budget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// Every budget outlasts the schedule.
    Outlasts,
    /// `budget` runs out `days_before` days before the schedule ends.
    EndsEarly {
        /// The budget that runs out first.
        budget: Budget,
        /// How long before the scheduled end, days.
        days_before: f64,
    },
    /// The schedule has no end; the binding budget is the answer.
    OpenEnded,
    /// The schedule ends before it starts, so the tag collects nothing.
    EmptySchedule,
    /// A budget was withheld, and the ones known do not end the run early,
    /// so whether it lasts is not known.
    Unknown,
}

/// What a configuration implies for one target's run time.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    /// The target the figures come from.
    pub target: String,
    /// The cell assumed.
    pub cell: Cell,
    /// The activity level assumed, when the model depends on one.
    pub activity: Option<ActivityLevel>,
    /// The current while collecting, µA (`low` the smallest).
    pub running_ua: Result<Spread, Withheld>,
    /// When the tag collects.
    pub schedule: Schedule,
    /// Days of collection, from the start, until the cell empties, ignoring
    /// the scheduled end. An upper bound: nominal capacity.
    pub energy_days: Result<Spread, Withheld>,
    /// Days of collection, from the start, until storage fills, ignoring the
    /// scheduled end; hibernation does not count.
    pub storage_days: Result<Spread, Withheld>,
    /// The name of the storage limit that fills first.
    pub storage_limit: Option<String>,
    /// The budget that runs out first, on the worst ends; `None` when
    /// neither is known.
    pub binding: Option<Budget>,
    /// How the run ends against the schedule.
    pub verdict: Verdict,
    /// Assumptions made beyond the file's measurements, one sentence each.
    pub notes: Vec<String>,
}

/// A Config field's value: its number (an enum's number, a boolean as 0 or
/// 1), and an enum's value name.
fn read_field(config: &DynamicMessage, path: &str) -> Option<(f64, Option<String>)> {
    let mut message = config.clone();
    let segs: Vec<&str> = path.split('.').collect();
    for seg in &segs[..segs.len() - 1] {
        let field = message.descriptor().get_field_by_name(seg)?;
        message = match message.get_field(&field).into_owned() {
            Value::Message(m) => m,
            _ => return None,
        };
    }
    let field = message
        .descriptor()
        .get_field_by_name(segs[segs.len() - 1])?;
    let value = message.get_field(&field).into_owned();
    Some(match value {
        Value::Bool(b) => (f64::from(u8::from(b)), None),
        Value::I32(v) => (f64::from(v), None),
        Value::I64(v) => (v as f64, None),
        Value::U32(v) => (f64::from(v), None),
        Value::U64(v) => (v as f64, None),
        Value::F32(v) => (f64::from(v), None),
        Value::F64(v) => (v, None),
        Value::EnumNumber(n) => {
            let name = field
                .kind()
                .as_enum()
                .and_then(|e| e.get_value(n))
                .map(|v| v.name().to_owned());
            (f64::from(n), name)
        }
        _ => return None,
    })
}

/// Whether the boolean at `path` is set.
fn flag(config: &DynamicMessage, path: &str) -> bool {
    read_field(config, path).is_some_and(|(v, _)| v != 0.0)
}

/// The value of `q` for `config`.
fn quantity(config: &DynamicMessage, q: &Quantity) -> Result<f64, Withheld> {
    if let Some(v) = q.fixed {
        return Ok(v);
    }
    let path = q.path.as_deref().unwrap_or_default();
    let (number, name) =
        read_field(config, path).ok_or_else(|| withheld(format!("{path} cannot be read")))?;
    match (&q.table, name) {
        (Some(table), Some(name)) => table
            .get(&name)
            .copied()
            .ok_or_else(|| withheld(format!("{path} {name} is not modelled"))),
        (Some(_), None) => Err(withheld(format!("{path} has no value name"))),
        (None, _) => Ok(number),
    }
}

/// Interpolates `points` at `x`; `None` outside them.
fn interpolate(points: &[Point], x: f64) -> Option<Spread> {
    let first = points.first()?;
    let last = points.last()?;
    if x < first.at || x > last.at {
        return None;
    }
    for w in points.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if x <= b.at {
            let t = (x - a.at) / (b.at - a.at);
            let (sa, sb) = (a.spread(), b.spread());
            return Some(Spread {
                low: sa.low + t * (sb.low - sa.low),
                value: sa.value + t * (sb.value - sa.value),
                high: sa.high + t * (sb.high - sa.high),
            });
        }
    }
    Some(last.spread())
}

/// The running current for `config`, µA, low end smallest.
fn running_current(
    model: &Model,
    config: &DynamicMessage,
    activity: ActivityLevel,
    notes: &mut Vec<String>,
) -> Result<Spread, Withheld> {
    let mut total = Spread::exact(0.0);
    for term in &model.energy {
        let part = match term {
            EnergyTerm::Constant { current_ua } => current_ua.spread(),
            EnergyTerm::PerRecord {
                when,
                charge_uc,
                interval_s,
                min_interval_s,
                max_interval_s,
            } => {
                if when.as_deref().is_some_and(|w| !flag(config, w)) {
                    continue;
                }
                let t = quantity(config, interval_s)?;
                let name = interval_s.path.as_deref().unwrap_or("the record interval");
                if t <= 0.0 {
                    return Err(withheld(format!("{name} is not set")));
                }
                if let Some(lo) = min_interval_s
                    && t < *lo
                {
                    return Err(withheld(format!(
                        "{name} {t} s is below {lo} s, the shortest the measured law holds for"
                    )));
                }
                if let Some(hi) = max_interval_s
                    && t > *hi
                {
                    return Err(withheld(format!(
                        "{name} {t} s is above {hi} s, the longest the measured law holds for"
                    )));
                }
                charge_uc.spread().times(1.0 / t)
            }
            EnergyTerm::Table {
                path, current_ua, ..
            } => {
                let (x, name) = read_field(config, path)
                    .ok_or_else(|| withheld(format!("{path} cannot be read")))?;
                interpolate(current_ua, x).ok_or_else(|| {
                    withheld(format!(
                        "{path} {} is outside the measured {}-{}",
                        name.unwrap_or_else(|| (x as f32).to_string()),
                        current_ua[0].at,
                        current_ua[current_ua.len() - 1].at
                    ))
                })?
            }
            EnergyTerm::Activity {
                inactivity,
                charge_per_bout_uc: points,
                bouts_per_s,
                ..
            } => {
                let (x, _) = read_field(config, inactivity)
                    .ok_or_else(|| withheld(format!("{inactivity} cannot be read")))?;
                let (lo, hi) = (points[0].at, points[points.len() - 1].at);
                let charge = interpolate(points, x.clamp(lo, hi)).expect("clamped into range");
                if x < lo || x > hi {
                    let used = if x < lo { lo } else { hi };
                    notes.push(format!(
                        "{inactivity} {} is outside the measured {lo}-{hi}; the cost of a bout at {used} is used.",
                        // Configuration fields are f32: print the shortest
                        // text that reads back as the stored value.
                        x as f32
                    ));
                }
                charge.times(bouts_per_s.at(activity))
            }
        };
        total = total.plus(part);
    }
    Ok(total)
}

/// The schedule `config` gives at `now`, for a tag type with `shape`.
fn schedule(config: &Config, shape: &ConfigShape, now: i64) -> Schedule {
    let mut start = now;
    let mut end = None;
    if shape.paths().contains("start_delay") {
        start = start.max(now + i64::from(config.start_delay) * START_DELAY_UNIT_S);
    }
    if shape.paths().contains("active_interval") {
        let interval = config.active_interval.unwrap_or_default();
        start = start.max(i64::from(interval.start_epoch));
        if interval.end_epoch != OPEN_END {
            end = Some(i64::from(interval.end_epoch));
        }
    }
    let mut windows: Vec<(i64, i64)> = Vec::new();
    if shape.paths().contains("hibernate") {
        let stop = end.unwrap_or(i64::MAX);
        let mut raw: Vec<(i64, i64)> = config
            .hibernate
            .iter()
            .map(|h| {
                (
                    i64::from(h.start_epoch).max(start),
                    i64::from(h.end_epoch).min(stop),
                )
            })
            .filter(|(s, e)| s < e)
            .collect();
        raw.sort();
        for (s, e) in raw {
            match windows.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => windows.push((s, e)),
            }
        }
    }
    Schedule {
        start_epoch_s: start,
        end_epoch_s: end,
        hibernation: windows,
    }
}

/// Seconds from `start` until `budget` is spent, at `run` per second while
/// collecting and `hibernating` per second inside `windows`, after
/// `spent_before` was spent before the start. Infinite when nothing is
/// spent while collecting.
fn seconds_until_spent(
    budget: f64,
    spent_before: f64,
    run: f64,
    hibernating: f64,
    start: i64,
    windows: &[(i64, i64)],
) -> f64 {
    let mut left = budget - spent_before;
    if left <= 0.0 {
        return 0.0;
    }
    let mut t = start as f64;
    for &(ws, we) in windows {
        let (ws, we) = (ws as f64, we as f64);
        let running = run * (ws - t);
        if running >= left {
            return t + left / run - start as f64;
        }
        left -= running;
        let asleep = hibernating * (we - ws);
        if hibernating > 0.0 && asleep >= left {
            return ws + left / hibernating - start as f64;
        }
        left -= asleep;
        t = we;
    }
    if run <= 0.0 {
        return f64::INFINITY;
    }
    t + left / run - start as f64
}

impl Target {
    /// What `config` implies for this target's run time.
    ///
    /// `config` is the configuration as Start would send it; only the fields
    /// of this target's tag type are read. Pure: the time is
    /// `inputs.now_epoch_s`.
    ///
    /// # Errors
    ///
    /// [`Withheld`] when the target has no model (its `no_data` reason), or
    /// `inputs.cell` is not one of the target's cells. A budget that cannot
    /// be estimated, such as a rate outside the measured points or storage
    /// on a tag whose data layout differs, is withheld inside the
    /// [`Estimate`] instead, and the other budget still estimated.
    pub fn estimate(&self, config: &Config, inputs: &Inputs<'_>) -> Result<Estimate, Withheld> {
        let model = match &self.data {
            Data::NoData(reason) => {
                return Err(withheld(format!(
                    "No endurance data for {}: {reason}",
                    self.name
                )));
            }
            Data::Model(m) => m,
        };
        let cell_id = inputs.cell.unwrap_or(&model.default_cell);
        if !model.cells.iter().any(|c| c == cell_id) {
            return Err(withheld(format!(
                "{} is not assembled with cell {cell_id}",
                self.name
            )));
        }
        let cell = cell(cell_id)
            .cloned()
            .ok_or_else(|| withheld(format!("cell {cell_id} is not listed")))?;
        let tag_type = self.tag_type.expect("a model has a tag type");
        let shape = ConfigShape::for_tag(tag_type);
        let dynamic = config.transcode_to_dynamic();
        let now = inputs.now_epoch_s;
        let mut notes = Vec::new();

        let schedule = schedule(config, shape, now);
        let start = schedule.start_epoch_s;
        let windows = &schedule.hibernation;

        let running_ua = running_current(model, &dynamic, inputs.activity, &mut notes);
        let energy_days = running_ua.clone().map(|run| {
            let hib = match &model.hibernate_ua {
                Some(p) => p.spread(),
                None => {
                    if !windows.is_empty() {
                        notes.push(
                            "Hibernation is charged at the running current; it has not been measured."
                                .into(),
                        );
                    }
                    run
                }
            };
            let idle = model.idle_ua.spread();
            let capacity_uc = cell.capacity_mah * UC_PER_MAH;
            let before = (start - now).max(0) as f64;
            let days = |i: f64, r: f64, h: f64| {
                seconds_until_spent(capacity_uc, i * before, r, h, start, windows) / DAY_S
            };
            // The fewest days come from the largest currents.
            Spread {
                low: days(idle.high, run.high, hib.high),
                value: days(idle.value, run.value, hib.value),
                high: days(idle.low, run.low, hib.low),
            }
        });

        let mut storage_limit = None;
        let storage_days = (|| {
            if let Some(v) = inputs.tag_storage.map(|t| t.layout_version)
                && v != model.data_layout_version
            {
                return Err(withheld(format!(
                    "this tag's data layout is version {v}; the storage figures describe version {}",
                    model.data_layout_version
                )));
            }
            let storage = &model.storage;
            let per_s = match (&storage.interval_s, &storage.records_per_s) {
                (Some(q), _) => {
                    let t = quantity(&dynamic, q)?;
                    if t <= 0.0 {
                        return Err(withheld("the record interval is not set"));
                    }
                    1.0 / t
                }
                (None, Some(q)) => quantity(&dynamic, q)?,
                (None, None) => unreachable!("checked at load"),
            };
            if per_s <= 0.0 {
                return Err(withheld("the record rate is not set"));
            }
            // The tag's own page count, where both it and the limit say.
            let tag_pages = inputs.tag_storage.and_then(|t| t.pages);
            let records = |l: &Limit| match (tag_pages, l.records_per_page) {
                (Some(p), Some(per)) => p * per,
                _ => l.records,
            };
            let limit = storage
                .limit
                .iter()
                .filter(|l| l.when.as_deref().is_none_or(|w| flag(&dynamic, w)))
                .filter(|l| l.unless.as_deref().is_none_or(|u| !flag(&dynamic, u)))
                .min_by_key(|l| records(l))
                .ok_or_else(|| withheld("no storage limit applies"))?;
            storage_limit = Some(limit.name.clone());
            let held = records(limit);
            if held != limit.records {
                notes.push(format!(
                    "This tag's {} holds {held} records, against the {} the figures assume; \
                     the tag's are used.",
                    limit.name, limit.records
                ));
            }
            let days = seconds_until_spent(held as f64, 0.0, per_s, 0.0, start, windows) / DAY_S;
            Ok(Spread::exact(days))
        })();

        let mut known: Vec<(Budget, f64)> = Vec::new();
        if let Ok(s) = &energy_days {
            known.push((Budget::Energy, s.low));
        }
        if let Ok(s) = &storage_days {
            known.push((Budget::Storage, s.low));
        }
        let first = known.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1));
        let binding = first.map(|(b, _)| b);
        let all_known = known.len() == 2;
        let verdict = match (schedule.span_days(), first) {
            (Some(span), _) if span <= 0.0 => Verdict::EmptySchedule,
            (None, _) => Verdict::OpenEnded,
            (Some(span), Some((budget, days))) if days < span => Verdict::EndsEarly {
                budget,
                days_before: span - days,
            },
            (Some(_), Some(_)) if all_known => Verdict::Outlasts,
            (Some(_), _) => Verdict::Unknown,
        };

        Ok(Estimate {
            target: self.name.clone(),
            cell,
            activity: model.has_activity().then_some(inputs.activity),
            running_ua,
            schedule,
            energy_days,
            storage_days,
            storage_limit,
            binding,
            verdict,
            notes,
        })
    }
}

// ---------------------------------------------------------------------------
// The user manual's tables
// ---------------------------------------------------------------------------

impl Target {
    /// The user manual's run-time table for this target, as Markdown: one row
    /// per `[[manual]]` entry, with the current while logging, the battery
    /// on each cell the board takes, and the storage, then a line naming the
    /// firmware and supply measured. `None` when the target has no model or
    /// no rows.
    ///
    /// Every duration is in days, or in hours when any is under
    /// [`HOURS_BELOW_DAYS`], so the table reads in one unit. The schedule is
    /// open-ended and starts at once, so days count from the start of
    /// logging. `host/docs/src/apps/tagmonitor.md` carries these tables
    /// between `endurance-table` markers; a test keeps it current.
    pub fn manual_table(&self) -> Option<String> {
        let Data::Model(model) = &self.data else {
            return None;
        };
        if model.manual.is_empty() {
            return None;
        }
        let activity = model.has_activity();
        // Every row on every cell: the current and storage do not depend
        // on the cell, the battery does.
        let rows: Vec<(&ManualRow, Vec<Estimate>)> = model
            .manual
            .iter()
            .map(|row| {
                let per_cell = model
                    .cells
                    .iter()
                    .map(|c| {
                        let inputs = Inputs {
                            cell: Some(c),
                            activity: row.activity,
                            now_epoch_s: 0,
                            tag_storage: None,
                        };
                        self.estimate(&row.config, &inputs)
                            .expect("a model estimates for its own cells")
                    })
                    .collect();
                (row, per_cell)
            })
            .collect();
        let shortest = rows
            .iter()
            .flat_map(|(_, es)| es)
            .flat_map(|e| [&e.energy_days, &e.storage_days])
            .filter_map(|r| r.as_ref().ok().map(|d| d.low))
            .fold(f64::INFINITY, f64::min);
        let hours = shortest < HOURS_BELOW_DAYS;
        let figure = |r: &Result<Spread, Withheld>| match r {
            Ok(d) => duration_in(*d, hours),
            Err(_) => "not estimated".to_owned(),
        };

        let mut head = vec!["Setting".to_owned()];
        if activity {
            head.push("Active".into());
        }
        head.push("Current while logging".into());
        for c in &model.cells {
            let name = cell(c).map_or(c.as_str(), |c| c.name.as_str());
            head.push(format!("Battery, {name}"));
        }
        head.push("Storage".into());
        let mut out = format!("| {} |\n", head.join(" | "));
        out += &format!("|{}\n", " --- |".repeat(head.len()));
        for (row, es) in &rows {
            let first = &es[0];
            let mut cells = vec![row.label.clone()];
            if activity {
                cells.push(format!("{}%", row.activity.percent()));
            }
            cells.push(match &first.running_ua {
                Ok(i) => range_text(i.low, i.high, "\u{b5}A"),
                Err(_) => "not estimated".into(),
            });
            for e in es {
                cells.push(figure(&e.energy_days));
            }
            let mut storage = figure(&first.storage_days);
            if let Some(limit) = &first.storage_limit {
                storage += &format!(", {limit}");
            }
            cells.push(storage);
            out += &format!("| {} |\n", cells.join(" | "));
        }
        out += &format!(
            "\nMeasured on {} at {} V. Battery figures use the cell's nominal capacity, so \
             they are an upper bound. Figures count from the start of logging, with no \
             hibernation.\n",
            model.measured_firmware, model.supply_v
        );
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Text, shared by Tag Monitor and tag-start
// ---------------------------------------------------------------------------

/// Below this many days a duration is shown in hours.
pub const HOURS_BELOW_DAYS: f64 = 2.0;

/// `x` to two significant figures: `"430"`, `"9.8"`, `"0.54"`.
pub fn two_figures(x: f64) -> String {
    if !x.is_finite() {
        return "unlimited".into();
    }
    if x <= 0.0 {
        return "0".into();
    }
    let magnitude = x.log10().floor() as i32;
    let step = 10f64.powi(magnitude - 1);
    let rounded = (x / step).round() * step;
    let decimals = (1 - magnitude).max(0) as usize;
    format!("{rounded:.decimals$}")
}

/// A range as `"430–850"`, or one figure when both ends round alike.
pub fn range_text(low: f64, high: f64, unit: &str) -> String {
    let (a, b) = (two_figures(low), two_figures(high));
    if a == b {
        format!("{a} {unit}")
    } else {
        format!("{a}\u{2013}{b} {unit}")
    }
}

/// A span of days as days, or as hours below two days: `"430–850 days"`,
/// `"14 h"`.
pub fn duration_text(days: Spread) -> String {
    duration_in(days, days.low < HOURS_BELOW_DAYS)
}

/// A span of days in hours (`hours`) or days.
pub fn duration_in(days: Spread, hours: bool) -> String {
    if hours {
        range_text(days.low * 24.0, days.high * 24.0, "h")
    } else {
        range_text(days.low, days.high, "days")
    }
}

/// One duration, as [`duration_text`] shows it.
fn one_duration(days: f64) -> String {
    duration_text(Spread {
        low: days,
        value: days,
        high: days,
    })
}

/// What runs out, as the start of a sentence.
fn runs_out(budget: Budget) -> &'static str {
    match budget {
        Budget::Energy => "The battery may be empty",
        Budget::Storage => "Storage fills",
    }
}

impl Estimate {
    /// The verdict as a sentence, and whether it warns: `"No end is
    /// scheduled: the run ends when the battery is empty, after 420-630
    /// days."`, `"Storage fills about 40 days before the scheduled end (400
    /// days after the start)."`.
    pub fn verdict_text(&self) -> (String, bool) {
        let e = self;
        let span = e.schedule.span_days().map(one_duration);
        let binding = |b: Budget| match b {
            Budget::Energy => e.energy_days.as_ref().ok(),
            Budget::Storage => e.storage_days.as_ref().ok(),
        };
        match e.verdict {
            Verdict::Outlasts => (
                format!("Lasts the scheduled {}.", span.unwrap_or_default()),
                false,
            ),
            Verdict::EndsEarly {
                budget,
                days_before,
            } => (
                format!(
                    "{} about {} before the scheduled end ({} after the start).",
                    runs_out(budget),
                    one_duration(days_before),
                    span.unwrap_or_default()
                ),
                true,
            ),
            Verdict::OpenEnded => match e.binding.and_then(|b| binding(b).map(|d| (b, d))) {
                Some((b, days)) => (
                    format!(
                        "No end is scheduled: the run ends when {}, after {}.",
                        if b == Budget::Energy {
                            "the battery is empty"
                        } else {
                            "storage is full"
                        },
                        duration_text(*days)
                    ),
                    false,
                ),
                None => (
                    "No end is scheduled, and neither budget could be estimated.".into(),
                    false,
                ),
            },
            Verdict::EmptySchedule => (
                "The schedule ends before it starts, so the tag will record nothing.".into(),
                true,
            ),
            Verdict::Unknown => (
                format!(
                    "Whether the run lasts the scheduled {} is not known.",
                    span.unwrap_or_default()
                ),
                false,
            ),
        }
    }
}

impl Estimate {
    /// The start warning's sentence, when the run ends before the schedule
    /// does on the worst figures: `"Storage fills after about 360 days; the
    /// schedule runs 400 days."`. `None` when it lasts, when the schedule
    /// has no end, or when a figure is unknown.
    pub fn start_warning(&self) -> Option<String> {
        match self.verdict {
            Verdict::EndsEarly { budget, .. } => {
                let days = match budget {
                    Budget::Energy => self.energy_days.as_ref().ok()?.low,
                    Budget::Storage => self.storage_days.as_ref().ok()?.low,
                };
                Some(format!(
                    "{} after about {}; the schedule runs {}.",
                    runs_out(budget),
                    one_duration(days),
                    one_duration(self.schedule.span_days()?)
                ))
            }
            Verdict::EmptySchedule => {
                Some("The schedule ends before it starts: the tag will record nothing.".into())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{BitTagLogFmt, config, lsm6dsv};

    /// 2026-12-06 00:00:00 UTC, the time every test estimates at.
    const NOW: i64 = 1_796_515_200;

    /// Inputs at [`NOW`] with the default cell and activity.
    fn inputs() -> Inputs<'static> {
        Inputs {
            now_epoch_s: NOW,
            ..Inputs::default()
        }
    }

    /// The default configuration of `t`.
    fn defaults(t: TagType) -> Config {
        ConfigShape::default_config(t).expect("a default configuration")
    }

    /// The estimate for `config` on target `name`.
    fn estimate(name: &str, config: &Config, inputs: &Inputs<'_>) -> Estimate {
        target(name).unwrap().estimate(config, inputs).unwrap()
    }

    /// Whether `a` is within `tol` of `b`.
    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Every embedded file loads: cells, models and no-data files.
    #[test]
    fn every_file_loads() {
        assert_eq!(load_errors(), &[] as &[String]);
        assert_eq!(cells().len(), 4);
        assert!(matches!(target("PresTag").unwrap().data, Data::Model(_)));
        assert!(matches!(target("BitTagNG").unwrap().data, Data::NoData(_)));
    }

    /// Every target the firmware build adds has an endurance file, and every
    /// tag type with a default configuration has a default target, so adding
    /// either forces a decision about run time.
    #[test]
    fn every_target_and_tag_type_has_a_file() {
        let cmake = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../embedded/tags/CMakeLists.txt"
        ))
        .unwrap();
        let built: Vec<&str> = cmake
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("add_subdirectory(")?.strip_suffix(')'))
            .collect();
        assert!(built.contains(&"PresTag"));
        let missing: Vec<&&str> = built.iter().filter(|t| target(t).is_none()).collect();
        assert!(
            missing.is_empty(),
            "targets with no endurance.toml: {missing:?}"
        );
        for t in ConfigShape::tag_types() {
            assert!(
                default_for_type(t).is_some(),
                "{} has no default_for_type target",
                t.as_str_name()
            );
        }
    }

    /// The four qualified targets have models; the source path selects them.
    #[test]
    fn qualified_targets_have_models_and_are_found_by_source_path() {
        for name in ["PresTag", "UIUCTag", "BitTag", "IMUTagNandBmp581"] {
            let t = for_source_path(&format!("embedded/tags/{name}")).unwrap();
            assert_eq!(t.name, name);
            assert!(matches!(t.data, Data::Model(_)), "{name}");
        }
        assert_eq!(default_for_type(TagType::BittagLe).unwrap().name, "BitTag");
        assert_eq!(
            default_for_type(TagType::Imutag).unwrap().name,
            "IMUTagNandBmp581"
        );
        assert!(for_source_path("embedded/tags/NoSuchTag").is_none());
    }

    /// The manual's generated tables: `host/docs/src/apps/tagmonitor.md`
    /// with each `endurance-table` region replaced by its target's
    /// [`Target::manual_table`], or the reason it cannot be.
    fn spliced_manual(doc: &str) -> Result<String, String> {
        const OPEN: &str = "<!-- endurance-table ";
        const CLOSE: &str = "<!-- /endurance-table -->";
        let mut out = String::new();
        let mut rest = doc;
        let mut seen = Vec::new();
        while let Some(at) = rest.find(OPEN) {
            let line_end = at
                + rest[at..]
                    .find('\n')
                    .ok_or("an open marker ends the file")?
                + 1;
            let name = rest[at + OPEN.len()..line_end]
                .split([':', ' '])
                .next()
                .unwrap_or_default()
                .to_owned();
            let close = line_end
                + rest[line_end..]
                    .find(CLOSE)
                    .ok_or_else(|| format!("the {name} table is not closed"))?;
            let table = target(&name)
                .and_then(Target::manual_table)
                .ok_or_else(|| format!("{name} has no manual table"))?;
            out += &rest[..line_end];
            out += &format!("\n{table}\n");
            out += CLOSE;
            rest = &rest[close + CLOSE.len()..];
            seen.push(name);
        }
        out += rest;
        for t in targets().filter(|t| t.manual_table().is_some()) {
            if !seen.contains(&t.name) {
                return Err(format!("the manual has no table for {}", t.name));
            }
        }
        Ok(out)
    }

    /// The user manual's run-time tables match the endurance files. After
    /// changing a file, regenerate them with
    /// `ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables`.
    #[test]
    fn manual_tables_are_current() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/src/apps/tagmonitor.md"
        );
        let doc = std::fs::read_to_string(path).unwrap();
        let fresh = spliced_manual(&doc).unwrap();
        if std::env::var_os("ENDURANCE_MANUAL_BLESS").is_some() {
            std::fs::write(path, &fresh).unwrap();
        } else {
            assert!(
                fresh == doc,
                "{path} is out of step with the endurance files; regenerate with \
                 ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables"
            );
        }
    }

    /// The same tables as data, for the project site
    /// (tag-designs.github.io), whose tag-family pages render them: the
    /// user guide publishes `data/endurance-tables.json`, mapping each
    /// target with a manual table to its Markdown. Regenerated, like the
    /// manual, with
    /// `ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables`.
    #[test]
    fn manual_tables_are_current_as_data() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/src/data/endurance-tables.json"
        );
        let tables: std::collections::BTreeMap<String, String> = targets()
            .filter_map(|t| t.manual_table().map(|table| (t.name.clone(), table)))
            .collect();
        let fresh = serde_json::to_string_pretty(&serde_json::json!({
            "schema": 1,
            "generated_from": "embedded/tags/*/endurance.toml by tagcore's manual_tables_are_current_as_data test",
            "tables": tables,
        }))
        .unwrap()
            + "\n";
        if std::env::var_os("ENDURANCE_MANUAL_BLESS").is_some() {
            std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
            std::fs::write(path, &fresh).unwrap();
        } else {
            let doc = std::fs::read_to_string(path).unwrap_or_default();
            assert!(
                fresh == doc,
                "{path} is out of step with the endurance files; regenerate with \
                 ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables"
            );
        }
    }

    /// A `[[manual]]` row is refused when it sets a path [effects] does not
    /// list, a value of the wrong type, or activity on a model without it.
    #[test]
    fn the_loader_refuses_a_bad_manual_row() {
        let base = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../embedded/tags/PresTag/endurance.toml"
        ));
        let load = |extra: &str| load_target("PresTag", &format!("{base}{extra}"), cells());
        assert!(load("[[manual]]\nlabel = \"x\"\nset = { period = 45 }\n").is_ok());
        let e = load("[[manual]]\nlabel = \"x\"\nset = { \"lsm6.odr\" = \"S100\" }\n").unwrap_err();
        assert!(e.contains("does not list"), "{e}");
        let e = load("[[manual]]\nlabel = \"x\"\nset = { period = \"fast\" }\n").unwrap_err();
        assert!(e.contains("does not fit"), "{e}");
        let e = load("[[manual]]\nlabel = \"x\"\nactivity = 10\n").unwrap_err();
        assert!(e.contains("does not use"), "{e}");
    }

    /// A no-data target says so, by name.
    #[test]
    fn a_target_without_data_says_so() {
        let t = default_for_type(TagType::Bittagng).unwrap();
        let e = t
            .estimate(&defaults(TagType::Bittagng), &inputs())
            .unwrap_err();
        assert!(
            e.reason.starts_with("No endurance data for BitTagNG"),
            "{e}"
        );
    }

    /// The loader refuses each way a file can drift from its tag: a Config
    /// path [`effects`] leaves out, an effect on a path the tag lacks, a law
    /// reading a path its effect does not tie to that budget, and a
    /// misspelt key.
    #[test]
    fn the_loader_refuses_a_file_out_of_step() {
        let base = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../embedded/tags/PresTag/endurance.toml"
        ));
        let load = |text: &str| load_target("PresTag", text, cells());
        assert!(load(base).is_ok());

        let gap = base.replace("\"lps27.low_noise\" = \"energy\"\n", "");
        assert_ne!(gap, base);
        let e = load(&gap).unwrap_err();
        assert!(e.contains("says nothing about lps27.low_noise"), "{e}");

        let foreign = base.replace(
            "hibernate = \"schedule\"\n",
            "hibernate = \"schedule\"\n\"lsm6.odr\" = \"energy\"\n",
        );
        assert_ne!(foreign, base);
        assert!(load(&foreign).unwrap_err().contains("lacks"));

        let untied = base.replace("period = \"energy, storage\"", "period = \"storage\"");
        assert_ne!(untied, base);
        let e = load(&untied).unwrap_err();
        assert!(e.contains("period is read by the energy model"), "{e}");

        let typo = base.replace("min_interval_s = 10 ", "min_interval = 10 ");
        assert_ne!(typo, base);
        assert!(load(&typo).is_err());

        let renamed = base.replace("target = \"PresTag\"", "target = \"PresTagX\"");
        assert!(load(&renamed).is_err());
    }

    /// Two significant figures, at every magnitude the summary shows.
    #[test]
    fn figures_round_to_two_significant_digits() {
        assert_eq!(two_figures(425.6), "430");
        assert_eq!(two_figures(9.84), "9.8");
        assert_eq!(two_figures(0.5385), "0.54");
        assert_eq!(two_figures(99.6), "100");
        assert_eq!(two_figures(13.65), "14");
        assert_eq!(
            duration_text(Spread {
                low: 0.5,
                value: 0.6,
                high: 0.6
            }),
            "12\u{2013}14 h"
        );
    }

    /// Effects parse, and refuse unknown words and unexplained "none".
    #[test]
    fn effects_parse() {
        let e = parse_effect("energy, storage").unwrap();
        assert_eq!(
            e.kinds,
            BTreeSet::from([EffectKind::Energy, EffectKind::Storage])
        );
        assert!(parse_effect("none: measured").is_ok());
        assert!(parse_effect("none").is_err());
        assert!(parse_effect("energy, none: x").is_err());
        assert!(parse_effect("power").is_err());
    }

    /// PresTag at 60 s matches the bench: 0.3665 uA on one board and
    /// 0.4087 uA on the other (power-results.md, 2026-10-05), and 728 days
    /// of flash.
    #[test]
    fn prestag_sixty_seconds() {
        let mut c = defaults(TagType::Prestag);
        c.period = 60;
        let e = estimate("PresTag", &c, &inputs());
        let run = e.running_ua.unwrap();
        assert!(near(run.low, 0.3665, 1e-3), "{run:?}");
        assert!(near(run.high, 0.4087, 3e-3), "{run:?}");
        assert!(near(run.low, 0.1122 + 15.23 / 60.0, 1e-6));
        let energy = e.energy_days.unwrap();
        assert!(near(energy.low, 556.8, 0.5), "{energy:?}");
        assert!(energy.low <= energy.value && energy.value <= energy.high);
        let storage = e.storage_days.unwrap();
        assert!(near(storage.value, 728.2, 0.1), "{storage:?}");
        assert_eq!(e.binding, Some(Budget::Energy));
        assert_eq!(e.verdict, Verdict::OpenEnded);
        assert_eq!(e.cell.id, "MS621FE");
        assert_eq!(e.activity, None);
    }

    /// Low noise adds 8.4 uC a sample; high resolution shrinks the flash.
    #[test]
    fn prestag_options() {
        let mut c = defaults(TagType::Prestag);
        c.period = 20;
        c.lps27 = Some(crate::proto::Lps27 {
            low_noise: true,
            high_resolution: true,
        });
        let e = estimate("PresTag", &c, &inputs());
        let run = e.running_ua.unwrap();
        assert!(
            near(run.value, 0.1122 + (15.23 + 8.4) / 20.0, 1e-9),
            "{run:?}"
        );
        assert!(near(
            e.storage_days.unwrap().value,
            838_848.0 * 20.0 / DAY_S,
            1e-6
        ));
        assert_eq!(
            e.storage_limit.as_deref(),
            Some("external flash, high resolution")
        );
    }

    /// Below 10 s the PresTag law does not hold: energy is withheld, storage
    /// still estimated.
    #[test]
    fn prestag_short_period_is_withheld() {
        let mut c = defaults(TagType::Prestag);
        c.period = 5;
        let e = estimate("PresTag", &c, &inputs());
        assert!(e.energy_days.is_err());
        assert!(e.storage_days.is_ok());
        assert_eq!(e.binding, Some(Budget::Storage));
    }

    /// A schedule shorter than the budgets outlasts; a longer one ends early,
    /// by how much; hibernation pauses storage.
    #[test]
    fn schedule_verdicts() {
        let mut c = defaults(TagType::Prestag);
        c.period = 60;
        let day = DAY_S as i32;
        let now = NOW as i32;
        c.active_interval = Some(config::Interval {
            start_epoch: now,
            end_epoch: now + 100 * day,
        });
        let e = estimate("PresTag", &c, &inputs());
        assert_eq!(e.verdict, Verdict::Outlasts);

        c.active_interval = Some(config::Interval {
            start_epoch: now,
            end_epoch: now + 600 * day,
        });
        let e = estimate("PresTag", &c, &inputs());
        let low = e.energy_days.unwrap().low;
        match e.verdict {
            Verdict::EndsEarly {
                budget: Budget::Energy,
                days_before,
            } => assert!(near(days_before, 600.0 - low, 1e-6)),
            v => panic!("{v:?}"),
        }

        c.active_interval = Some(config::Interval {
            start_epoch: now,
            end_epoch: now,
        });
        assert_eq!(
            estimate("PresTag", &c, &inputs()).verdict,
            Verdict::EmptySchedule
        );

        let mut c = defaults(TagType::Prestag);
        c.period = 60;
        c.hibernate[0] = config::Interval {
            start_epoch: now + 10 * day,
            end_epoch: now + 40 * day,
        };
        let e = estimate("PresTag", &c, &inputs());
        assert!(near(e.storage_days.unwrap().value, 728.2 + 30.0, 0.1));
        assert_eq!(e.schedule.hibernation.len(), 1);
    }

    /// BitTag at the default 8 samples matches the stand's 20% workload
    /// (0.616-0.628 uA), and the log format sets storage: about 10 days at
    /// one bit a second.
    #[test]
    fn bittag_activity_and_storage() {
        let c = defaults(TagType::BittagLe);
        let e = estimate("BitTag", &c, &inputs());
        let run = e.running_ua.unwrap();
        assert!(near(run.low, 0.507 + 1.17 * 0.09, 1e-9), "{run:?}");
        assert!(near(run.high, 0.5126 + 1.30 * 0.09, 1e-9));
        assert_eq!(e.activity, Some(ActivityLevel::Active20));
        // Five-minute format: one record every 2100 s.
        assert!(near(
            e.storage_days.unwrap().value,
            14_168.0 * 2100.0 / DAY_S,
            1e-6
        ));

        let mut c = defaults(TagType::BittagLe);
        c.bittag_log = BitTagLogFmt::BittagBitpersec as i32;
        let e = estimate("BitTag", &c, &inputs());
        assert!(near(e.storage_days.unwrap().value, 9.84, 0.01));
        assert_eq!(e.binding, Some(Budget::Storage));

        let still = Inputs {
            activity: ActivityLevel::Still,
            ..inputs()
        };
        let e = estimate("BitTag", &defaults(TagType::BittagLe), &still);
        assert!(near(e.running_ua.unwrap().high, 0.5126, 1e-9));

        let quiet = Inputs {
            activity: ActivityLevel::Active10,
            ..inputs()
        };
        let e = estimate("BitTag", &defaults(TagType::BittagLe), &quiet);
        let run = e.running_ua.unwrap();
        assert!(near(run.low, 0.507 + 1.17 * 0.045, 1e-9));
    }

    /// An inactivity count between measured ones is interpolated; one
    /// beyond them uses the nearest and says so.
    #[test]
    fn inactivity_counts() {
        let mut c = defaults(TagType::BittagLe);
        c.adxl362.as_mut().unwrap().inactive_sec = 4.5;
        let e = estimate("BitTag", &c, &inputs());
        let mid = (3.2 + 1.3) / 2.0;
        assert!(near(e.running_ua.unwrap().value, 0.511 + mid * 0.09, 1e-9));
        assert!(e.notes.is_empty());

        c.adxl362.as_mut().unwrap().inactive_sec = 12.0;
        let e = estimate("BitTag", &c, &inputs());
        assert!(near(e.running_ua.unwrap().value, 0.511 + 1.3 * 0.09, 1e-9));
        assert_eq!(e.notes.len(), 1, "{:?}", e.notes);
    }

    /// UIUCTag still draws about 0.81 uA; flash binds at 364 days on 11 mAh.
    #[test]
    fn uiuctag() {
        let e = estimate("UIUCTag", &defaults(TagType::Uiuctag), &inputs());
        assert_eq!(e.cell.id, "MS920SE");
        let storage = e.storage_days.unwrap();
        assert!(near(storage.value, 364.1, 0.05), "{storage:?}");
        assert_eq!(e.binding, Some(Budget::Storage));
        let still = 0.53 + 17.0 / 60.0;
        assert!(near(e.running_ua.unwrap().value, still + 1.3 * 0.09, 1e-9));
    }

    /// IMUTag interpolates nothing at a measured rate, refuses an unmeasured
    /// one, and counts the start delay as idle time.
    #[test]
    fn imutag_rates() {
        let mut c = defaults(TagType::Imutag);
        c.start_delay = 0;
        c.lsm6.as_mut().unwrap().odr = lsm6dsv::Odr::S400 as i32;
        let e = estimate("IMUTagNandBmp581", &c, &inputs());
        assert!(near(e.running_ua.unwrap().value, 578.5857, 1e-9));
        let hours = e.storage_days.unwrap().value * 24.0;
        assert!(near(hours, 13.65, 0.01), "{hours}");
        assert!(near(e.energy_days.unwrap().value * 24.0, 20.74, 0.01));
        assert_eq!(e.binding, Some(Budget::Storage));

        c.lsm6.as_mut().unwrap().odr = lsm6dsv::Odr::S50 as i32;
        let e = estimate("IMUTagNandBmp581", &c, &inputs());
        assert!(e.energy_days.unwrap_err().reason.contains("S50"));

        let mut c = defaults(TagType::Imutag);
        c.start_delay = 60;
        let e = estimate("IMUTagNandBmp581", &c, &inputs());
        assert_eq!(e.schedule.start_epoch_s, NOW + 3600);
    }

    /// A tag whose data layout differs gets energy but no storage.
    #[test]
    fn layout_mismatch_withholds_storage() {
        let i = Inputs {
            tag_storage: Some(TagStorage {
                layout_version: 1,
                pages: Some(16_384),
            }),
            ..inputs()
        };
        let e = estimate("UIUCTag", &defaults(TagType::Uiuctag), &i);
        assert!(e.storage_days.is_err());
        assert!(e.energy_days.is_ok());
    }

    /// The attached tag's own page count sets the storage limit, in every
    /// format: a BitTag whose image grew holds fewer records, and a PresTag
    /// with a smaller part holds fewer in both of its formats. A page count
    /// equal to the file's adds no note.
    #[test]
    fn the_tags_own_storage_is_used() {
        let with = |layout, pages| Inputs {
            tag_storage: Some(TagStorage {
                layout_version: layout,
                pages,
            }),
            ..inputs()
        };
        let c = defaults(TagType::BittagLe);
        let file = estimate("BitTag", &c, &inputs())
            .storage_days
            .unwrap()
            .value;
        let same = estimate("BitTag", &c, &with(1, Some(14_168)));
        assert!(near(same.storage_days.unwrap().value, file, 1e-9));
        assert!(same.notes.is_empty(), "{:?}", same.notes);
        let grown = estimate("BitTag", &c, &with(1, Some(14_000)));
        assert!(near(
            grown.storage_days.unwrap().value,
            file * 14_000.0 / 14_168.0,
            1e-9
        ));
        assert!(
            grown.notes[0].contains("holds 14000 records"),
            "{:?}",
            grown.notes
        );
        // No page count: the file's figure.
        let e = estimate("BitTag", &c, &with(1, None));
        assert!(near(e.storage_days.unwrap().value, file, 1e-9));

        let mut c = defaults(TagType::Prestag);
        c.lps27.get_or_insert_default().high_resolution = true;
        let half = estimate("PresTag", &c, &with(1, Some(17_476 / 2)));
        assert!(half.notes[0].contains(&format!("holds {} records", 17_476 / 2 * 48)));
    }

    /// Limits that disagree about the page count are refused.
    #[test]
    fn limits_must_count_the_same_pages() {
        let base = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../embedded/tags/PresTag/endurance.toml"
        ));
        let bad = base.replace("records = 838_848", "records = 838_800");
        assert_ne!(bad, base);
        let e = load_target("PresTag", &bad, cells()).unwrap_err();
        assert!(
            e.contains("whole number") || e.contains("different numbers"),
            "{e}"
        );
    }

    /// A cell the board does not take is refused.
    #[test]
    fn foreign_cell_is_refused() {
        let i = Inputs {
            cell: Some("LiPo12"),
            ..inputs()
        };
        let t = target("PresTag").unwrap();
        assert!(t.estimate(&defaults(TagType::Prestag), &i).is_err());
    }
}
