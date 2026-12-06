//! What the configuration implies for run time: the Configuration tab's Run
//! Time summary and the Endurance start check.
//!
//! The figures come from `tagcore::endurance`, which reads each firmware
//! target's `endurance.toml`. This module decides which target speaks for
//! the document, keeps the session's assumptions (the cell, the activity
//! level), and turns an [`Estimate`] into the summary's text and the start
//! check's sentence, so the page only draws. The summary is not one of the
//! form's panels: it reads the configuration the form collects and writes
//! nothing, so the configuration probe is untouched. See
//! `docs/shared/design/proposals/configuration-endurance-estimates.md`.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tagcore::endurance::{
    self, ActivityLevel, Budget, Data, Estimate, HOURS_BELOW_DAYS, Inputs, Spread, TagStorage,
    Target, Withheld, duration_in, range_text,
};
use tagcore::proto::{Config, TagInfo, TagType};

/// The user's choices beyond the configuration, kept for the session only:
/// the cell assumed for each target, and how active the animal is.
#[derive(Debug, Clone, Default)]
pub struct Assumptions {
    /// The cell id chosen for each target, by target name; a target with no
    /// entry uses its default cell.
    cells: BTreeMap<String, String>,
    /// How active the animal is assumed to be, for every target.
    pub activity: ActivityLevel,
}

impl Assumptions {
    /// The cell chosen for `target`, if one was.
    pub fn cell_for(&self, target: &str) -> Option<&str> {
        self.cells.get(target).map(String::as_str)
    }

    /// Chooses `cell` for `target`, for the rest of the session. A cell the
    /// target's board does not take is refused (returns false).
    pub fn set_cell(&mut self, target: &Target, cell: &str) -> bool {
        let Data::Model(model) = &target.data else {
            return false;
        };
        if !model.cells.iter().any(|c| c == cell) {
            return false;
        }
        self.cells.insert(target.name.clone(), cell.to_owned());
        true
    }
}

/// The activity level for `percent`, if it is one of the levels.
pub fn activity_from_percent(percent: u64) -> Option<ActivityLevel> {
    ActivityLevel::ALL
        .into_iter()
        .find(|a| u64::from(a.percent()) == percent)
}

/// Why a target speaks for the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// It is the attached tag's own firmware target.
    Attached,
    /// No tag of the document's type is attached, so the type's default
    /// target stands for it.
    Typical,
}

/// The document's run-time estimate, and where it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// The document's tag type.
    pub tag_type: TagType,
    /// The target the figures come from, or `None` when no file speaks for
    /// the type.
    pub target: Option<&'static Target>,
    /// Why that target.
    pub basis: Basis,
    /// The estimate, or why there is none.
    pub estimate: Result<Estimate, Withheld>,
}

/// The target that speaks for a document of `document_type`.
///
/// The attached tag's own target when a tag of that type is attached and its
/// `source_path` names a target with a file, even one with no data, since
/// that is the firmware Start will configure; otherwise the type's default
/// target, if any.
pub fn choose_target(
    document_type: TagType,
    attached: Option<&TagInfo>,
) -> (Option<&'static Target>, Basis) {
    if let Some(info) = attached
        && info.tag_type() == document_type
        && let Some(t) = endurance::for_source_path(&info.source_path)
    {
        return (Some(t), Basis::Attached);
    }
    (endurance::default_for_type(document_type), Basis::Typical)
}

/// The estimate for `config`, a document of `document_type`, at `now`
/// (seconds since the epoch), with the session's `assumptions`.
/// `tag_storage` is the attached tag's data log, from its identity record;
/// it is used only when that tag's own target speaks for the document.
pub fn summarize(
    config: &Config,
    document_type: TagType,
    attached: Option<&TagInfo>,
    tag_storage: Option<TagStorage>,
    assumptions: &Assumptions,
    now: i64,
) -> Summary {
    let (target, basis) = choose_target(document_type, attached);
    let estimate = match target {
        None => Err(Withheld {
            reason: format!(
                "No endurance data for {}: no firmware target describes it",
                document_type.as_str_name()
            ),
        }),
        Some(t) => {
            let cell = assumptions.cell_for(&t.name);
            let inputs = Inputs {
                cell,
                activity: assumptions.activity,
                now_epoch_s: now,
                // Another tag's storage says nothing of a typical one.
                tag_storage: tag_storage.filter(|_| basis == Basis::Attached),
            };
            t.estimate(config, &inputs)
        }
    };
    Summary {
        tag_type: document_type,
        target,
        basis,
        estimate,
    }
}

/// One budget's line: `{label, text, binding}`, in hours when `hours`.
fn budget_line(
    label: &str,
    figure: &Result<Spread, Withheld>,
    binding: bool,
    after: &str,
    hours: bool,
) -> Value {
    let text = match figure {
        Ok(days) => format!("{}{after}", duration_in(*days, hours)),
        Err(w) => format!("not estimated: {w}"),
    };
    json!({ "label": label, "text": text, "binding": binding })
}

impl Summary {
    /// The summary as the view state's `config.endurance` (see the UI
    /// contract).
    pub fn view(&self) -> Value {
        let basis = match (self.target, self.basis) {
            (Some(t), Basis::Attached) => format!("For this tag's firmware target, {}.", t.name),
            (Some(t), Basis::Typical) => format!(
                "Typical for {}, from the {} target.",
                self.tag_type.as_str_name(),
                t.name
            ),
            (None, _) => String::new(),
        };
        let e = match &self.estimate {
            Err(w) => {
                return json!({
                    "available": false, "message": format!("{w}."), "basis": basis,
                    "cell": null, "activity": null, "lines": [], "verdict": null,
                    "notes": [], "footnote": "",
                });
            }
            Ok(e) => e,
        };
        let model = match self.target.map(|t| &t.data) {
            Some(Data::Model(m)) => m,
            _ => unreachable!("an estimate comes from a model"),
        };
        let cell = json!({
            "value": e.cell.id,
            "choices": model.cells.iter().filter_map(|id| endurance::cell(id))
                .map(|c| json!({ "id": c.id, "text": c.name })).collect::<Vec<_>>(),
        });
        let activity = e.activity.map(|a| {
            json!({
                "value": a.percent(),
                "choices": ActivityLevel::ALL.iter()
                    .map(|l| json!({ "id": l.percent(), "text": format!("{}% of the time", l.percent()) }))
                    .collect::<Vec<_>>(),
            })
        });
        let current = match &e.running_ua {
            Ok(i) => range_text(i.low, i.high, "\u{b5}A"),
            Err(w) => format!("not estimated: {w}"),
        };
        let storage_after = e
            .storage_limit
            .as_ref()
            .map(|l| format!(", {l}"))
            .unwrap_or_default();
        // Both budgets in one unit, the shorter's, so they compare at a glance.
        let shortest = [&e.energy_days, &e.storage_days]
            .iter()
            .filter_map(|r| r.as_ref().ok().map(|d| d.low))
            .fold(f64::INFINITY, f64::min);
        let hours = shortest < HOURS_BELOW_DAYS;
        let lines = vec![
            json!({ "label": "Current while logging", "text": current, "binding": false }),
            budget_line(
                "Battery",
                &e.energy_days,
                e.binding == Some(Budget::Energy),
                ", an upper bound",
                hours,
            ),
            budget_line(
                "Storage",
                &e.storage_days,
                e.binding == Some(Budget::Storage),
                &storage_after,
                hours,
            ),
        ];
        let (verdict, warn) = e.verdict_text();
        json!({
            "available": true,
            "message": "",
            "basis": basis,
            "cell": cell,
            "activity": activity,
            "lines": lines,
            "verdict": { "text": verdict, "warn": warn },
            "notes": e.notes,
            "footnote": format!(
                "Days count from the start of logging. Battery figures use the cell's nominal \
                 capacity, so they are an upper bound, subject to the charging protocol and other \
                 factors. Measured on {} at {} V.",
                model.measured_firmware, model.supply_v
            ),
        })
    }

    /// The Endurance start check's sentence, when the estimate ends the run
    /// before the schedule does, on the worst figures: `"Storage fills after
    /// about 360 days; the schedule runs 400 days."`. `None` when it passes,
    /// including when the schedule has no end or a figure is unknown.
    pub fn start_check(&self) -> Option<String> {
        self.estimate.as_ref().ok()?.start_warning()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tagcore::configshape::ConfigShape;
    use tagcore::proto::config::Interval;

    /// 2026-12-06 00:00:00 UTC.
    const NOW: i64 = 1_796_515_200;

    /// With no tag, the type's default target speaks; with a tag of that
    /// type, its own target does, even one with no data.
    #[test]
    fn the_attached_tags_target_speaks_for_it() {
        let (t, b) = choose_target(TagType::Imutag, None);
        assert_eq!(
            (t.unwrap().name.as_str(), b),
            ("IMUTagNandBmp581", Basis::Typical)
        );

        let mut info = TagInfo {
            source_path: "embedded/tags/IMUTagNand".into(),
            ..TagInfo::default()
        };
        info.set_tag_type(TagType::Imutag);
        let (t, b) = choose_target(TagType::Imutag, Some(&info));
        assert_eq!(
            (t.unwrap().name.as_str(), b),
            ("IMUTagNand", Basis::Attached)
        );

        // A tag of another type does not speak for the document.
        let (t, b) = choose_target(TagType::Prestag, Some(&info));
        assert_eq!((t.unwrap().name.as_str(), b), ("PresTag", Basis::Typical));
    }

    /// The defaults' summaries: open-ended, binding marked, no warning.
    #[test]
    fn default_summaries() {
        let a = Assumptions::default();
        let c = ConfigShape::default_config(TagType::Prestag).unwrap();
        let s = summarize(&c, TagType::Prestag, None, None, &a, NOW);
        let v = s.view();
        assert_eq!(v["available"], true);
        assert_eq!(v["lines"][1]["text"], "560\u{2013}630 days, an upper bound");
        assert_eq!(v["lines"][1]["binding"], true);
        assert_eq!(v["lines"][2]["text"], "730 days, external flash");
        assert_eq!(v["activity"], Value::Null);
        assert_eq!(v["verdict"]["warn"], false);
        assert_eq!(s.start_check(), None);

        let c = ConfigShape::default_config(TagType::Bittagng).unwrap();
        let v = summarize(&c, TagType::Bittagng, None, None, &a, NOW).view();
        assert_eq!(v["available"], false);
        assert!(
            v["message"]
                .as_str()
                .unwrap()
                .starts_with("No endurance data for BitTagNG")
        );
    }

    /// A schedule longer than the battery fails the start check, with the
    /// worst figure; the cell and activity choices change the figures.
    #[test]
    fn a_long_schedule_fails_the_start_check() {
        let mut a = Assumptions::default();
        let mut c = ConfigShape::default_config(TagType::Prestag).unwrap();
        c.active_interval = Some(Interval {
            start_epoch: NOW as i32,
            end_epoch: NOW as i32 + 600 * 86_400,
        });
        let s = summarize(&c, TagType::Prestag, None, None, &a, NOW);
        assert_eq!(
            s.start_check().as_deref(),
            Some("The battery may be empty after about 560 days; the schedule runs 600 days.")
        );
        assert_eq!(s.view()["verdict"]["warn"], true);

        let prestag = endurance::target("PresTag").unwrap();
        assert!(!a.set_cell(prestag, "LiPo12"));
        assert!(a.set_cell(prestag, "MS920SE"));
        let s = summarize(&c, TagType::Prestag, None, None, &a, NOW);
        assert_eq!(s.start_check(), None, "{:?}", s.view());

        let c = ConfigShape::default_config(TagType::BittagLe).unwrap();
        let busy = summarize(&c, TagType::BittagLe, None, None, &a, NOW).view();
        a.activity = activity_from_percent(10).unwrap();
        let quiet = summarize(&c, TagType::BittagLe, None, None, &a, NOW).view();
        assert_eq!(busy["activity"]["value"], 20);
        assert_eq!(quiet["activity"]["value"], 10);
        assert_ne!(busy["lines"][0]["text"], quiet["lines"][0]["text"]);
    }
}
