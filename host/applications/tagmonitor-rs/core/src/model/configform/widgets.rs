//! The Qt widgets the panels rely on, modelled: a date edit that clamps and
//! re-runs its owner's handler, spin boxes that round and clamp as
//! `QDoubleSpinBox` and `QSpinBox` do, radio groups, and the [`Control`]
//! description the page and the probe goldens see. Re-exported by
//! `configform`.

use serde_json::{Value, json};
use tagcore::textformat::format_g;

/// QDateTimeEdit's default earliest value: 14 September 1752, UTC.
pub const DATE_MIN: i64 = -6_857_222_400;
/// QDateTimeEdit's default latest value: 31 December 9999 23:59:59, UTC.
pub const DATE_MAX: i64 = 253_402_300_799;
/// The value a QDateTimeEdit starts with: 1 January 2000. Only whether a
/// later value differs from it matters (a change runs the handlers).
const DATE_INITIAL: i64 = 946_684_800;
/// The display format of every schedule time; minutes are always ":00".
pub const DATE_FORMAT: &str = "M/d/yy h:00 AP";
/// An interval end that means "no end".
pub(super) const FOREVER: i32 = i32::MAX;

// ---- Widgets ---------------------------------------------------------------

/// `epoch` rounded up to a multiple of `seconds`, with C's truncating `%`, as
/// `roundEpoch()` in `schedulepanel.cpp`.
pub(super) fn round_epoch(epoch: i64, seconds: i64) -> i64 {
    let e = epoch + seconds - 1;
    e - e % seconds
}

/// Rounds up to the next whole hour (HourTime::ceilToHour).
pub(super) fn ceil_hour(epoch: i64) -> i64 {
    let over = epoch.rem_euclid(3600);
    if over == 0 {
        epoch
    } else {
        epoch + 3600 - over
    }
}

/// Rounds down to a whole hour (HourTime::floorToHour).
pub(super) fn floor_hour(epoch: i64) -> i64 {
    epoch - epoch.rem_euclid(3600)
}

/// A date and time box (QDateTimeEdit), in seconds since the epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateEdit {
    /// The value.
    pub value: i64,
    /// The earliest value.
    pub min: i64,
    /// The latest value.
    pub max: i64,
}

impl DateEdit {
    /// A box with Qt's default range and starting value.
    pub(super) fn new() -> Self {
        DateEdit {
            value: DATE_INITIAL,
            min: DATE_MIN,
            max: DATE_MAX,
        }
    }
    /// Sets the value, clamped; true when it changed (Qt then emits).
    pub(super) fn assign(&mut self, v: i64) -> bool {
        let v = v.clamp(self.min, self.max);
        let changed = v != self.value;
        self.value = v;
        changed
    }
    /// Sets the earliest value, raising the latest and the value to it if
    /// they are below; true when the value changed.
    pub(super) fn assign_min(&mut self, min: i64) -> bool {
        self.min = min;
        self.max = self.max.max(min);
        let v = self.value;
        self.assign(v)
    }
}

/// C's rounding to `decimals` places, as Qt's `QString::number(v, 'f', n)`
/// does it: on the exact binary value, halves away from zero.
pub fn qt_round(v: f64, decimals: u32) -> f64 {
    if !v.is_finite() {
        return v;
    }
    // Every double's decimal expansion ends within 1074 places.
    let exact = format!("{:.1100}", v.abs());
    let (int, frac) = exact.split_once('.').expect("fixed notation");
    let d = decimals as usize;
    let mut digits: Vec<u8> = format!("{int}{}", &frac[..d]).into_bytes();
    if frac.as_bytes()[d] >= b'5' {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] == b'9' {
                digits[i] = b'0';
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let text = String::from_utf8(digits).expect("digits");
    let split = text.len() - d;
    let rounded: f64 = format!("{}.{}0", &text[..split], &text[split..])
        .parse()
        .expect("number");
    if v.is_sign_negative() {
        -rounded
    } else {
        rounded
    }
}

/// A decimal spin box (QDoubleSpinBox).
#[derive(Debug, Clone, PartialEq)]
pub struct DoubleSpin {
    /// The value, rounded to `decimals`.
    pub value: f64,
    /// The lowest value, rounded.
    pub min: f64,
    /// The highest value, rounded; never below `min`.
    pub max: f64,
    /// The range as last asked for, unrounded, for re-rounding.
    actual: (f64, f64),
    /// The step of the arrows.
    pub step: f64,
    /// Decimal places shown and kept.
    pub decimals: u32,
}

impl DoubleSpin {
    /// Qt's defaults: 0 to 99.99, step 1, two decimals, value 0.
    pub(super) fn new() -> Self {
        DoubleSpin {
            value: 0.0,
            min: 0.0,
            max: 99.99,
            actual: (0.0, 99.99),
            step: 1.0,
            decimals: 2,
        }
    }
    /// The value clamped to the range.
    fn bound(&self, v: f64) -> f64 {
        if v < self.min {
            self.min
        } else if v > self.max {
            self.max
        } else {
            v
        }
    }
    /// setRange: the limits rounded; the value clamped into them.
    pub(super) fn set_range(&mut self, min: f64, max: f64) {
        self.actual = (min, max);
        self.min = qt_round(min, self.decimals);
        let max = qt_round(max, self.decimals);
        self.max = if self.min < max { max } else { self.min };
        self.value = self.bound(self.value);
    }
    /// setDecimals: re-rounds the range and the value.
    pub(super) fn set_decimals(&mut self, decimals: u32) {
        self.decimals = decimals;
        let (min, max) = self.actual;
        self.set_range(min, max);
        self.set_value(self.value);
    }
    /// setValue: rounded, then clamped.
    pub fn set_value(&mut self, v: f64) {
        self.value = self.bound(qt_round(v, self.decimals));
    }
}

/// An integer spin box (QSpinBox).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntSpin {
    /// The value.
    pub value: i32,
    /// The lowest value.
    pub min: i32,
    /// The highest value.
    pub max: i32,
    /// The step of the arrows.
    pub step: i32,
    /// The unit the page shows after the box, or empty. qtmonitor showed it
    /// as a label beside the spin box, not as the box's suffix, so it is not
    /// part of the probe's fingerprint (whose `suffix` stays empty).
    pub unit: &'static str,
}

impl IntSpin {
    /// setValue: clamped.
    pub fn set_value(&mut self, v: i32) {
        self.value = v.clamp(self.min, self.max);
    }
}

/// One radio button: its enum value, text and tooltip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// The enum value it stands for (PBEnumGroup's button id).
    pub id: i32,
    /// Its text.
    pub text: &'static str,
    /// Its own tooltip, or empty.
    pub tooltip: &'static str,
}

/// Shorthand for a [`Choice`].
pub(super) const fn choice(id: i32, text: &'static str, tooltip: &'static str) -> Choice {
    Choice { id, text, tooltip }
}

/// An exclusive group of radio buttons (PBEnumGroup), the first checked at
/// first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioGroup {
    /// The buttons, in order.
    pub choices: &'static [Choice],
    /// The checked button's id.
    pub checked: i32,
}

impl RadioGroup {
    /// The group with its first button checked.
    pub(super) fn new(choices: &'static [Choice]) -> Self {
        RadioGroup {
            choices,
            checked: choices[0].id,
        }
    }
    /// Checks the button for `id`; an id with no button changes nothing.
    pub fn set_checked(&mut self, id: i32) {
        if self.choices.iter().any(|c| c.id == id) {
            self.checked = id;
        }
    }
}

// ---- Controls, as the UI and the probe see them ------------------------

/// What a control is and holds.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlKind {
    /// Radio buttons; `checked` is the chosen [`Choice::id`].
    Radio {
        /// The buttons.
        choices: &'static [Choice],
        /// The checked one.
        checked: i32,
    },
    /// A check box.
    Check {
        /// Its text.
        text: &'static str,
        /// Ticked.
        checked: bool,
    },
    /// A decimal spin box.
    Double(DoubleSpin, &'static str),
    /// An integer spin box.
    Int(IntSpin),
    /// A whole-hour UTC date and time.
    DateTime(DateEdit),
}

/// One control of a shown panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    /// What an edit names it by (`"start"`, `"adxl.range"`, ...).
    pub id: String,
    /// The titles of the groups around it, outermost first.
    pub path: &'static [&'static str],
    /// Its form label, or empty.
    pub label: &'static str,
    /// Its tooltip (a radio group's own), or empty.
    pub tooltip: &'static str,
    /// It can be edited now.
    pub enabled: bool,
    /// What it holds.
    pub kind: ControlKind,
}

/// `%.9g`, the probe's number format.
fn num(v: f64) -> String {
    format_g(v, 9, 9, |_| true)
}

impl Control {
    /// The probe's description lines (`configprobe.cpp`, `describe()`):
    /// one per radio button, one for anything else.
    pub fn fingerprint(&self) -> Vec<String> {
        let path = self.path.join(" > ");
        let tail = |enabled: bool, tooltip: &str| {
            let mut t = format!("enabled={}", u8::from(enabled));
            if !tooltip.is_empty() {
                t += &format!(" tooltip=\"{tooltip}\"");
            }
            t
        };
        let line = |body: String| format!("{path} | {body}");
        match &self.kind {
            ControlKind::Radio { choices, checked } => choices
                .iter()
                .map(|c| {
                    line(format!(
                        "radio text=\"{}\" checked={} {}",
                        c.text,
                        u8::from(c.id == *checked),
                        tail(self.enabled, c.tooltip)
                    ))
                })
                .collect(),
            ControlKind::Check { text, checked } => vec![line(format!(
                "check text=\"{text}\" checked={} {}",
                u8::from(*checked),
                tail(self.enabled, self.tooltip)
            ))],
            ControlKind::Double(d, suffix) => vec![line(format!(
                "double label=\"{}\" value={} min={} max={} step={} decimals={} prefix=\"\" suffix=\"{suffix}\" {}",
                self.label,
                num(d.value),
                num(d.min),
                num(d.max),
                num(d.step),
                d.decimals,
                tail(self.enabled, self.tooltip)
            ))],
            ControlKind::Int(i) => vec![line(format!(
                "int label=\"{}\" value={} min={} max={} step={} prefix=\"\" suffix=\"\" {}",
                self.label,
                i.value,
                i.min,
                i.max,
                i.step,
                tail(self.enabled, self.tooltip)
            ))],
            ControlKind::DateTime(d) => vec![line(format!(
                "datetime label=\"{}\" value={} min={} max={} format=\"{DATE_FORMAT}\" {}",
                self.label,
                d.value,
                d.min,
                d.max,
                tail(self.enabled, self.tooltip)
            ))],
        }
    }

    /// The control for the page: its id, kind, label, tooltip, enabled and
    /// value, with its range and choices.
    pub fn view(&self) -> Value {
        let mut v = json!({
            "id": self.id, "group": self.path.last().copied().unwrap_or(""),
            "label": self.label, "tooltip": self.tooltip, "enabled": self.enabled,
        });
        let extra = match &self.kind {
            ControlKind::Radio { choices, checked } => json!({
                "kind": "radio", "value": checked,
                "choices": choices.iter().map(|c| json!({ "id": c.id, "text": c.text.trim_end(), "tooltip": c.tooltip })).collect::<Vec<_>>(),
            }),
            ControlKind::Check { text, checked } => {
                json!({ "kind": "check", "text": text, "value": checked })
            }
            ControlKind::Double(d, suffix) => json!({
                "kind": "number", "value": d.value, "min": d.min, "max": d.max, "step": d.step,
                "decimals": d.decimals, "suffix": suffix.trim(),
            }),
            ControlKind::Int(i) => json!({
                "kind": "number", "value": i.value, "min": i.min, "max": i.max, "step": i.step, "decimals": 0, "suffix": i.unit,
            }),
            ControlKind::DateTime(d) => {
                json!({ "kind": "datetime", "value": d.value, "min": d.min, "max": d.max })
            }
        };
        for (k, x) in extra.as_object().expect("object") {
            v[k] = x.clone();
        }
        v
    }
}
