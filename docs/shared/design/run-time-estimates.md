---
type: design
status: current
summary: How the host estimates a configuration's run time -- per-target endurance files beside the firmware, a fixed set of laws in tagcore::endurance, the attached tag's own storage geometry -- and where the estimate is shown (Tag Monitor's Run Time summary and Endurance start check, tag-start, tag-endurance, the release check, the manual's tables) and kept in step with the firmware.
---

# Run-Time Estimates

**Before a tag is started, the host says how long its configuration will
run.** It gives the current the tag draws while logging, how many days the
battery and the storage last, which runs out first, and whether that is
before the schedule ends. The figures come from one **endurance file** per
firmware target, `embedded/tags/<target>/endurance.toml`, holding the
target's measured parameters, each with a link to the results entry it came
from. `tagcore::endurance` evaluates the file against a `Config` with a fixed
set of laws, and every tool that shows run time calls it. When a tag is
attached, its storage capacity comes from the tag itself.

The estimate is shown in four places:

- Tag Monitor's **Run Time** summary on the Configuration tab, and its
  **Endurance** start check;
- `tag-start`, before it starts a tag;
- `tag-endurance`, for a configuration file with no tag;
- the user manual's run-time tables.

The release check also qualifies each image against it.

The reasons, and the alternatives rejected, are in
[decision 0048](../../decisions/0048-configuration-endurance-estimates.md).

## What is estimated

For a `Config`, a cell and an activity level, `Target::estimate` returns:

- **The running current**: the tag's current while it is collecting.
- **Energy days**: the cell's nominal capacity over the average current.
  The schedule decides which current applies when:
  - the idle current before the start;
  - the running current while collecting;
  - the hibernation current inside a `hibernate` window, or the running
    current when the file has no hibernation figure, which the estimate notes.
- **Storage days**: the time to fill the first storage limit at the record
  rate. Only time spent collecting counts.
- **The binding budget**, the one that ends sooner.
- **A verdict against the schedule**, one of:
  - *outlasts*;
  - *ends early*, naming the budget and by how much;
  - *open-ended*, when `active_interval` has no end;
  - *empty*, when the schedule ends before it starts;
  - *unknown*, when a budget is withheld and the known one does not end the run
    early.

Days count from the start of collection to the end of the budget. The verdict
compares the low end of the binding budget with the scheduled end.

**Every figure is a range** (`Spread`). The low end comes from the worst
parameters on record, the high end from the best. Figures are shown to two
significant digits. When either budget is under two days, both are shown in
hours.

**Energy figures are upper bounds.** They use the cell's nominal capacity,
with no derating for cold, age or pulse load. Every place that shows them says
they are "subject to the charging protocol and other factors".

A figure is **withheld** rather than guessed, and the estimate says why, in
these cases:

- a setting lies outside the range its law was measured over, such as a
  PresTag period under 10 s;
- the attached tag's data layout differs from the one the file describes;
- the target has no model.

## Endurance files

Every target the firmware build adds has an `endurance.toml`. A coverage test
fails for any built target without one. A file is either a **model** or a
**`no_data` reason**. A target with no measurements says so: "No endurance
data for BitTagNG" is shown, not hidden. There are no family files: each
target states its own figures.

The battery cells are listed once, in
[`embedded/tags/common/cells.toml`](../../../embedded/tags/common/cells.toml).
Each cell has an id, a name, a chemistry, a nominal capacity and a source.
Each model names the cells its board takes, and its default cell.

A model's form, with
[`embedded/tags/PresTag/endurance.toml`](../../../embedded/tags/PresTag/endurance.toml)
as the worked example:

| Part | What it holds |
| --- | --- |
| Header | `target`, `tag_type`, `default_for_type`, `data_layout_version` (the `TAG_IDENTITY_DATA_LAYOUT_VERSION` it describes), `measured_firmware`, `supply_v`, `cells`, `default_cell` |
| `[idle]`, `[hibernate]` | The current before the start and after the end, and inside a hibernation window |
| `[[energy]]` | Terms summed into the running current (below) |
| `[storage]` | The record interval (`interval_s`, a Config path or a constant) or `records_per_s` |
| `[[storage.limit]]` | `name`, `records`, `records_per_page`, `source`, and optional `when` / `unless`, a boolean option that selects the limit |
| `[effects]` | Every leaf Config path the tag type has, and what it does to run time |
| `[[manual]]` | Representative settings for the user manual's table |

Every parameter is `{ value, low, high, source }`, and `source` names the
results entry the figure came from.

### The laws

The running current is the sum of the model's `[[energy]]` terms. There are
four kinds, and no expression language:

| Kind | Law | Used by |
| --- | --- | --- |
| `constant` | A fixed current | Every model, as the resting floor |
| `per_record` | A charge per record over the record interval, optionally only `when` a boolean option is set; refuses intervals under `min_interval_s` | PresTag, UIUCTag |
| `table` | A current measured at values of one numeric or enum field, interpolated between them, refusing to extrapolate | IMUTag (IMU rate) |
| `activity` | A charge per bout, interpolated over the inactivity count, times the bout rate of the user's activity level | BitTag, UIUCTag |

A fifth law is a reviewed change to `tagcore::endurance`, with a unit test.

**The activity levels** are 10%, 15% and 20% of the time active, and 20% is
the default. Each `activity` term gives a bout rate for each level. Only 20%
was measured, on the activity test stand
([results](../../bench/activity-stand-results.md), section 5.9). The 10% and
15% rates scale the bout rate with the active fraction, with the bout lengths
unchanged. That is an assumption, and the file says so. The charge per bout is
measured at inactivity counts of 1 and 8 samples. Counts between them are
interpolated. Counts outside them are clamped to the nearest measured count,
and the estimate notes it. A fourth level, `still`, is for a tag that never
moves, as on the bench. Only `tag-endurance` and the release check offer it.

### `[effects]`

`[effects]` states, for every leaf Config path of the tag type (from its
`ConfigShape`), what the path does to run time. The values are:

- `energy`, `storage`, or both, for a path the laws read;
- `schedule`, for the paths that set when the tag runs;
- `none: <reason>`;
- `unmodelled: <reason>`, as for BitTag's activity thresholds, which move the
  bout rate the activity level stands in for.

A reason cites its evidence.

## The model

`tagcore::endurance`
([`endurance.rs`](../../../host/libraries/tagcore-rs/src/endurance.rs)) owns
the calculation. tagcore-rs's `build.rs` embeds every endurance file and
`cells.toml`, so an installed tool carries the figures of the source it was
built from.

The table is loaded on first use. The loader refuses a file that:

- misspells a key;
- names a cell missing from `cells.toml`;
- names a Config path the tag type lacks;
- leaves a leaf path out of `[effects]`;
- reads a path in a law that its `[effects]` entry does not tie to that
  budget;
- has storage limits that count different numbers of pages;
- has a `[[manual]]` row whose value does not fit its field.

The unit tests require every file to load, so a file out of step fails
`cargo test -p tagcore`.

`Target::estimate(config, inputs)` is a pure function. `Inputs` gives the
cell (default: the target's), the activity level, the time to read the
schedule against, and the attached tag's storage, if known. It returns an
`Estimate` holding:

- the figures;
- the binding budget and the verdict;
- the cell and the activity level assumed;
- notes, one sentence for each assumption made beyond the measurements.

`Estimate::verdict_text` and `Estimate::start_warning` build the sentences, so
every tool words them alike.

**Which target speaks for a configuration:**

- With a tag attached, the target is the one named by the last component of
  its `TagInfo.source_path` (`for_source_path`).
- With no tag, it is the tag type's `default_for_type` target. Tag Monitor
  then labels the figures as typical for that target.

### The tag's own storage

Every firmware built with identity records reports its storage geometry. The
identity record ([`tag_identity.h`](../../../embedded/tags/common/core/inc/tag_identity.h)),
in internal flash after the vector table, carries a data-format entry:

- the layout version;
- the mapping from headers to data;
- the page size and the samples per page.

The record also carries the data headers' region and the external flash size.
When a tool attaches, it reads the record over the debug link with a memory
read that does not halt the core (`Tag::read_identity_record`), between RPCs.
`IdentityRecord::storage_pages` turns it into the number of pages the data log
can fill:

| Mapping | Pages | Target |
| --- | --- | --- |
| No external data | The data headers that fit before the persistent region's end | BitTag |
| A header per page (stride, block field) | The fewer of those headers and the external flash's pages | PresTag, UIUCTag |
| Checkpoints | The external flash's pages | IMUTag |

`TagStorage::from_identity` carries the layout version and the page count
into `Inputs`. Each storage limit then holds the tag's pages times its
`records_per_page`. When that differs from the file's `records`, the estimate
says so and uses the tag's figure. When the layout version differs from the
file's `data_layout_version`, storage is withheld. Energy is still estimated.

This matters most for BitTag. Its data headers run from the end of the stored
configuration, which follows the image, to the end of flash, so its capacity
moves with the image size. A tag without an identity record, or whose record
has no data format, falls back to the file's figures.

## Where it is shown

**Tag Monitor.** The Configuration tab carries a **Run Time** summary above the
panels. It is drawn by `ui/app.js` from
[`core/src/model/endurance.rs`](../../../host/applications/tagmonitor-rs/core/src/model/endurance.rs).
It is recomputed after every edit and shows:

- one line per budget, with the binding one marked;
- the verdict;
- the cell, and the activity level where the model has one. Both can be
  changed in place, and the choice lasts for the session only.

The summary is not one of the form's panels. It reads the `Config` the form
collects and writes nothing, so the configuration probe and its goldens
([configuration model](configuration-model.md)) do not see it. The attached
tag's storage applies only when the attached tag's own target speaks for the
document.

The **Endurance** start check runs with the clock, self-test and approval
checks. When the verdict is *ends early* or *empty*, it warns, for example
"Storage fills after about 360 days; the schedule runs 400 days.", and lets
the user continue or cancel. It never refuses. Nothing fires for an
open-ended schedule: the summary has already given the figure.

**`tag-start`** prints the same estimate and verdict before it starts a tag.
It reads the attached tag's identity record. `--cell` and `--activity` set
the assumptions. `--require-endurance` turns the warning into a refusal, for
scripted programming stations. See the
[`tag-start` page](../../../host/docs/src/cli/tag-start.md).

**`tag-endurance`** prints the estimate for a configuration file with no tag,
as text or as JSON (`--json`), and offers `--activity still`. See the
[`tag-endurance` page](../../../host/docs/src/cli/tag-endurance.md).

**The release check.** `tag_release_check.py` keeps a margin per profile
(`run_margin`: 1.15, and 1.10 for UIUCTag), not a bound. Unless
`--run-max-ua` is given, it runs `tag-endurance --activity still --json` from
`--bin-dir` on the run configuration. The bound is the high end of the running
current times the margin. A qualification that measures outside the model
therefore fails, and the fix is to correct the endurance file from that run's
results. A profiled target with no model stops and asks for `--run-max-ua`.
See the [release procedure](../../release/release-procedure.md).

**The user manual.** Each model's `[[manual]]` rows are representative
settings: a label, the Config paths that differ from the tag type's default
configuration (`set`), and an activity level where the model has one.
`Target::manual_table` renders them as a Markdown table. The table gives the
running current, the battery on each cell the board takes, and the storage,
with the firmware and supply the figures were measured on. The tables sit in
[`host/docs/src/apps/tagmonitor.md`](../../../host/docs/src/apps/tagmonitor.md),
between `endurance-table` markers. They are committed, not generated at docs
build time, because the manual builds with mkdocs alone.
`manual_tables_are_current` fails when a table differs from its rendering, or
when a model with rows has no marker.

The same tables are also committed as data, in
[`host/docs/src/data/endurance-tables.json`](../../../host/docs/src/data/endurance-tables.json),
which maps each target with rows to its Markdown table. The user guide
publishes it as `data/endurance-tables.json`, and the project site
(tag-designs.github.io) reads it at build time to render the run-time tables on
its tag family pages, so those pages never hold a hand-copied figure.
`manual_tables_are_current_as_data` keeps the file current. Renaming a target
with rows, or removing its rows, breaks the project site's build until its page
is changed to match.

Regenerate both with:

```sh
ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables
```

## How it stays in step

An endurance file is updated by **the change that makes its figures wrong**,
in the same commit. Each trigger has a mechanism that catches it:

| What changes | What catches it |
| --- | --- |
| A new or changed configuration option | The loader: the option has no `[effects]` entry, so `cargo test -p tagcore` fails |
| Firmware that changes power (boot cleanup, state machine, `pwr*.c`, `godown()`, sensor setup) | Its `tag_lifecycle_check.py` results change a modelled figure, and [power testing](../../bench/power-testing.md) says to update the file; if missed, the release check fails |
| A storage layout change | It bumps `TAG_IDENTITY_DATA_LAYOUT_VERSION`, and storage is withheld for attached tags until `data_layout_version` matches |
| A firmware release | The release check's bounds come from the model; the [release procedure](../../release/release-procedure.md) then brings `measured_firmware` up to date |
| A new target | The coverage test fails until it has a file; [adding a tag type](../../../host/applications/tagmonitor-rs/design/adding-a-tag-type.md) says what to write |
| A new cell | A file naming a cell missing from `cells.toml` does not load |
| A new activity stand result | The [activity stand procedure](../../bench/activity-stand.md)'s last step; no mechanical check |
| A figure that changes the manual | `manual_tables_are_current` fails until the tables are regenerated |

**One fact, one home.** The results logs remain the record of every
measurement. An endurance file holds only the figures in force, each linked
to its entry, so the age of each figure stays visible.

## Limits

- **Firmware age is shown, not judged.** Firmware version strings do not
  order reliably, so the summary names the firmware the figures were measured
  on, and the reader compares it with the tag's.
- **An edit's effect is not called out.** The figures update on every edit,
  but no "−140 days" note marks the change.
- **Thresholds are not modelled.** BitTag's and UIUCTag's activity thresholds
  move the bout rate. The activity level stands in for them.
- **Only measured targets have models.** These are PresTag, BitTag, UIUCTag
  and IMUTagNandBmp581. Every other target has a `no_data` reason until it is
  qualified.
