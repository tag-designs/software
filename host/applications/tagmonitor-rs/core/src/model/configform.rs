//! The Configuration tab's form: the panels that edit a [`Config`], with no
//! UI toolkit.
//!
//! Port of `host/applications/qtmon/tagconfiguration/` (the panels and
//! `ConfigTab`'s panel table). Each panel owns a fixed set of Config fields,
//! [`load`](ConfigForm::load)s them into its controls and
//! [`collect`](ConfigForm::collect)s them back; fields no panel owns pass
//! through. What a panel sends depends on how Qt's widgets behave, not only
//! on the panel's own code, so the widgets are modelled here too:
//!
//! - a [`DateEdit`] clamps to its range, and every change runs its owner's
//!   handler again (the schedule's whole-hour rounding, the hibernation
//!   rows' start-before-end rule), as `QDateTimeEdit::dateTimeChanged` does;
//! - a [`DoubleSpin`] rounds to its decimals (halves away from zero, as Qt's
//!   `QString::number(v, 'f', n)`), then clamps, and re-rounds its limits
//!   when its decimals change, as `QDoubleSpinBox` does;
//! - an [`IntSpin`] clamps; a [`RadioGroup`] keeps its choice when asked to
//!   check an id it has no button for.
//!
//! The probe goldens in `core/tests/data/golden/` check all of
//! it: `tests/config_probe.rs` replays every case and compares what Start
//! sends, byte for byte, and [`ConfigForm::fingerprint`] with the golden's
//! description of every control.
//!
//! # Files
//!
//! This file holds the form: the [`Panel`] table, which panels each tag type
//! shows, the panel-table check and [`ConfigForm`]. The pieces it is built
//! from are in child modules, and every public item is re-exported here:
//!
//! - `configform/widgets.rs`: the Qt widgets modelled, and [`Control`];
//! - `configform/schedule.rs`: the schedule panel and its hibernation rows;
//! - `configform/sensors.rs`: the BitTag log, accelerometer and IMU panels.

use serde_json::{Value, json};
use tagcore::proto::{BitTagLogFmt, Config, Lps27, Lsm6dsv, TagType};

mod schedule;
mod sensors;
mod widgets;

pub use schedule::{HibernateRow, Schedule, ScheduleVariant};
pub use sensors::{Adxl, AdxlVariant, MISSING_BITTAG_LOG};
pub use widgets::{
    Choice, Control, ControlKind, DATE_FORMAT, DATE_MAX, DATE_MIN, DateEdit, DoubleSpin, IntSpin,
    RadioGroup, qt_round,
};

use sensors::{BITTAG_LOG, LSM6_ACCEL, LSM6_GYRO, LSM6_ODR};
#[cfg(test)]
use widgets::{ceil_hour, floor_hour, round_epoch};

// ---- The form --------------------------------------------------------------------

/// One panel of the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Panel {
    /// The schedule.
    Schedule(Schedule),
    /// The BitTag log format.
    BitTagLog(RadioGroup),
    /// The accelerometer.
    Adxl(Adxl),
    /// The IMU: rate, accelerometer and gyro ranges.
    Lsm6([RadioGroup; 3]),
    /// The LPS27 pressure sensor: low-noise conversion and high-resolution
    /// logging, as (low_noise, high_resolution).
    ///
    /// PresTag firmware with these options always reports `lps27`; PresTag up
    /// to fw-v0.8 and PresTagRaw never send it. A proto3 message field has
    /// presence, so the panel is shown only for a configuration that carries
    /// `lps27`, and a tag that cannot honour the options is never offered them.
    Lps27(bool, bool),
}

/// The panels in page order, by the names the probe's layout uses.
pub const PANEL_NAMES: [&str; 10] = [
    "IntervalSchedule",
    "IntervalScheduleWithPeriod",
    "StartDelaySchedule",
    "BitTagLogFormat",
    "Adxl362Standard",
    "Adxl362Wake",
    "Adxl367Wake",
    "Adxl367WakeWithType",
    "Lsm6Imu",
    "Lps27Pressure",
];

/// Which panels each tag type shows, by index into [`PANEL_NAMES`]
/// (ConfigTab's `panelsForTag()`); none for a type not listed.
pub fn panels_for_tag(tag_type: TagType) -> &'static [usize] {
    match tag_type {
        TagType::Bittag => &[0, 3, 4],
        TagType::BittagLe => &[0, 3, 5],
        TagType::Bitprestag => &[0, 5],
        TagType::Bittagng => &[0, 7],
        TagType::Uiuctag => &[0, 6],
        TagType::Compasstag => &[0],
        TagType::Prestag => &[1, 9],
        TagType::Imutag => &[2, 8],
        _ => &[],
    }
}

impl Panel {
    /// Loads `config`; false when the panel does not apply and stays
    /// hidden (only the BitTag log panel, for a format it has no button
    /// for). A BitTag with no format adds a message to `dialogs`.
    fn load(&mut self, config: &Config, now: i64, dialogs: &mut Vec<String>) -> bool {
        match self {
            Panel::Schedule(s) => s.load(config, now),
            Panel::BitTagLog(g) => {
                if config.bittag_log != BitTagLogFmt::BittagUnspecified as i32 {
                    if g.choices.iter().any(|c| c.id == config.bittag_log) {
                        g.set_checked(config.bittag_log);
                        return true;
                    }
                } else if config.tag_type == TagType::Bittag as i32 {
                    dialogs.push(MISSING_BITTAG_LOG.to_string());
                }
                return false;
            }
            Panel::Adxl(a) => a.load(config),
            Panel::Lsm6([odr, accel, gyro]) => {
                let lsm = config.lsm6.unwrap_or_default();
                odr.set_checked(lsm.odr);
                accel.set_checked(lsm.accel_rng);
                gyro.set_checked(lsm.gyro_rng);
            }
            Panel::Lps27(low_noise, high_res) => match config.lps27 {
                Some(l) => {
                    *low_noise = l.low_noise;
                    *high_res = l.high_resolution;
                }
                None => return false,
            },
        }
        true
    }

    /// Writes the panel's fields into `config`.
    fn store(&self, config: &mut Config, now: i64) {
        match self {
            Panel::Schedule(s) => s.store(config, now),
            // Every button is a valid format, so the store cannot fail.
            Panel::BitTagLog(g) => config.bittag_log = g.checked,
            Panel::Adxl(a) => a.store(config),
            Panel::Lsm6([odr, accel, gyro]) => {
                let mut lsm: Lsm6dsv = config.lsm6.unwrap_or_default();
                lsm.odr = odr.checked;
                lsm.accel_rng = accel.checked;
                lsm.gyro_rng = gyro.checked;
                config.lsm6 = Some(lsm);
            }
            Panel::Lps27(low_noise, high_res) => {
                config.lps27 = Some(Lps27 {
                    low_noise: *low_noise,
                    high_resolution: *high_res,
                });
            }
        }
    }

    /// The panel's controls.
    fn controls(&self, enabled: bool) -> Vec<Control> {
        let c = |id: &str, path, tooltip, g: &RadioGroup| Control {
            id: id.into(),
            path,
            label: "",
            tooltip,
            enabled,
            kind: ControlKind::Radio {
                choices: g.choices,
                checked: g.checked,
            },
        };
        match self {
            Panel::Schedule(s) => s.controls(enabled),
            Panel::BitTagLog(g) => vec![c(
                "bittag_log",
                &["BitTag Internal Log"],
                "Set format for BitTag log",
                g,
            )],
            Panel::Adxl(a) => a.controls(enabled),
            Panel::Lsm6([odr, accel, gyro]) => vec![
                c("lsm6.odr", &["IMU", "Sample Rate"], "", odr),
                c("lsm6.accel", &["IMU", "Accelerometer Range"], "", accel),
                c("lsm6.gyro", &["IMU", "Gyro Range"], "", gyro),
            ],
            Panel::Lps27(low_noise, high_res) => vec![
                Control {
                    id: "lps27.high_resolution".into(),
                    path: &["Pressure Sensor"],
                    label: "",
                    tooltip: "Log the full 24-bit pressure (1/4096 hPa steps) \
                              instead of 1/16 hPa: 48 samples a page instead \
                              of 60, so the log fills a fifth sooner",
                    enabled,
                    kind: ControlKind::Check {
                        text: "High-resolution pressure",
                        checked: *high_res,
                    },
                },
                Control {
                    id: "lps27.low_noise".into(),
                    path: &["Pressure Sensor"],
                    label: "",
                    tooltip: "Convert in the LPS27's low-noise mode: less \
                              than half the noise per sample (about 1.9 Pa \
                              instead of 4.3 Pa), at about 50% more charge \
                              per sample",
                    enabled,
                    kind: ControlKind::Check {
                        text: "Low-noise conversion",
                        checked: *low_noise,
                    },
                },
            ],
        }
    }

    /// One user edit; false when `id` is not this panel's.
    fn edit(&mut self, id: &str, v: &Value) -> bool {
        let int = v.as_i64().unwrap_or(0) as i32;
        match self {
            Panel::Schedule(s) => s.edit(id, v),
            Panel::BitTagLog(g) if id == "bittag_log" => {
                g.set_checked(int);
                true
            }
            Panel::Adxl(a) => a.edit(id, v),
            Panel::Lsm6(groups) => {
                let i = match id {
                    "lsm6.odr" => 0,
                    "lsm6.accel" => 1,
                    "lsm6.gyro" => 2,
                    _ => return false,
                };
                groups[i].set_checked(int);
                true
            }
            Panel::Lps27(low_noise, _) if id == "lps27.low_noise" => {
                *low_noise = v.as_bool().unwrap_or(false);
                true
            }
            Panel::Lps27(_, high_res) if id == "lps27.high_resolution" => {
                *high_res = v.as_bool().unwrap_or(false);
                true
            }
            _ => false,
        }
    }

    /// The Config fields the panel reads and writes, as ConfigShape paths
    /// (ConfigPanel::paths); [`check_panels_against_shapes`] checks them
    /// against each tag type's default configuration.
    pub fn paths(&self) -> Vec<&'static str> {
        match self {
            Panel::Schedule(s) => match s.variant {
                ScheduleVariant::Interval => vec!["active_interval", "hibernate"],
                ScheduleVariant::IntervalWithPeriod => {
                    vec!["active_interval", "hibernate", "period"]
                }
                ScheduleVariant::StartDelay => vec!["start_delay"],
            },
            Panel::BitTagLog(_) => vec!["bittag_log"],
            Panel::Adxl(a) => {
                let mut p = vec!["adxl362.act_thresh_g", "adxl362.inactive_sec"];
                if a.has_inact() {
                    p.push("adxl362.inact_thresh_g");
                }
                if a.variant == AdxlVariant::Standard {
                    p.extend(["adxl362.range", "adxl362.freq", "adxl362.filter"]);
                }
                if a.owns_accel_type {
                    p.push("adxl362.accel_type");
                }
                p
            }
            Panel::Lsm6(_) => vec!["lsm6.odr", "lsm6.accel_rng", "lsm6.gyro_rng"],
            Panel::Lps27(..) => vec!["lps27.low_noise", "lps27.high_resolution"],
        }
    }

    /// The panel's title, for the page.
    fn title(&self) -> &'static str {
        match self {
            Panel::Schedule(_) => "Logging Schedule",
            Panel::BitTagLog(_) => "BitTag Internal Log",
            Panel::Adxl(a) if a.variant == AdxlVariant::Standard => "Accelerometer",
            Panel::Adxl(_) => "Activity Wakeup",
            Panel::Lsm6(_) => "IMU",
            Panel::Lps27(..) => "Pressure Sensor",
        }
    }

    /// Text the page shows in the panel under its controls, or empty: an
    /// explanation for options a user has not met before and should not
    /// have to hover to discover.
    fn note(&self) -> &'static str {
        match self {
            Panel::Lps27(..) => {
                "New in PresTag firmware after fw-v0.8. With both boxes clear the \
                 tag logs exactly as earlier PresTags did.\n\n\
                 High-resolution pressure records pressure in steps of 1/4096 hPa \
                 instead of 1/16 hPa (about 0.5 m of altitude). It costs no battery, \
                 but the memory holds a fifth fewer samples: 194 days at a 20 s \
                 period.\n\n\
                 Low-noise conversion cuts the sensor's noise from about 4.3 Pa to \
                 about 1.9 Pa per sample, but uses about 50% more battery per \
                 sample; see the manual's battery-life table before a long \
                 deployment. It is most useful together with high resolution."
            }
            _ => "",
        }
    }
}

/// True when `a` is `b`, or one is a field inside the other.
fn overlaps(a: &str, b: &str) -> bool {
    let under = |child: &str, parent: &str| {
        child.len() > parent.len()
            && child.starts_with(parent)
            && child.as_bytes()[parent.len()] == b'.'
    };
    a == b || under(a, b) || under(b, a)
}

/// Checks the panel table ([`panels_for_tag`]) against every tag type's
/// ConfigShape (its `default-config.json`), as `qtmonitor
/// --check-config-panels` does, with the same messages; empty when they
/// agree.
///
/// For each tag type with panels: every field a panel owns must be a Config
/// field the tag's default configuration lists, and every field it lists
/// must be owned by a panel, or lie inside or around one a panel owns. A tag
/// type with a default configuration must have panels, and one with panels
/// a default configuration. A default configuration that failed to load is
/// reported too.
///
/// Run it when a tag type, a panel or a `default-config.json` changes
/// (`design/adding-a-tag-type.md`); `tests/panels.rs` runs it.
pub fn check_panels_against_shapes() -> Vec<String> {
    use tagcore::configshape::ConfigShape;
    use tagcore::proto::DESCRIPTOR_POOL;
    let form = ConfigForm::new();
    let mut problems = Vec::new();
    let tag_types: Vec<TagType> = DESCRIPTOR_POOL
        .get_enum_by_name("TagType")
        .expect("TagType is in the descriptor pool")
        .values()
        .filter_map(|v| TagType::try_from(v.number()).ok())
        .collect();
    for &tag_type in &tag_types {
        let tag = tag_type.as_str_name();
        let ids = panels_for_tag(tag_type);
        let shape = ConfigShape::for_tag(tag_type);
        if ids.is_empty() {
            if !shape.paths().is_empty() {
                problems.push(format!("{tag}: has a default configuration but no panels"));
            }
            continue;
        }
        if shape.paths().is_empty() {
            problems.push(format!("{tag}: has panels but no default configuration"));
            continue;
        }
        let mut owned = Vec::new();
        for &id in ids {
            for path in form.panels[id].paths() {
                owned.push(path);
                if !ConfigShape::is_config_path(path) {
                    problems.push(format!(
                        "{tag}: panel {} owns \"{path}\", which is not a Config field",
                        PANEL_NAMES[id]
                    ));
                } else if !shape.paths().contains(path) {
                    problems.push(format!(
                        "{tag}: panel {} edits {path}, which the tag's default configuration does not list",
                        PANEL_NAMES[id]
                    ));
                }
            }
        }
        for path in shape.paths() {
            if !owned.iter().any(|o| overlaps(path, o)) {
                problems.push(format!(
                    "{tag}: no panel edits {path}, which the tag's default configuration lists"
                ));
            }
        }
    }
    problems.extend(ConfigShape::load_errors().iter().cloned());
    problems
}

/// The page of panels: every panel built once, the tag type choosing which
/// are shown, and whether they can be edited.
///
/// The panels keep their controls' values between loads, as qtmonitor's
/// widgets do, so a field a load leaves alone (a zero PresTag period) keeps
/// what the previous document showed.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigForm {
    /// All panels, in [`PANEL_NAMES`] order.
    panels: Vec<Panel>,
    /// The shown panels' indices, in page order.
    shown: Vec<usize>,
    /// The shown panels can be edited.
    enabled: bool,
}

impl Default for ConfigForm {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigForm {
    /// Every panel, built once, none shown.
    pub fn new() -> Self {
        ConfigForm {
            panels: vec![
                Panel::Schedule(Schedule::new(ScheduleVariant::Interval)),
                Panel::Schedule(Schedule::new(ScheduleVariant::IntervalWithPeriod)),
                Panel::Schedule(Schedule::new(ScheduleVariant::StartDelay)),
                Panel::BitTagLog(RadioGroup::new(&BITTAG_LOG)),
                Panel::Adxl(Adxl::new(AdxlVariant::Standard, false)),
                Panel::Adxl(Adxl::new(AdxlVariant::Wake362, false)),
                Panel::Adxl(Adxl::new(AdxlVariant::Wake367, false)),
                Panel::Adxl(Adxl::new(AdxlVariant::Wake367, true)),
                Panel::Lsm6([
                    RadioGroup::new(&LSM6_ODR),
                    RadioGroup::new(&LSM6_ACCEL),
                    RadioGroup::new(&LSM6_GYRO),
                ]),
                Panel::Lps27(false, false),
            ],
            shown: Vec::new(),
            enabled: false,
        }
    }

    /// Shows the panels `tag_type` selects and loads `config` into them;
    /// returns any message a panel raised. `now` is the clock, seconds.
    pub fn load(&mut self, config: &Config, tag_type: TagType, now: i64) -> Vec<String> {
        let mut dialogs = Vec::new();
        let selected = panels_for_tag(tag_type);
        self.shown.clear();
        for (i, panel) in self.panels.iter_mut().enumerate() {
            if selected.contains(&i) && panel.load(config, now, &mut dialogs) {
                self.shown.push(i);
            }
        }
        dialogs
    }

    /// Hides every panel (no document).
    pub fn clear(&mut self) {
        self.shown.clear();
    }

    /// What Start would send: `base` with `tag_type`, each shown panel's
    /// fields written over it. `now` is the clock, seconds.
    pub fn collect(&self, base: &Config, tag_type: TagType, now: i64) -> Config {
        let mut config = base.clone();
        config.tag_type = tag_type as i32;
        for &i in &self.shown {
            self.panels[i].store(&mut config, now);
        }
        config
    }

    /// Whether the shown panels can be edited.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// The shown panels' names, in page order (the probe's `layout`).
    pub fn shown_names(&self) -> Vec<&'static str> {
        self.shown.iter().map(|&i| PANEL_NAMES[i]).collect()
    }

    /// Every shown control.
    pub fn controls(&self) -> Vec<Control> {
        self.shown
            .iter()
            .flat_map(|&i| self.panels[i].controls(self.enabled))
            .collect()
    }

    /// The probe's fingerprint of every shown control, sorted. Group boxes
    /// and labels, which a load never changes, are left out.
    pub fn fingerprint(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .controls()
            .iter()
            .flat_map(Control::fingerprint)
            .collect();
        lines.sort();
        lines
    }

    /// The form for the page: each shown panel with its controls and note.
    pub fn view(&self) -> Value {
        json!(self.shown.iter().map(|&i| {
            let p = &self.panels[i];
            json!({ "name": PANEL_NAMES[i], "title": p.title(), "note": p.note(),
                "controls": p.controls(self.enabled).iter().map(Control::view).collect::<Vec<_>>() })
        }).collect::<Vec<_>>())
    }

    /// One user edit of control `id` (see [`Control::id`]) to `value`: a
    /// number, a bool for a check box, a choice id for radio buttons, or
    /// seconds since the epoch for a date and time. Returns false when no
    /// shown, enabled control has that id.
    pub fn edit(&mut self, id: &str, value: &Value) -> bool {
        if !self.enabled {
            return false;
        }
        let shown = self.shown.clone();
        shown.into_iter().any(|i| self.panels[i].edit(id, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QString::number(v, 'f', n): halves away from zero, exact binary value.
    #[test]
    fn qt_round_matches_qt() {
        assert_eq!(qt_round(0.125, 2), 0.13);
        assert_eq!(qt_round(2.5, 0), 3.0);
        assert_eq!(qt_round(-2.5, 0), -3.0);
        assert_eq!(qt_round(0.015625, 2), 0.02);
        assert_eq!(qt_round(1.005, 2), 1.0); // 1.005 is just below in binary
        assert_eq!(qt_round(9.999, 2), 10.0);
        assert_eq!(qt_round(5.1, 2), 5.1);
    }

    /// The pressure-sensor panel shows only for a PresTag configuration that
    /// carries lps27 (firmware with the options), and Start sends what the
    /// boxes say.
    #[test]
    fn lps27_panel_follows_presence() {
        let mut form = ConfigForm::new();
        form.set_enabled(true);
        let plain = Config {
            period: 60,
            ..Config::default()
        };
        form.load(&plain, TagType::Prestag, 0);
        assert_eq!(form.shown_names(), ["IntervalScheduleWithPeriod"]);
        assert!(form.collect(&plain, TagType::Prestag, 0).lps27.is_none());

        let hr = Config {
            period: 20,
            lps27: Some(Lps27::default()),
            ..Config::default()
        };
        form.load(&hr, TagType::Prestag, 0);
        assert_eq!(
            form.shown_names(),
            ["IntervalScheduleWithPeriod", "Lps27Pressure"]
        );
        assert!(form.edit("lps27.low_noise", &json!(true)));
        assert!(form.edit("lps27.high_resolution", &json!(true)));
        let sent = form.collect(&hr, TagType::Prestag, 0);
        assert_eq!(
            sent.lps27,
            Some(Lps27 {
                low_noise: true,
                high_resolution: true
            })
        );
    }

    /// The hour rounding of the schedule's boxes.
    #[test]
    fn hours_round_like_hourtime() {
        assert_eq!(ceil_hour(3601), 7200);
        assert_eq!(ceil_hour(-1), 0);
        assert_eq!(floor_hour(-1), -3600);
        assert_eq!(round_epoch(-100, 60), 0);
        assert_eq!(round_epoch(61, 60), 120);
    }
}
