//! The endurance report `tag-start` and `tag-endurance` print: an
//! [`Estimate`] from `tagcore::endurance` as text, and as JSON for scripts
//! such as `embedded/tools/tag_release_check.py`.

use serde_json::{Value, json};
use tagcore::endurance::{
    Budget, Data, Estimate, Spread, Target, Withheld, duration_text, range_text,
};

/// A figure's text, or why it was not estimated.
fn figure(r: &Result<Spread, Withheld>, show: impl Fn(&Spread) -> String) -> String {
    match r {
        Ok(s) => show(s),
        Err(why) => format!("not estimated ({why})"),
    }
}

/// The report as lines of text, the first naming the target and what is
/// assumed, then the current, battery, storage, verdict and notes, each
/// indented two spaces.
pub fn report_text(e: &Estimate) -> String {
    let assumed = match e.activity {
        Some(a) => format!("{}, {}% active", e.cell.name, a.percent()),
        None => e.cell.name.clone(),
    };
    let mut out = format!("Endurance ({}, {assumed}):\n", e.target);
    out += &format!(
        "  current while logging: {}\n",
        figure(&e.running_ua, |i| range_text(i.low, i.high, "uA"))
    );
    out += &format!(
        "  battery: {} (an upper bound: nominal capacity)\n",
        figure(&e.energy_days, |d| duration_text(*d))
    );
    out += &format!(
        "  storage: {}{}\n",
        figure(&e.storage_days, |d| duration_text(*d)),
        e.storage_limit
            .as_ref()
            .map(|l| format!(", {l}"))
            .unwrap_or_default()
    );
    out += &format!("  {}\n", e.verdict_text().0);
    for note in &e.notes {
        out += &format!("  {note}\n");
    }
    out
}

/// A figure as `{low, value, high}`, or `{withheld: reason}`.
fn spread_json(r: &Result<Spread, Withheld>) -> Value {
    match r {
        Ok(s) => json!({ "low": s.low, "value": s.value, "high": s.high }),
        Err(why) => json!({ "withheld": why.reason }),
    }
}

/// The report as JSON:
///
/// ```jsonc
/// { "target": "PresTag", "tag_type": "PRESTAG",
///   "measured_firmware": "fw-v0.8", "supply_v": 2.5,
///   "cell": { "id": "MS621FE", "name": "...", "capacity_mah": 5.5 },
///   "activity_percent": null,            // or 0, 10, 15, 20
///   "running_ua": { "low": 0.366, "value": 0.366, "high": 0.412 },
///   "energy_days": { ... }, "storage_days": { ... },  // or { "withheld": "..." }
///   "storage_limit": "external flash",
///   "binding": "energy",                 // "storage", or null
///   "verdict": "No end is scheduled: ...",
///   "warning": null,                     // the start warning, if any
///   "notes": [] }
/// ```
///
/// `low` is the worst end: the smallest current, the fewest days.
pub fn report_json(target: &Target, e: &Estimate) -> Value {
    let (firmware, supply) = match &target.data {
        Data::Model(m) => (json!(m.measured_firmware), json!(m.supply_v)),
        Data::NoData(_) => (Value::Null, Value::Null),
    };
    json!({
        "target": e.target,
        "tag_type": target.tag_type.map(|t| t.as_str_name()),
        "measured_firmware": firmware,
        "supply_v": supply,
        "cell": { "id": e.cell.id, "name": e.cell.name, "capacity_mah": e.cell.capacity_mah },
        "activity_percent": e.activity.map(|a| a.percent()),
        "running_ua": spread_json(&e.running_ua),
        "energy_days": spread_json(&e.energy_days),
        "storage_days": spread_json(&e.storage_days),
        "storage_limit": e.storage_limit,
        "binding": e.binding.map(|b| match b {
            Budget::Energy => "energy",
            Budget::Storage => "storage",
        }),
        "verdict": e.verdict_text().0,
        "warning": e.start_warning(),
        "notes": e.notes,
    })
}
