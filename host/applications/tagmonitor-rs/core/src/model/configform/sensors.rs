//! The sensor panels: the BitTag log format, the ADXL362/ADXL367
//! accelerometer in its four variants, and the LSM6 IMU's rate and ranges.
//! Re-exported by `configform`.

use serde_json::Value;
use tagcore::proto::{Adxl362, BitTagLogFmt, Config, adxl362, lsm6dsv};

use super::widgets::{Choice, Control, ControlKind, DoubleSpin, RadioGroup, choice};

/// The BitTag log format buttons.
pub(super) static BITTAG_LOG: [Choice; 4] = [
    choice(
        BitTagLogFmt::BittagBitpersec as i32,
        "Activity Bit Per Second",
        "",
    ),
    choice(
        BitTagLogFmt::BittagBitspermin as i32,
        "Activity Count Per Minute",
        "",
    ),
    choice(
        BitTagLogFmt::BittagBitsperfourmin as i32,
        "Activity Count Per Four Minutes",
        "",
    ),
    choice(
        BitTagLogFmt::BittagBitsperfivemin as i32,
        "Activity Count Per Five Minutes",
        "",
    ),
];

/// The message BitTagLogPanel shows for a BitTag with no log format.
pub const MISSING_BITTAG_LOG: &str = "Configuring BitTag but missing log specification";

// ---- The accelerometer panel -------------------------------------------------

/// Which meaning of the adxl362 fields the panel edits (Adxl362Panel::Variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdxlVariant {
    /// The classic BitTag: range, rate, filter and three thresholds.
    Standard,
    /// BitTag LE and BitPresTag wake mode.
    Wake362,
    /// BitTagNG (ADXL367) and UIUCTag (ADXL362 or ADXL367) wake-up.
    Wake367,
}

/// Range buttons (Standard).
static ADXL_RANGE: [Choice; 3] = [
    choice(adxl362::Rng::R2g as i32, "+/- 2g", ""),
    choice(adxl362::Rng::R4g as i32, "+/- 4g", ""),
    choice(adxl362::Rng::R8g as i32, "+/- 8g", ""),
];
/// Sample rate buttons (Standard).
static ADXL_ODR: [Choice; 6] = [
    choice(adxl362::Odr::S125 as i32, "12.5 Hz", "12.5 samples/second"),
    choice(adxl362::Odr::S25 as i32, "25 Hz", "25 samples/second"),
    choice(adxl362::Odr::S50 as i32, "50 Hz", "50 samples/second"),
    choice(adxl362::Odr::S100 as i32, "100 Hz", "100 samples/second"),
    choice(adxl362::Odr::S200 as i32, "200 Hz", "200 samples/second"),
    choice(adxl362::Odr::S400 as i32, "400 Hz", "400 samples/second"),
];
/// Anti-alias filter buttons (Standard).
static ADXL_FILTER: [Choice; 2] = [
    choice(
        adxl362::Aa::AAquarter as i32,
        "1/4 Sample Rate",
        "filter cutoff -- 1/4 sample rate",
    ),
    choice(
        adxl362::Aa::AAhalf as i32,
        "1/2 Sample Rate",
        "filter cutoff -- 1/2 sample rate",
    ),
];

/// The accelerometer panel (Adxl362Panel).
#[derive(Debug, Clone, PartialEq)]
pub struct Adxl {
    /// Which meaning the fields have.
    pub(super) variant: AdxlVariant,
    /// Also writes accel_type (BitTagNG).
    pub(super) owns_accel_type: bool,
    /// The last load saw accel_type ADXL367.
    reported_367: bool,
    /// Range, rate and filter (Standard only).
    pub range: RadioGroup,
    /// Sample rate (Standard only).
    pub freq: RadioGroup,
    /// Anti-alias filter (Standard only).
    pub filter: RadioGroup,
    /// act_thresh_g.
    pub act: DoubleSpin,
    /// inact_thresh_g (not Wake367).
    pub inact: DoubleSpin,
    /// inactive_sec: seconds or samples, by variant.
    pub inactive: DoubleSpin,
}

/// The threshold scale of a range (on_adxlrange_clicked): ±2, 4, 8 g gives
/// 1, 2, 4.
fn range_scale(id: i32) -> f64 {
    match adxl362::Rng::try_from(id) {
        Ok(adxl362::Rng::R4g) => 2.0,
        Ok(adxl362::Rng::R8g) => 4.0,
        _ => 1.0,
    }
}

/// The sample period of a rate (on_adxlfreq_clicked), seconds.
fn rate_period(id: i32) -> f64 {
    match adxl362::Odr::try_from(id) {
        Ok(adxl362::Odr::S25) => 1.0 / 25.0,
        Ok(adxl362::Odr::S50) => 1.0 / 50.0,
        Ok(adxl362::Odr::S100) => 1.0 / 100.0,
        Ok(adxl362::Odr::S200) => 1.0 / 200.0,
        Ok(adxl362::Odr::S400) => 1.0 / 400.0,
        _ => 1.0 / 12.5,
    }
}

impl Adxl {
    /// The panel, its limits fixed per variant in the constructor's order:
    /// QDoubleSpinBox rounds its limits to the decimals in force.
    pub(super) fn new(variant: AdxlVariant, owns_accel_type: bool) -> Self {
        let mut a = Adxl {
            variant,
            owns_accel_type: variant == AdxlVariant::Wake367 && owns_accel_type,
            reported_367: false,
            range: RadioGroup::new(&ADXL_RANGE),
            freq: RadioGroup::new(&ADXL_ODR),
            filter: RadioGroup::new(&ADXL_FILTER),
            act: DoubleSpin::new(),
            inact: DoubleSpin::new(),
            inactive: DoubleSpin::new(),
        };
        match variant {
            AdxlVariant::Standard => {
                a.act.set_decimals(2);
                a.inactive.set_decimals(2);
            }
            AdxlVariant::Wake362 => {
                a.range_clicked(adxl362::Rng::R4g as i32);
                a.freq_clicked(adxl362::Odr::S125 as i32);
                a.act.set_decimals(2);
                a.inact.set_decimals(2);
                a.inactive.set_range(1.0, 255.0);
                a.inactive.step = 1.0;
                a.inactive.set_decimals(0);
            }
            AdxlVariant::Wake367 => {
                a.range_clicked(adxl362::Rng::R2g as i32);
                a.freq_clicked(adxl362::Odr::S125 as i32);
                a.act.set_range(0.2, 0.7);
                a.act.step = 0.05;
                a.act.set_decimals(2);
                a.inactive.set_range(3.0, 12.0);
                a.inactive.step = 1.0;
                a.inactive.set_decimals(0);
            }
        }
        a
    }
    /// The inactive threshold is a control.
    pub(super) fn has_inact(&self) -> bool {
        self.variant != AdxlVariant::Wake367
    }
    /// on_adxlrange_clicked: thresholds over range/64 to range.
    fn range_clicked(&mut self, id: i32) {
        let r = range_scale(id);
        for spin in [&mut self.act, &mut self.inact] {
            spin.set_range(r / 64.0, r);
            spin.step = r / 64.0;
        }
    }
    /// on_adxlfreq_clicked: inactivity over 1 to 255 samples.
    fn freq_clicked(&mut self, id: i32) {
        let d = rate_period(id);
        self.inactive.set_range(d, d * 255.0);
        self.inactive.step = d;
    }

    /// Adxl362Panel::load.
    pub(super) fn load(&mut self, config: &Config) {
        let adxl = config.adxl362.unwrap_or_default();
        self.reported_367 = adxl.accel_type == adxl362::AdxlType::AdxlType367 as i32;
        if self.variant == AdxlVariant::Standard {
            self.filter.set_checked(adxl.filter);
            self.freq.set_checked(adxl.freq);
            self.range.set_checked(adxl.range);
            self.freq_clicked(adxl.freq);
            self.range_clicked(adxl.range);
        }
        // Values after ranges, so out-of-range values clamp as displayed.
        if self.has_inact() {
            self.inact.set_value(f64::from(adxl.inact_thresh_g));
        }
        self.inactive.set_value(f64::from(adxl.inactive_sec));
        self.act.set_value(f64::from(adxl.act_thresh_g));
    }

    /// Adxl362Panel::store: onto the document's own adxl362.
    pub(super) fn store(&self, config: &mut Config) {
        let mut adxl: Adxl362 = config.adxl362.unwrap_or_default();
        if self.owns_accel_type {
            adxl.accel_type = if self.reported_367 {
                adxl362::AdxlType::AdxlType367
            } else {
                adxl362::AdxlType::AdxlType362
            } as i32;
        }
        if self.variant == AdxlVariant::Standard {
            adxl.freq = self.freq.checked;
            adxl.range = self.range.checked;
            adxl.filter = self.filter.checked;
        }
        if self.has_inact() {
            adxl.inact_thresh_g = self.inact.value as f32;
        }
        adxl.inactive_sec = self.inactive.value as f32;
        adxl.act_thresh_g = self.act.value as f32;
        config.adxl362 = Some(adxl);
    }

    /// The panel's controls.
    pub(super) fn controls(&self, enabled: bool) -> Vec<Control> {
        const STD: &[&str] = &["Accelerometer", "Activity Detection"];
        const WAKE: &[&str] = &["Activity Wakeup", "Activity Detection"];
        let c = |id: &str, path, label, tooltip, kind| Control {
            id: id.into(),
            path,
            label,
            tooltip,
            enabled,
            kind,
        };
        let dbl = |s: &DoubleSpin, suffix| ControlKind::Double(s.clone(), suffix);
        let radio = |g: &RadioGroup| ControlKind::Radio {
            choices: g.choices,
            checked: g.checked,
        };
        match self.variant {
            AdxlVariant::Standard => vec![
                c(
                    "adxl.range",
                    &["Accelerometer", "Range"],
                    "",
                    "Set Accelerometer Range",
                    radio(&self.range),
                ),
                c(
                    "adxl.freq",
                    &["Accelerometer", "Sample Rate"],
                    "",
                    "Set Accelerometer Sample Rate",
                    radio(&self.freq),
                ),
                c(
                    "adxl.filter",
                    &["Accelerometer", "Filter"],
                    "",
                    "Set Accelerometer Anti-Alias Filter",
                    radio(&self.filter),
                ),
                c(
                    "adxl.act",
                    STD,
                    "Active Threshold",
                    "Wakeup threshold",
                    dbl(&self.act, " g"),
                ),
                c(
                    "adxl.inact",
                    STD,
                    "Inactive Threshold",
                    "Sleep threshold",
                    dbl(&self.inact, " g"),
                ),
                c(
                    "adxl.inactive",
                    STD,
                    "Inactivity",
                    "Time below wakeup threshold to become inactive",
                    dbl(&self.inactive, " sec"),
                ),
            ],
            AdxlVariant::Wake362 => vec![
                c(
                    "adxl.act",
                    WAKE,
                    "Active Threshold",
                    "ADXL362 wake-up active threshold in g",
                    dbl(&self.act, " g"),
                ),
                c(
                    "adxl.inact",
                    WAKE,
                    "Inactive Threshold",
                    "ADXL362 wake-up inactive threshold in g",
                    dbl(&self.inact, " g"),
                ),
                c(
                    "adxl.inactive",
                    WAKE,
                    "Inactivity Samples",
                    "Samples below inactive threshold at 6 Hz",
                    dbl(&self.inactive, " samples"),
                ),
            ],
            AdxlVariant::Wake367 => vec![
                c(
                    "adxl.act",
                    WAKE,
                    "Wakeup Threshold",
                    "Wake-up threshold in g: the change from the reference acceleration that counts as activity",
                    dbl(&self.act, " g"),
                ),
                c(
                    "adxl.inactive",
                    WAKE,
                    "Inactivity Samples",
                    "Samples below the inactivity threshold before the accelerometer declares inactivity. Counted at its wake-up rate of about 6 Hz, so one sample is about 160 ms (e.g. 3 samples ≈ 0.5 s, 12 samples ≈ 2 s) -- not seconds directly.",
                    dbl(&self.inactive, " samples"),
                ),
            ],
        }
    }

    /// One user edit; false when `id` is not this panel's.
    pub(super) fn edit(&mut self, id: &str, v: &Value) -> bool {
        let standard = self.variant == AdxlVariant::Standard;
        let x = v.as_f64().unwrap_or(0.0);
        let int = v.as_i64().unwrap_or(0) as i32;
        match id {
            "adxl.range" if standard => {
                self.range.set_checked(int);
                self.range_clicked(int);
            }
            "adxl.freq" if standard => {
                self.freq.set_checked(int);
                self.freq_clicked(int);
            }
            "adxl.filter" if standard => self.filter.set_checked(int),
            "adxl.act" => self.act.set_value(x),
            "adxl.inact" if self.has_inact() => self.inact.set_value(x),
            "adxl.inactive" => self.inactive.set_value(x),
            _ => return false,
        }
        true
    }
}

// ---- The IMU panel -------------------------------------------------------------

/// LSM6 sample rate buttons.
pub(super) static LSM6_ODR: [Choice; 5] = [
    choice(lsm6dsv::Odr::S100 as i32, "100 Hz", ""),
    choice(lsm6dsv::Odr::S200 as i32, "200 Hz", ""),
    choice(lsm6dsv::Odr::S400 as i32, "400 Hz", ""),
    choice(lsm6dsv::Odr::S800 as i32, "800 Hz", ""),
    choice(lsm6dsv::Odr::S1600 as i32, "1600 Hz", ""),
];
/// LSM6 accelerometer range buttons.
pub(super) static LSM6_ACCEL: [Choice; 4] = [
    choice(lsm6dsv::Accel::R2g as i32, "+/- 2g", ""),
    choice(lsm6dsv::Accel::R4g as i32, "+/- 4g", ""),
    choice(lsm6dsv::Accel::R8g as i32, "+/- 8g", ""),
    choice(lsm6dsv::Accel::R16g as i32, "+/- 16g", ""),
];
/// LSM6 gyro range buttons.
pub(super) static LSM6_GYRO: [Choice; 6] = [
    choice(lsm6dsv::Gyro::R125dps as i32, "+/- 125dps", ""),
    choice(lsm6dsv::Gyro::R250dps as i32, "+/- 250dps", ""),
    choice(lsm6dsv::Gyro::R500dps as i32, "+/- 500dps", ""),
    choice(lsm6dsv::Gyro::R1000dps as i32, "+/- 1000dps", ""),
    choice(lsm6dsv::Gyro::R2000dps as i32, "+/- 2000dps", ""),
    choice(lsm6dsv::Gyro::R4000dps as i32, "+/- 4000dps", ""),
];
