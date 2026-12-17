//! The schedule panel: the logging interval, the start delay or the
//! period, and the two hibernation rows, with the whole-hour rounding and
//! start-before-end rules qtmonitor's schedule panel applies. Re-exported by
//! `configform`.

use serde_json::Value;
use tagcore::proto::{Config, config::Interval};

use super::widgets::{
    Choice, Control, ControlKind, DateEdit, FOREVER, IntSpin, ceil_hour, choice, floor_hour,
    round_epoch,
};

/// Which fields the schedule panel owns (SchedulePanel::Variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleVariant {
    /// active_interval and hibernate.
    Interval,
    /// The above and PresTag's period.
    IntervalWithPeriod,
    /// IMUTag's start_delay only.
    StartDelay,
}

/// Rows the hibernation group has (the most any firmware accepts).
const HIBERNATE_ROWS: usize = 2;

/// One hibernation row (Hibernate): In use, start and end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HibernateRow {
    /// In use; the times are editable only while it is.
    pub in_use: bool,
    /// Start of hibernation, rounded down to the hour.
    pub start: DateEdit,
    /// End of hibernation, rounded up to the hour.
    pub end: DateEdit,
}

impl HibernateRow {
    /// A new, unused row.
    pub(super) fn new() -> Self {
        HibernateRow {
            in_use: false,
            start: DateEdit::new(),
            end: DateEdit::new(),
        }
    }
    /// The start box's setDateTime and its handler.
    fn set_start(&mut self, v: i64) {
        if !self.start.assign(v) {
            return;
        }
        let dt = self.start.value;
        if floor_hour(dt) != dt {
            return self.set_start(floor_hour(dt));
        }
        if dt > self.end.value {
            self.set_end(dt);
        }
    }
    /// The end box's setDateTime and its handler.
    fn set_end(&mut self, v: i64) {
        if !self.end.assign(v) {
            return;
        }
        let dt = self.end.value;
        if ceil_hour(dt) != dt {
            return self.set_end(ceil_hour(dt));
        }
        if dt < self.start.value {
            self.set_start(dt);
        }
    }
}

/// The schedule panel (SchedulePanel): start, run, hibernation, and the
/// period or start delay.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    /// Its fields.
    pub(super) variant: ScheduleVariant,
    /// Start Immediately (else On the start time).
    pub start_now: bool,
    /// Run Indefinitely (else Until the end time).
    pub run_indefinitely: bool,
    /// The start time.
    pub start: DateEdit,
    /// The end time.
    pub end: DateEdit,
    /// The hibernation rows; the first `row_count` are shown.
    pub rows: [HibernateRow; HIBERNATE_ROWS],
    /// Rows the last load showed.
    pub row_count: usize,
    /// PresTag's sample period, seconds.
    pub period: IntSpin,
    /// IMUTag's start delay, minutes.
    pub start_delay: IntSpin,
}

impl Schedule {
    /// The panel, its groups chosen by `variant`.
    pub(super) fn new(variant: ScheduleVariant) -> Self {
        Schedule {
            variant,
            start_now: true,
            run_indefinitely: true,
            start: DateEdit::new(),
            end: DateEdit::new(),
            rows: [HibernateRow::new(), HibernateRow::new()],
            row_count: 0,
            period: IntSpin {
                value: 10,
                min: 1,
                max: 300,
                step: 10,
                unit: "seconds",
            },
            start_delay: IntSpin {
                value: 0,
                min: 0,
                max: 120,
                step: 1,
                unit: "minutes",
            },
        }
    }
    /// It owns the interval and hibernation.
    pub(super) fn interval(&self) -> bool {
        self.variant != ScheduleVariant::StartDelay
    }

    /// The start box's setDateTime and its handler: whole hours, and the
    /// end may not be earlier.
    fn set_start(&mut self, v: i64) {
        if self.start.assign(v) {
            self.start_changed();
        }
    }
    /// on_StartDateTime_dateTimeChanged.
    fn start_changed(&mut self) {
        let dt = self.start.value;
        if ceil_hour(dt) != dt {
            return self.set_start(ceil_hour(dt));
        }
        if self.end.assign_min(dt) {
            self.end_changed();
        }
    }
    /// The end box's setDateTime and its handler.
    fn set_end(&mut self, v: i64) {
        if self.end.assign(v) {
            self.end_changed();
        }
    }
    /// on_EndDateTime_dateTimeChanged: whole hours.
    fn end_changed(&mut self) {
        let dt = self.end.value;
        if ceil_hour(dt) != dt {
            self.set_end(ceil_hour(dt));
        }
    }

    /// SchedulePanel::load; `now` is the clock, seconds.
    pub(super) fn load(&mut self, config: &Config, now: i64) {
        let now = round_epoch(now, 60);
        if self.interval() {
            let (start_epoch, end_epoch) = match &config.active_interval {
                Some(i) => (i.start_epoch, i.end_epoch),
                None => (0, FOREVER),
            };
            let start = round_epoch(i64::from(start_epoch), 60);
            self.run_indefinitely = end_epoch == FOREVER;
            self.set_end(i64::from(end_epoch));
            if self.start.assign_min(now) {
                self.start_changed();
            }
            if start < now {
                self.start_now = true;
                self.set_start(now);
            } else {
                self.start_now = false;
                self.set_start(start);
            }
            if self.run_indefinitely {
                self.set_end(self.start.value);
            }
            // An unset row (0 or INT32_MAX) loads as an unused row at 0 to 0.
            self.row_count = config.hibernate.len().min(HIBERNATE_ROWS);
            for (i, row) in self.rows.iter_mut().enumerate().take(self.row_count) {
                let h = &config.hibernate[i];
                if h.start_epoch == FOREVER || h.start_epoch == 0 {
                    row.set_start(0);
                    row.set_end(0);
                    row.in_use = false;
                } else {
                    row.set_start(i64::from(h.start_epoch));
                    row.set_end(i64::from(h.end_epoch));
                    row.in_use = true;
                }
            }
        }
        // A zero period leaves the previous value: the firmware rejects 0.
        if self.variant == ScheduleVariant::IntervalWithPeriod && config.period != 0 {
            self.period.set_value(config.period as i32);
        }
        if self.variant == ScheduleVariant::StartDelay {
            let minutes = if config.start_delay > 0 {
                config.start_delay - 1
            } else {
                0
            };
            self.start_delay.set_value(minutes as i32);
        }
    }

    /// SchedulePanel::store; `now` is the clock, seconds.
    pub(super) fn store(&self, config: &mut Config, now: i64) {
        if self.interval() {
            let start = self.start.value;
            let end = self.end.value;
            let start_epoch = if self.start_now || start < now {
                0
            } else {
                start as i32
            };
            let end_epoch = if !self.run_indefinitely && end < i64::from(FOREVER) {
                end as i32
            } else {
                FOREVER
            };
            config.active_interval = Some(Interval {
                start_epoch,
                end_epoch,
            });
            config.hibernate = self.rows[..self.row_count]
                .iter()
                .map(|r| Interval {
                    start_epoch: if r.in_use { r.start.value as i32 } else { 0 },
                    end_epoch: if r.in_use { r.end.value as i32 } else { 0 },
                })
                .collect();
        }
        if self.variant == ScheduleVariant::IntervalWithPeriod {
            config.period = self.period.value as u32;
        }
        if self.variant == ScheduleVariant::StartDelay {
            config.start_delay = (self.start_delay.value + 1) as u32;
        }
    }

    /// The user ticked or cleared a row's In use (hibernateInUseClicked): a
    /// row first put in use starts at the logging start, rounded up to the
    /// hour, and lasts an hour.
    fn in_use_clicked(&mut self, row: usize, on: bool) {
        let start = round_epoch(self.start.value, 3600);
        let r = &mut self.rows[row];
        r.in_use = on;
        if !on || r.start.value as i32 > 0 {
            return;
        }
        r.set_start(i64::from(start as i32));
        r.set_end(i64::from((start + 3600) as i32));
    }

    /// The panel's shown controls.
    pub(super) fn controls(&self, enabled: bool) -> Vec<Control> {
        const START: &[&str] = &["Logging Schedule", "Start"];
        const RUN: &[&str] = &["Logging Schedule", "Run"];
        const HIB: &[&str] = &["Logging Schedule", "Hibernation"];
        static START_MODE: [Choice; 2] = [
            choice(
                0,
                "Immediately",
                "Start data collection as soon as possible.",
            ),
            choice(1, "On   ", "Start data collection at a specific time."),
        ];
        static RUN_MODE: [Choice; 2] = [
            choice(
                0,
                "Indefinitely",
                "Collect data for as long as possible, until either battery or storage runs out.",
            ),
            choice(1, "Until", "Stop collecting data at a specific time."),
        ];
        let c = |id: &str, path, label, tooltip, en, kind| Control {
            id: id.into(),
            path,
            label,
            tooltip,
            enabled: en,
            kind,
        };
        let mut out = Vec::new();
        if self.interval() {
            out.push(c(
                "start_mode",
                START,
                "",
                "Set data collection starting conditions.",
                enabled,
                ControlKind::Radio {
                    choices: &START_MODE,
                    checked: i32::from(!self.start_now),
                },
            ));
            out.push(c(
                "start",
                START,
                "",
                "Programmed date/time to start data collection (UTC, whole hours)",
                enabled,
                ControlKind::DateTime(self.start.clone()),
            ));
            out.push(c(
                "run_mode",
                RUN,
                "",
                "Set data collection ending conditions.",
                enabled,
                ControlKind::Radio {
                    choices: &RUN_MODE,
                    checked: i32::from(!self.run_indefinitely),
                },
            ));
            out.push(c(
                "end",
                RUN,
                "",
                "Programmed date/time to halt data collection (UTC, whole hours)",
                enabled,
                ControlKind::DateTime(self.end.clone()),
            ));
            for (i, r) in self.rows.iter().enumerate().take(self.row_count) {
                out.push(c(
                    &format!("hib{i}.in_use"),
                    HIB,
                    "",
                    "Hibernate between the start and end below. Unchecked, the row is not used.",
                    enabled,
                    ControlKind::Check {
                        text: "In use",
                        checked: r.in_use,
                    },
                ));
                out.push(c(
                    &format!("hib{i}.start"),
                    HIB,
                    "Start",
                    "Start hibernating at this date/time (UTC, whole hours)",
                    enabled && r.in_use,
                    ControlKind::DateTime(r.start.clone()),
                ));
                out.push(c(&format!("hib{i}.end"), HIB, "End",
                    "Stop hibernating at this date/time (UTC, whole hours). The tag checks once an hour, on the hour, whether to stop hibernating.",
                    enabled && r.in_use, ControlKind::DateTime(r.end.clone())));
            }
        }
        if self.variant == ScheduleVariant::IntervalWithPeriod {
            out.push(c(
                "period",
                &["Logging Schedule", "Period"],
                "",
                "Data sample period",
                enabled,
                ControlKind::Int(self.period.clone()),
            ));
        }
        if self.variant == ScheduleVariant::StartDelay {
            out.push(c(
                "start_delay",
                &["Logging Schedule", "Start Delay"],
                "",
                "Start delay in minutes -- rounded to next minute",
                enabled,
                ControlKind::Int(self.start_delay.clone()),
            ));
        }
        out
    }

    /// One user edit; false when `id` is not this panel's.
    pub(super) fn edit(&mut self, id: &str, v: &Value) -> bool {
        let int = v.as_i64().unwrap_or(0);
        match id {
            // Choosing Immediately or On changes nothing else: the groups'
            // click handlers never run, since the groups are not checkable.
            "start_mode" => self.start_now = int == 0,
            "run_mode" => self.run_indefinitely = int == 0,
            "start" => self.set_start(int),
            "end" => self.set_end(int),
            "period" => self.period.set_value(int as i32),
            "start_delay" => self.start_delay.set_value(int as i32),
            _ => {
                let Some((row, field)) = id.strip_prefix("hib").and_then(|r| r.split_once('.'))
                else {
                    return false;
                };
                let Some(row) = row.parse::<usize>().ok().filter(|r| *r < self.row_count) else {
                    return false;
                };
                match field {
                    "in_use" => self.in_use_clicked(row, v.as_bool().unwrap_or(false)),
                    "start" => self.rows[row].set_start(int),
                    "end" => self.rows[row].set_end(int),
                    _ => return false,
                }
            }
        }
        true
    }
}
