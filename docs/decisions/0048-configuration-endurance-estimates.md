---
type: decision
status: accepted
summary: Run time is estimated on the host from one endurance file per firmware target, beside the firmware, evaluated by a fixed set of laws in tagcore::endurance; it is shown in Tag Monitor, tag-start, tag-endurance and the manual, warns at Start but never refuses, uses nominal capacity as an upper bound, takes storage from the attached tag's identity record, and is kept current by load-time validation, the release check deriving its bounds from it, and a manual-table test.
---

# 0048. Run time is estimated from per-target endurance files

Date: 2026-12-06

## Context

Several configuration options trade run time for data, and the form did not
show what they cost:

- IMUTag's IMU rate sets a run measured in hours, bound by the battery at
  100-200 Hz and by storage above that.
- PresTag's period and `lps27.low_noise` decide whether a five-month
  deployment needs the 11 mAh cell.
- UIUCTag's one-minute records fill the flash in 364 days, before the 11 mAh
  cell is empty ([decision 0044](0044-uiuctag-minute-records.md)).
- BitTag's current follows the animal's activity, which the user can only
  guess.

Every figure had been measured, but it sat in a results log that a field user
would not read. The release check also kept its own hand-entered current
bounds per target (`run_max_ua`), a second copy of each figure that had
already needed two hand corrections (UIUCTag 0.85 → 0.9 µA, IMUTag
760 → 665 µA).

The plan was the
[endurance estimates proposal](../shared/design/proposals/configuration-endurance-estimates.md),
reviewed by the user on 2026-12-06 and built in five phases the same day. The
design as built is [Run-Time Estimates](../shared/design/run-time-estimates.md).

## Decision

- **One endurance file per firmware target, beside the firmware**
  (`embedded/tags/<target>/endurance.toml`), and one list of cells
  (`embedded/tags/common/cells.toml`). The power model is per target, not
  per tag type: IMUTagNand and IMUTagNandBmp581 share a type. Every built
  target has a file. A target with no measurements has a `no_data` reason,
  which the tools show. There are no family files until two qualified
  targets share figures.
- **A fixed set of laws, not an expression language.** The running current
  is a sum of `constant`, `per_record`, `table` and `activity` terms, in
  `tagcore::endurance`. A law can refuse to extrapolate and can say what it
  assumes, and a new law is a reviewed code change with a test.
- **The calculation lives in tagcore-rs**, the lowest layer with all the
  inputs. The files are embedded at build time, so a tool's figures match its
  source. Tag Monitor, `tag-start`, a new `tag-endurance` and the release check
  all call it.
- **Figures are ranges**, worst board to best, to two significant digits.
- **Nominal capacity, no derating, shown as an upper bound** "subject to the
  charging protocol and other factors" (user, 2026-12-06). A derating factor
  would look like knowledge the model does not have. There is no cold
  derating: the tags ride against the bird's body. The manual's tables carry
  no derated column (user, 2026-12-06).
- **Activity is a user assumption**: 10%, 15% or 20% of the time active,
  defaulting to 20% (user, 2026-12-06).
- **The cell is an assembly choice, not a `Config` field.** The user picks it
  on the form, starting from the target's default. Tag Monitor remembers the
  choice for the session only (user, 2026-12-06).
- **The Endurance start check warns, with the option to cancel, and never
  refuses** (user, 2026-12-06). It fires only when the schedule has an end
  that the binding budget's low end falls before. `tag-start
  --require-endurance` makes it a refusal, for scripted stations.
- **Tag Monitor's summary is not a form panel.** It reads the collected
  `Config` and writes nothing, so decision 0032's probe and goldens do not see
  it.
- **Every Config path must be accounted for.** A model's `[effects]` entry for
  each leaf path is checked when the file loads, so adding an option forces a
  decision about run time at the time of the change.
- **The release check derives its run bound from the model**: the high end of
  `tag-endurance --activity still` times a per-profile margin (1.15; 1.10 for
  UIUCTag). The derived bounds matched the hand-kept ones: PresTag 0.473 µA
  (was 0.47), BitTag 0.590 (0.584), UIUCTag 0.906 (0.9), IMUTag 665.4 (665).
  A target with no model must be given `--run-max-ua`, not a borrowed bound.
- **The manual's tables are committed and tested, not generated at docs
  build time.** The published manual builds with mkdocs alone, without Rust.
  `manual_tables_are_current` fails when a table and the files disagree, which
  is what generating at build time was for.
- **Storage comes from the attached tag when it can.** The firmware's identity
  record already reports the data layout version, page geometry, data-header
  region and external flash size. The host reads it over the debug link
  without halting the core, so this needed no proto change, firmware change or
  release. The layout version is checked against the file's, and storage is
  withheld on a mismatch.

## Alternatives considered

- **The firmware reports its own figures.** Rejected for energy: a tag cannot
  measure its own charge per sample, and the L432 targets have no flash to
  spare for tables. Adopted for storage, through the identity record that
  already existed, rather than new proto fields.
- **Hard-coding the figures in Tag Monitor.** This would put the data in the
  wrong layer. `tag-start` and the bench scripts could not use it, and no test
  would tie it to the firmware.
- **A results database queried at run time.** Tag Monitor is used in the field
  with no network, and the figures must match the installed build.
- **A per-control cost annotation.** Costs interact. PresTag's period matters
  on the 5.5 mAh cell and barely on the 11 mAh, so a tooltip on one control
  would be wrong as often as right.
- **Battery capacity as a `Config` field.** The firmware does not use it, and
  it would bring a proto change, every nanopb output and the probe goldens into
  the path of a display feature.
- **Files beside `default-config.json` in `embedded/proto-c/`.** Those
  directories are per tag type, and the model is per target.
- **Refusing to start when the run ends early.** Rejected by the user. Short
  deliberate runs are legitimate, and the check sits alongside the other
  warning-only checks.
- **A Start warning for open-ended schedules.** Rejected: it would fire on
  nearly every start and teach users to click through it.
- **The release check reading the model through tagcore-py.** Replaced by the
  shipped `tag-endurance --json`. The release check already runs the released
  tools from `--bin-dir`, so the model it qualifies against is the one the
  release ships, and tagcore-py is built separately.
- **A "measured on older firmware" label and a "−140 days" change flash.**
  Firmware strings do not order reliably, so the summary names the measured
  firmware instead. The change flash was not built.

## Evidence

- The first models come from these results:
  - PresTag's Baseline fit, 0.366-0.412 µA at 60 s, 560-630 days on 5.5 mAh
    ([PresTag results](../../embedded/tags/families/PresTag/design/power-results.md));
  - BitTag's activity stand, about 1.3 µC per bout at an 8-sample inactivity
    count and 3.2 µC at 1, from 0.616-0.628 µA measured at 20% active
    ([stand results](../bench/activity-stand-results.md), section 5.9);
  - UIUCTag's one-minute records
    ([UIUCTag results](../../embedded/tags/UIUCTag/design/power-results.md));
  - IMUTag's per-rate currents
    ([IMUTag power](../../embedded/tags/families/IMUTag/design/power.md)).
- Building the release check found that **phase 1's PresTag file used the
  withdrawn 2026-09 figures**. The 0.2842 µA rest and 0.3769 µA hibernation
  had been withdrawn by the results' Baseline section. The file was corrected
  before any release used it. The second copy of each figure in the release
  check had kept this hidden.
- The derived release bounds agree with the hand-kept ones to within 1%
  (above). IMUTagNand had been matched to the IMUTag profile by prefix and
  bounded with another board's 665 µA. It now has no bound until it is
  measured.
- On the four qualified targets' 2026-12 builds, the identity records give
  14,168 (BitTag), 17,476 (PresTag), 16,384 (UIUCTag) and 131,072 (IMUTag)
  pages, matching every endurance file. The live read was checked on
  hardware in Tag Monitor on 2026-12-06.

## Consequences

- A change that alters a modelled figure updates the endurance file in the
  same commit:
  - an option change, or the tests fail;
  - a power change, or the next release check fails;
  - a layout change, or storage is withheld.
- [Power testing](../bench/power-testing.md),
  [adding a tag type](../../host/applications/tagmonitor-rs/design/adding-a-tag-type.md),
  the [release procedure](../release/release-procedure.md) and the
  [activity stand procedure](../bench/activity-stand.md) each carry the step
  that applies to them.
- `tag_release_check.py` no longer holds current bounds. A profiled target
  with no model needs `--run-max-ua`.
- Only PresTag, BitTag, UIUCTag and IMUTagNandBmp581 have models. Other
  targets show "No endurance data" until they are qualified.
- The 10% and 15% activity levels rest on an assumption: the bout rate is
  scaled with the active fraction, and the bout lengths are unchanged. The
  stand's remaining runs, at 25 and 255 samples, are open in the root
  `TODO.md`.
- `tag-endurance` ships in the host package.
