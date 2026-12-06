---
type: proposal
status: historical
summary: "Implemented 2026-12-06, with the differences recorded in decision 0048 and the design in run-time-estimates.md -- show users how long a configuration will run before it is started: per-target endurance files beside the firmware, a closed set of model kinds in tagcore-rs, a live estimate in Tag Monitor and a Start check, held in step with the firmware by a coverage test and by the release check deriving its bounds from the same file."
---

# Configuration endurance estimates

> **Historical.** Built in five phases on 2026-12-06. The system as shipped
> is described in [Run-Time Estimates](../run-time-estimates.md), and the
> decision, with what changed from this plan, in
> [decision 0048](../../../decisions/0048-configuration-endurance-estimates.md).
> The figures below include withdrawn PresTag data; do not quote them.

**Proposal.** Tag Monitor should tell a user, while they edit a
configuration and again when they press Start, how long the tag will run on
that configuration. It should say whether the battery or the storage runs out
first, and whether that is before the end of the schedule. The figures come
from one **endurance file** per firmware target, kept beside the firmware in
`embedded/tags/`. The file gives the target's measured parameters, each with a
link to the results entry it came from. A small model in **tagcore-rs**
evaluates the file against a `Config`. There is a fixed set of model kinds, and
no expression language. Two mechanisms keep the files current:

- a **coverage test** fails when a configuration field is added and no one has
  said whether it affects endurance;
- the **release check** takes its current bounds from the same file, so a
  qualification that disagrees with the model fails.

## The problem

Several options now trade run time for data, and the cost is not visible on the
form:

| Tag | Choice | What it costs | Source |
| --- | --- | --- | --- |
| IMUTag | IMU rate | Run time is in **hours**: battery-bound at 100-200 Hz, storage-bound above | [IMUTag power](../../../../embedded/tags/families/IMUTag/design/power.md) |
| PresTag | `lps27.low_noise` at a 20 s period | 158 days on 5.5 mAh, against 219 for low-power. A five-month run needs the 11 mAh cell | [PresTag results](../../../../embedded/tags/families/PresTag/design/power-results.md) |
| PresTag | period | At 60 s, low power: the battery binds on 5.5 mAh at 426 days; on 11 mAh the flash binds at 728 days, before the cell's 851 | same |
| UIUCTag | one-minute records | Flash ends a run at **364 days**, before the 11 mAh cell (about 490 days) | [UIUCTag results](../../../../embedded/tags/UIUCTag/design/power-results.md), [decision 0044](../../../decisions/0044-uiuctag-minute-records.md) |
| BitTag | activity threshold and log format | Current scales with the animal's activity, which the user can only guess | [BitTag results](../../../../embedded/tags/BitTag/design/power-results.md) |

Each figure is already measured and written down, but in a results log that a
field user will not read. None of it is joined to the control that changes it.

## What is estimated

For a given `Config`, the estimate gives:

- **Energy days.** The cell's nominal capacity divided by the average current.
  This is an **upper bound**, and the form says so: what a cell actually
  delivers depends on its charging protocol, age, pulse load and other factors
  the model does not know. The schedule's segments are counted at their own currents: idle before the start,
  running in the active interval, and the hibernation rows.
- **Storage days.** The time to fill each storage limit at the configured
  record rate. The limits are external flash, internal checkpoints and anything
  else the target declares. Only time spent collecting counts.
- **The binding constraint** (the smaller of the two), and the **scheduled
  span** from start to `active_interval.end_epoch`.
- **A verdict.** One of:
  - *outlasts the schedule*;
  - *ends N days before the schedule ends*;
  - *open-ended*, when the schedule has no end. Then the binding time is the
    answer.

Figures are **ranges, not points**. The low end uses the worse board on
record, the higher resting current; the high end the better. Both use the
nominal capacity, so the whole energy range is an upper bound. No derating is
applied, because a derating factor would look like knowledge the model does not
have; the upper-bound note says the same thing honestly. Days are shown to two significant figures. A range
answers the user's real question, whether this is enough, without the false
precision that 0.4517 µA would suggest.

## First figures

These are the figures the first endurance files would give, from data already
measured. Energy days use nominal capacity and are upper bounds.

**PresTag**, from the family fit (`I_rest` 0.2842 µA, `Q_cycle` 15.26 µC,
[results, 2026-09-09](../../../../embedded/tags/families/PresTag/design/power-results.md)).
The flash holds 1,048,560 samples.

| Setting | `I_avg` | 5.5 mAh | 11 mAh | Flash | Ends on 5.5 mAh | Ends on 11 mAh |
| --- | --- | --- | --- | --- | --- | --- |
| 60 s, low power | 0.539 µA (0.5406 measured) | 426 d | 851 d | 728 d | **426 d**, battery | **728 d**, flash |
| 20 s, low power | 1.054 µA | 217 d | 435 d | 243 d | **217 d**, battery | **243 d**, flash |
| 20 s, low noise | 1.474 µA | 155 d | 311 d | 243 d | **155 d**, battery | **243 d**, flash |

*These PresTag figures use the 2026-09 fit, which the results' Baseline
section withdraws. The shipped file uses the Baseline: 0.366-0.412 µA at
60 s, 560-630 days on 5.5 mAh. See "Built in phase 3".*

**BitTag**, from the activity test stand
([results](../../../bench/activity-stand-results.md), section 5.9), one tag at
2.5 V on fw-v0.6. A still tag draws 0.511 µA, 448 days
on 5.5 mAh. Each bout of activity wakes the tag and costs a fixed charge:
about **1.3 µC per bout** with an inactivity count of 8 samples (about 1.3 s),
and about **3.2 µC** with 1 sample, because a short count breaks a bout into
many wakes. The cost follows the number of bouts, not the time spent active.

The stand's workload was 20% active, with Pareto-distributed bout lengths. It
measured 0.616-0.628 µA at 8 samples and 0.776-0.811 µA at 1 sample. For 10%
and 15%, the bout rate is scaled in proportion to the active fraction, with the
bout lengths unchanged. That is an assumption, not a measurement.

| Active | 8 samples: `I_avg` | 8 samples: 5.5 mAh | 1 sample: `I_avg` | 1 sample: 5.5 mAh |
| --- | --- | --- | --- | --- |
| 10% | 0.564-0.570 µA | 402-407 d | 0.644-0.661 µA | 347-356 d |
| 15% | 0.590-0.599 µA | 383-388 d | 0.710-0.736 µA | 311-323 d |
| 20% (measured) | 0.616-0.628 µA | 365-372 d | 0.776-0.811 µA | 283-295 d |

Since the inactivity count changes the cost of a bout, `adxl362.inactive_sec`
is an energy effect in BitTag's file. The file needs a cost per bout for each
inactivity count it supports. Only 1 and 8 samples are measured; the stand's
remaining runs at 25 and 255 samples would fill in the rest. Until then, the
estimate interpolates between measured counts and says so beyond them. On
BitTag LE and UIUCTag, `inactive_sec` carries a sample count, not seconds
(`bt_config.c`, `UIUCTag/src/config.c`). Both tags' default configurations
now set 8 samples (2026-12-06; before, BitTag LE shipped 3 and UIUCTag 10), so
the configuration most users start from is a measured one.

## Where the data lives

**One endurance file per firmware target, next to the firmware:**

```
embedded/tags/families/PresTag/endurance.toml    family default
embedded/tags/PresTag/endurance.toml             optional target override
embedded/tags/UIUCTag/endurance.toml
embedded/tags/IMUTagNandBmp581/endurance.toml
```

The rules are those of the firmware tree. A target's own file replaces the
family's, as a target-local `src/<name>.c` does
([tags README](../../../../embedded/tags/README.md)). A file lives with the code
whose behaviour it describes. Power changes are made in the target and family
directories, and the bench results for them are logged there, so the change,
its measurement and its model can share one commit.

It is not in `embedded/proto-c/` beside `default-config.json`, though that is
the obvious precedent. The proto-c directories are per **tag type**, and the
power model is per **target**: IMUTagNand and IMUTagNandBmp581 share a type and
differ by a pressure sensor. CompassTag has three targets.

**Battery cells are listed once.** Several targets share a cell, so every
cell is defined in one file, `embedded/tags/common/cells.toml`: its name,
chemistry, nominal capacity and the part or datasheet the capacity comes from.
Each endurance file names the cells its board accepts and which is the default.
The cells are a hardware fact, but the list lives in this repository so that
the software build does not depend on the hardware repository.

The board is assembled with one of its cells. That is an assembly choice, not
a configuration, so it is **not** a `Config` field. The user picks the cell on
the form, starting from the target's default, and Tag Monitor remembers the
choice for the rest of the session. It is not saved between sessions. The form
says plainly which cell is assumed.

## What form it takes

The file is TOML, so it can carry comments and stay readable in a diff. It
holds **parameters for a fixed set of model kinds**, all implemented in
tagcore-rs. Every parameter carries its provenance. A sketch for PresTag:

```toml
schema = 1
target = "PresTag"
data_layout_version = 1          # TAG_IDENTITY_DATA_LAYOUT_VERSION it describes
measured_firmware = "fw-v0.8"    # newest firmware the numbers were taken on
supply_v = 2.5

cells = ["5.5 mAh", "11 mAh"]    # names from embedded/tags/common/cells.toml
default_cell = "5.5 mAh"

[energy]
kind = "periodic"                # I = rest + charge_per_record / period
period = "period"                # Config path giving the period, s
rest_ua = { value = 0.2842, low = 0.12, high = 0.2842,
            source = "families/PresTag/design/power-results.md#2026-0908-09--campaign-summary" }
charge_per_record_uc = { value = 15.26, source = "...#campaign-summary" }
valid_period_s = [10, 3600]      # the Shutdown regime the fit holds for

[[energy.adjust]]                # an option that adds charge per record
when = "lps27.low_noise"
charge_per_record_uc = { value = 8.4, source = "...#2026-11-09" }  # 23.8 - 15.4 uC

[storage]
records_per_period = 1
[[storage.limit]]
name = "external flash"
records = 1_048_560
source = "...#memory"

[hibernate]
current_ua = { value = 0.30, source = "..." }

[effects]                        # every Config path the tag has: what it does here
period = "energy, storage"
"lps27.low_noise" = "energy"
"lps27.high_resolution" = "none: measured no difference, ...#2026-11-..."
active_interval = "schedule"
hibernate = "schedule"
```

The model kinds cover the tags in this tree today:

| Kind | Law | Tags |
| --- | --- | --- |
| `periodic` | `rest + Q_record / period`, plus adjustments per option | PresTag, BitPresTag, UIUCTag (period fixed at 60 s) |
| `rate_table` | Current looked up by an enum or numeric field, interpolated between measured points, refusing to extrapolate | IMUTag (IMU rate × BMP581 mode) |
| `activity` | Floor plus `Q_bout × bouts/s`. The user picks an activity level, 10%, 15% or 20% of the time active; the file gives the bout rate for each and its basis. 20% is the default | BitTag, BitTagNG, and UIUCTag's activity term |

A target can combine kinds. UIUCTag is `periodic` plus an `activity` term.
Storage is `records/s × bytes`, with any fixed cost per block, against each
declared limit. When a tag is attached, the external-flash limit is taken from
the flash size the tag reports (`TagInfo.extflashsz`), not from the file.

**Why not an expression language?** Formulas in data look flexible. In practice
they cannot be type-checked against the configuration shape. They also cannot
say what they assume, and they cannot refuse to extrapolate. Every tag here
fits one of three laws. A fourth law, when one is needed, is a small reviewed
change to tagcore-rs, with a unit test.

## Who computes it

A new module, **`tagcore::endurance`**, does the calculation, because the
calculation is shared behaviour and belongs in the lowest layer that has all
the inputs:

- tagcore-rs's `build.rs` already embeds every `default-config.json`, and it
  embeds every endurance file the same way, so the installed tools always
  agree with the source they were built from. A file is parsed and validated
  against the `Config` descriptor and the tag type's `ConfigShape` when the
  table is first loaded, and the unit tests fail on any file that does not
  load: an unknown path, an unknown kind or a misspelt key is caught by
  `cargo test`, not by the build (see "Built in phase 1").
- It is a pure function, `estimate(config, target, cell, assumptions, now) ->
  Estimate`. It has no I/O and no UI. `Estimate` holds the ranges, the binding
  constraint, the verdict, the assumptions used, and a confidence (below).
- The model has three consumers. Tag Monitor uses it. **`tag-start`** prints
  the one-line verdict. **tagcore-py** exposes it to the bench scripts, and the
  release check uses it from there.

## How Tag Monitor picks the right file

| Situation | File used | Confidence shown |
| --- | --- | --- |
| Tag attached, its `source_path` names a target with a file, and the data layout version matches | that target's | *measured*, or *measured on older firmware* when the tag's firmware is newer than `measured_firmware` |
| Tag attached, layout version differs | energy only; storage withheld | *storage unknown for this firmware* |
| No tag (New, Open) | the type's default target, marked `default_for_type = true` | *typical for PresTag*, with the target named |
| No file for the target or type | none | **"No endurance data for BitTagNG"**, shown, not hidden |

A missing estimate must say that it is missing. If a tag with no data simply
shows no panel, a user cannot tell it apart from a tag where nothing matters.

## When Tag Monitor shows it

1. **A summary on the Configuration tab**, recomputed after every edit. It has
   one line per budget, the binding one marked, and the verdict against the
   schedule. When an edit moves the binding figure by more than about 10%, the
   line shows the change for a few seconds, for example "−140 days". That ties
   the effect to the control that caused it. It also shows the cell assumed,
   and the activity assumption where there is one, both editable in place.
   Its details link to the results entries. The summary is **not one of
   `ConfigForm`'s panels**: it reads the `Config` that `collect()` produces and
   writes nothing. The configuration probe and its goldens are therefore
   untouched. That keeps decision 0032's equivalence gate meaningful.
2. **A fourth Start check**, `Endurance`. It fails when the schedule has an end
   and the low end of the binding range falls before it. It warns and lets the
   user continue or cancel, and never refuses, as the clock, self-test and
   approval checks do
   ([`startchecks.rs`](../../../../host/applications/tagmonitor-rs/core/src/model/startchecks.rs)).
   For example: "Storage fills after about 360 days. The schedule runs 400
   days." Nothing fires for an open-ended schedule. The summary has already
   given the figure, and a warning on every start would teach users to click
   through it.
3. **`tag-start`** prints the same verdict, and `--require-endurance` makes the
   warning an error for scripted programming stations.
4. **The user manual**. The "Settings by tag type" section of
   `host/docs/src/apps/tagmonitor.md` gets a table per tag type, **generated**
   from the endurance files at docs build time. It shows days at representative
   settings. The manual then cannot drift from the app.

## How it stays in step

Hoping the files are kept current is not a plan. Four mechanisms each catch a
different way they could go stale:

1. **Coverage test.** It sits beside `cargo test --test panels`. It fails when
   a path in a target's `ConfigShape` has no `[effects]` entry, or when an
   entry names a path the tag lacks. Adding a configuration option therefore
   forces a decision, at the time of the change, about whether the option
   affects run time. "none" is an acceptable answer, but it must be written,
   with its evidence.
2. **The release check reads the model.** `tag_release_check.py` keeps
   hand-entered `run_max_ua` bounds in `PROFILES`. Those bounds would instead
   be the model's prediction for the qualification configuration, times the
   existing 1.10-1.15 margin. A qualification that measures outside the
   model's range then **fails**, and the fix is to update the endurance file
   from that run's results entry. It also removes a second hand-kept copy of
   each target's current. The UIUCTag 0.85 → 0.9 µA bound and the IMUTag
   760 → 665 µA rebase were made by hand, and under this change they would
   have been made by editing the endurance file.
3. **The data layout version is a hard key.** A firmware change that alters the
   record format already bumps `TAG_IDENTITY_DATA_LAYOUT_VERSION`. The storage
   model then refuses to estimate until the file's `data_layout_version`
   matches. An energy change has no such marker. Mechanism 2 covers it, and
   `measured_firmware` makes the age of the numbers visible.
4. **Procedures.** Three procedures gain a step:
   - [adding a tag type](../../../../host/applications/tagmonitor-rs/design/adding-a-tag-type.md)
     gets one: write the endurance file, or record that the type has no data
     yet;
   - the [release procedure](../../../release/release-procedure.md) gets
     another: confirm `measured_firmware`;
   - [power testing](../../../bench/power-testing.md) notes that a results
     entry which changes a modelled figure updates the endurance file in the
     same commit.

### Who updates the data

The endurance file is updated by **the task that makes its figures wrong**, in
the same commit as that change. No separate maintenance task exists, because
one would always run after the damage. Each trigger has a mechanism that names
the task responsible:

| What changes | Responsible task | What makes it happen |
| --- | --- | --- |
| A new or changed configuration option | The change that adds the option | The coverage test fails until the option has an `[effects]` entry |
| Firmware that changes power: boot cleanup, state machine, `pwr*.c`, `godown()`, sensor setup | The firmware change, which already must measure with `tag_lifecycle_check.py` (AGENTS.md) | Its results entry changes a modelled figure, so the endurance file changes with it; the release check enforces it later if missed |
| A storage layout change | The change that bumps `TAG_IDENTITY_DATA_LAYOUT_VERSION` | Storage estimates are withheld until `data_layout_version` matches |
| A firmware release | Release qualification (`tag_release_check.py`) | Its bounds come from the model, so a disagreeing measurement fails the release. When it passes, it prints the new `measured_firmware` and any figures that moved, as a ready-made edit to the endurance file |
| A new target or board | Bring-up of that target | The adding-a-tag-type checklist, and the "No endurance data" message in Tag Monitor until it is done |
| A new cell | The board change that adopts it | An endurance file naming a cell missing from `cells.toml` fails the build |
| A new activity test stand result | The trial's results entry ([activity stand procedure](../../../bench/activity-stand.md), "Afterwards") | The procedure's last step; the stand's results, tools and procedure are in this repository |

The last row has no mechanical check, only a procedure step. Activity costs
come from the [activity test stand](../../../bench/activity-stand.md), whose
procedure, tools and results moved into this repository on 2026-12-06 so that
the result and the endurance file can change in one commit. Phase 1 also adds
the stand's remaining runs (25 and 255 samples) to the root `TODO.md`, each
noting the endurance file it updates.

**One fact, one home.** The results logs stay the record of every measurement.
The endurance file holds only the figures currently in force, each linked to
its entry. A file that has not been updated still links to the entry its
figure came from, so the age of each figure stays visible.

## Alternatives considered

- **The firmware reports its own figures.** This was rejected for energy: a
  tag cannot measure its own charge per sample, and the L432 targets have no
  flash to spare for tables. It remains attractive for storage. If the tag
  reported bytes per record and its usable record capacity, that would end any
  layout mismatch, and the [tag-reported presence proposal](tag-reported-config-presence.md)
  already opens the proto for such fields. The idea is noted as a later step,
  not a precondition.
- **Hard-coding the figures in Tag Monitor.** The data would sit in the wrong
  layer, `tag-start` and the bench scripts could not use it, and no test would
  tie it to the firmware.
- **A results database queried at run time.** This was rejected because Tag
  Monitor is used in the field with no network, and the figure has to match
  the installed build.
- **Annotating each control with its cost.** Costs interact. PresTag's period
  matters on 5.5 mAh and barely on 11 mAh. A per-control tooltip would
  therefore be wrong as often as right. The summary with a change indicator
  gives the same link to the control without that problem.
- **Battery capacity as a `Config` field.** The firmware does not use it, and
  adding it would put a proto change, every nanopb output and the probe goldens
  in the path of a display feature.

## Settled in review (2026-12-06)

- **Activity assumption.** Three levels: 10%, 15% and 20% of the time active.
  Each target's file gives the bout rate for each level and its basis.
- **Start check.** It warns and lets the user continue or cancel. It never
  refuses.
- **Temperature.** No cold derating. The tags ride against the bird's body and
  are kept relatively warm.
- **Capacity.** Nominal capacity, with no derating, shown as an upper bound
  subject to the charging protocol and other factors.
- **Cell selection.** Remembered for the session only.
- **Cell definitions.** One list, `embedded/tags/common/cells.toml`, named
  from each endurance file.

## Phases

1. `tagcore::endurance` with the three kinds. Endurance files for PresTag,
   UIUCTag, BitTag and IMUTagNandBmp581, the four qualified targets. The
   coverage test, with the other targets marked as having no data. **Built
   2026-12-06**; see below.
2. Tag Monitor's summary and the Start check. The `tag-start` verdict.
   **Built 2026-12-06**; see below.
3. `tag_release_check.py` derives its bounds from the files.
   **Built 2026-12-06**; see below.
4. Generated manual tables. Files for the remaining targets as they are
   qualified. **Tables built 2026-12-06**; see below.
5. Optionally, tag-reported storage geometry. **Built 2026-12-06**, with no
   firmware change; see below.

When built, this becomes a design document beside the configuration model and
a decision record.

### Built in phase 1

`host/libraries/tagcore-rs/src/endurance.rs`, the shared
`embedded/tags/common/cells.toml`, and an `endurance.toml` in every target
directory the firmware build adds. It differs from the sketches above in five
ways:

- **Every target has a file, and there are no family files.** A target with
  no model has a `no_data` reason, which Tag Monitor will show. The coverage
  test reads `embedded/tags/CMakeLists.txt` and fails for any built target
  without a file, and for any tag type with a default configuration but no
  `default_for_type` target. Family files that targets inherit are deferred
  until two qualified targets share figures.
- **Validation happens at load, not at build time.** The loader refuses a
  file that misspells a key, names a path the tag lacks, leaves a leaf
  Config path out of `[effects]`, or reads a path in a law that its
  `[effects]` entry does not tie to that budget. The unit tests require every
  file to load, so a file out of step fails `cargo test -p tagcore`.
- **The file's form.** The running current is a list of `[[energy]]` terms
  (`constant`, `per_record`, `table`, `activity`) that are summed, so the
  three model kinds combine, as UIUCTag's do. `[idle]` and `[hibernate]` give
  the currents outside collection. A target with no hibernation figure is
  charged its running current while hibernating, and the estimate says so.
  Cells are named by id (`MS621FE`), and `[effects]` values are
  `"energy, storage"`, `"schedule"`, or `"none: <reason>"` and
  `"unmodelled: <reason>"`. `embedded/tags/PresTag/endurance.toml` is the
  worked example.
- **Days are counted from the start of collection to the end of the
  budget**, ignoring the scheduled end. The verdict compares the low end with
  the schedule. When one budget is withheld and the known one outlasts the
  schedule, the verdict is *unknown*, not *outlasts*.
- **PresTag's 20 s low-noise current is 1.467 µA, not 1.474.** The model adds
  the 8.4 µC low-noise increment to the family fit's 15.26 µC; the table
  above used the 15.4 µC measured on the other board.

### Built in phase 2

Tag Monitor's **Run Time** summary sits above the panels
(`core/src/model/endurance.rs`, drawn by `ui/app.js`); the UI contract gives
its shape and the `set_endurance` command. The Endurance start check joins
the clock, self-test and approval checks, and `tag-start` prints the same
estimate and verdict, with `--cell`, `--activity` and `--require-endurance`.
The sentences live in `tagcore::endurance` (`Estimate::verdict_text`,
`Estimate::start_warning`), so the two tools word them alike. It differs from
the plan above in four ways:

- **The data layout version is not checked yet.** `TagInfo` does not carry
  `TAG_IDENTITY_DATA_LAYOUT_VERSION`. (Phase 5 checks it from the identity
  record instead, with no protocol change.)
- **No "measured on older firmware" comparison.** Firmware strings are not
  ordered reliably, so the footnote always names the firmware the figures
  were measured on, and the reader compares.
- **No change flash.** The "−140 days" note after an edit is not built. The
  figures update on every edit.
- **Budgets share a unit.** Both lines are in hours when either is under two
  days, so IMUTag's 27 h battery and 55 h storage compare at a glance.

### Built in phase 3

`tag_release_check.py` keeps a margin per profile (`run_margin`: 1.15, and
1.10 for UIUCTag) in place of a bound. Unless `--run-max-ua` is given, it
runs `tag-endurance --activity still --json` on the run configuration and
sets the bound to the high end of the running current times the margin. It
prints how the bound was derived and records it in the results under
`run_max_ua_from`. The derived bounds match the hand-kept ones: PresTag
0.473 µA (was 0.47), BitTag 0.590 (0.584), UIUCTag 0.906 (0.9), IMUTag 665.4
(665). It differs from the plan in two ways:

- **The check reads the model through a shipped tool, not tagcore-py.**
  `tag-endurance` is a new command-line tool in the host package. It prints
  a configuration file's estimate as text, or as JSON for scripts. The
  release check already runs the released tools from `--bin-dir`, so the
  model it qualifies against is the one the release ships. tagcore-py is
  built separately with maturin, and only one script would have used it.
  Field users get the estimate without Tag Monitor.
- **A profiled target with no model stops.** IMUTagNand matched the IMUTag
  profile by prefix and was bounded at 665 µA, a figure measured on another
  board. Its file has no data, so the check now asks for `--run-max-ua`
  instead of borrowing a bound.

Building it found that **phase 1's PresTag file used withdrawn figures**:
the 2026-09 rows (idle 0.2810 µA, rest 0.2842 µA, hibernation 0.3769 µA), which the results'
Baseline section says not to compare against. The file now uses the
Baseline: idle 0.1108-0.1341 µA, a rest of 0.1122 µA (0.1549 on the higher
board) and 15.23-15.4 µC per sample, with no hibernation figure. At 60 s
that is 0.366-0.412 µA, the two boards' measured 0.3665 and 0.4087, and
560-630 days on 5.5 mAh rather than 420-630. The "First figures" table above
and the problem statement's 426 days predate the correction.

### Built in phase 4

Each model's `endurance.toml` lists representative settings as
`[[manual]]` rows: a label, the Config paths that differ from the tag type's
default configuration (`set`), and an activity level where the model has
one. The loader checks each path against `[effects]` and each value against
the field's type. `Target::manual_table` renders the rows as a Markdown
table: the current while logging, the battery on each cell the board takes,
and the storage, all in days or all in hours, with the firmware and supply
the figures were measured on. The Tag Monitor manual's sections for BitTag,
UIUCTag, PresTag and IMUTag carry the tables between `endurance-table`
markers. It differs from the plan in two ways:

- **The tables are committed, and a test keeps them current, rather than
  being generated at docs build time.** The published manual is built with
  mkdocs alone, with no Rust toolchain. `manual_tables_are_current` in
  `cargo test -p tagcore` regenerates every marked region and fails when the
  page differs, or when a model with rows has no marker.
  `ENDURANCE_MANUAL_BLESS=1` writes the page. A change to a figure therefore
  cannot reach main without the manual following it, which is what
  generating at build time was for.
- **The PresTag low-noise warning lost its hand-kept table.** It gave
  battery life at 20 s nominal and with a 25% allowance for cell losses,
  from the withdrawn 2026-09 figures. The generated table gives nominal
  figures only, as Tag Monitor does, and the warning now tells the reader to
  allow for cell losses. Its advice that a five-month low-noise deployment at
  20 s needs the 11 mAh cell rested on that allowance; on the corrected
  figures the 5.5 mAh cell lasts 170-180 days nominal, so the advice became
  general.

Files for the remaining targets wait for their qualification; until then
they keep their `no_data` reasons.

### Built in phase 5

The tag already reports its storage geometry. Every firmware built since
identity records were introduced carries a `TagIdentityDataFormat` entry in
its identity record (`embedded/tags/common/core/inc/tag_identity.h`). The
entry gives the data layout version, the mapping from headers to data, and
the bytes and samples per page. The record also holds the data headers'
region and the external flash size. The host reads the record from internal
flash when it attaches. The read goes over the debug link between RPCs
(`Tag::read_identity_record`), without halting the core, so it needs no
proto or firmware change and no new firmware release.

`IdentityRecord::storage_pages` turns the record into the number of pages
the data log can fill:

- with no external data (BitTag), the headers that fit before the
  persistent region's end, each one record;
- with a header per page (PresTag, UIUCTag), the fewer of those headers and
  the external flash's pages;
- with checkpoints (IMUTag), the external flash's pages.

On the four qualified targets' 2026-12 builds this gives 14,168, 17,476,
16,384 and 131,072 pages, which matches every endurance file. Each
`[[storage.limit]]` now states its `records_per_page`. With a tag attached,
a limit holds the tag's pages times that figure, and the estimate notes any
difference from the file. The loader refuses limits that count different
numbers of pages. `TagStorage` replaces phase 2's unused
`tag_layout_version`. Tag Monitor and `tag-start` fill it from the attached
tag, so **the data layout version is now checked**, and storage is withheld
when it differs. Tag Monitor applies it only when the attached tag's own
target speaks for the document.

The main gain is BitTag's capacity, which moves with the image size: its
data headers run from the end of the stored configuration, which follows
the image, to the end of flash. That is the case a per-target constant could
not follow. A tag built before identity records, or one whose record has no
data format, falls back to the file's figures, as before. The live read was
checked on hardware in Tag Monitor on 2026-12-06.
