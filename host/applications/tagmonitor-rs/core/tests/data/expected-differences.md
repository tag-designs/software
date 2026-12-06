---
type: results
status: current
summary: Every accepted change to Tag Monitor's configuration-probe goldens and tables (qtmonitor's before 2026-12-06), newest first, with the cases affected and the reason.
---

# Expected Differences in the Configuration Probe

Each entry records a change to `golden/` that a code change was meant to make:
which cases changed, how, and why. A difference that `config_probe.rs` reports
without an entry here is a defect. See [README.md](README.md). Entries before
2026-12-06 describe qtmonitor's goldens, from which these descend.

## 2026-12-06: BitTag LE and UIUCTag default to 8 inactivity samples

Change: `inactive_sec`, a sample count at about 6 Hz on both tags, defaults
to 8 (about 1.3 s) in their `default-config.json`, from 3 on BitTag LE and 10
on UIUCTag. 8 samples is the setting the activity test stand measured at
about 1.3 uC per bout, against 3.2 uC at 1 sample. 22 cases change, the 13
`bittag_le.json` and 9 `uiuctag.json` cases that start from the defaults
(New, and files opened onto them): the Inactivity Samples control's value and
the bytes Start sends. Nothing else moves.

## 2026-12-06: the goldens are Tag Monitor's own, written by the Rust build

Change: qtmonitor is retired. The cases, goldens and tables moved from
`host/applications/qtmon/test/` to `tagmonitor-rs/core/tests/data/`, and the
goldens were rewritten by `TAGMONITOR_PROBE_BLESS=1` from the Rust build, in
the schema `tagmonitor-probe-1`. Every case and every compared key is
unchanged: `config_probe.rs` passed against qtmonitor's goldens before the
rewrite and against the rewritten ones after. What changed is the format.
Only the keys the test compares are kept, so qtmonitor's `sent` JSON,
`open_detail`, and the `ui` lines for labels and group boxes are gone. That
takes the goldens from 4.1 MB to 2.5 MB.

## 2026-12-04: the low-noise tooltip states the measured noise

Change: the Pressure Sensor panel's **Low-noise conversion** tooltip said
"about a third the noise per sample, at about half as much again in charge";
the bench figures are 4.3 Pa to 1.9 Pa and about 50% more charge. It now
reads "less than half the noise per sample (about 1.9 Pa instead of 4.3 Pa),
at about 50% more charge per sample". Only that control's `tooltip=` text
changes: 11 lines in `prestag.json` and the `open:foreign:PRESTAG` case in
each other tag type's golden. Patched, not regenerated, as on 2026-11-09.

## 2026-12-02: the wake-up panel's tooltips name neither accelerometer

Change: UIUCTag firmware 3.1.0 drives an ADXL362 (the ADXL367 build is now
`UIUCadxl367`), and BitTagNG keeps its ADXL367, so the `Adxl367Wake` and
`Adxl367WakeWithType` panels' two tooltips no longer say "ADXL367". The
threshold reads "Wake-up threshold in g: the change from the reference
acceleration that counts as activity"; the inactivity count says "the
accelerometer" and "about 6 Hz" instead of "the ADXL367" and "6.25 Hz".

Only the `tooltip=` text of those two controls changes, in every case that
shows them: 142 lines in `uiuctag.json`, 152 in `bittagng.json`, and 4 in each
other tag type's `open:foreign:UIUCTAG` and `open:foreign:BITTAGNG` cases. No
sent bytes, values, ranges or layout change.

**These goldens were patched, not regenerated**, as on 2026-11-09.

## 2026-11-09: PresTag's default configuration carries lps27

Change: PresTag gained two stored-configuration options, `lps27.low_noise` and
`lps27.high_resolution` ([decision 0047](../../../../../../docs/decisions/0047-prestag-high-resolution-pressure.md)),
and its `default-config.json` lists both. Tag Monitor shows a Pressure Sensor
panel (`Lps27Pressure`, two check boxes) for a PresTag configuration that
carries `lps27`.

18 cases differ: `open:foreign:PRESTAG` in each of the seven other tag types'
goldens, and in `prestag.json` the 11 cases that start from the PresTag
default (`new`, `new@detached`, `open:own-full`, `open:own-full@detached`,
`open:only:*` and `open:zero:*` for the three schedule fields, and
`open:empty-object`). In each, and nowhere else: `sent_hex` gains `5a00` (an
empty `lps27`, field 11), `sent` gains `lps27` with both flags false, `layout`
gains `panel Lps27Pressure` after the schedule panel, and `ui` gains the
panel's group and its two check boxes, enabled as the schedule is.

**These goldens were patched, not regenerated.** The reference qtmonitor is no
longer built and has no Pressure Sensor panel, so the patch records Tag
Monitor's intended behaviour for these 18 cases; every other case is still the
qtmonitor reference. Regenerating from qtmonitor would undo it.

## 2026-11-03: Erase is available while the tag is erasing

Change: an erase sent to a tag in sRESET continues the sweep
([Monitor Commands](../../../../../../embedded/tags/common/core/design/monitor-commands.md)),
so Erase is enabled in sRESET as well as FINISHED and ABORTED. No golden
changed. `action-states.txt` changes in its two attached sRESET rows, which
now read `erase=E`.

## 2026-10-23: every schedule time is a whole hour in UTC

Change: the four schedule date/time boxes (logging start and end, hibernation
start and end) share `hourtime.h`: format `M/d/yy h:00 AP` and rounding to the
hour in their change handlers. Before, logging start and hibernation end showed
minutes, hibernation start hid them without rounding, and hibernation end kept
them, although the firmware ends a hibernation only on the hour. A hibernation
start now rounds down and every other time up. Tooltips say "(UTC, whole
hours)", and the hibernation end's adds that the tag checks on the hour.

653 cases differ. In `ui`, every case's four boxes change format (to
`h:00 AP` where it was `h:mm Ap`) and tooltip, and nothing else changes except
values in the 35 cases below. 35 cases (5 per interval tag type) differ in
`sent`, and exactly those differ in displayed values: the cases that set a
hibernation from the probe's now, which is not on the hour
(`hibernate.count=1`, `hibernate.count=3`, `hibernate[0]=now-2h..now-1h`,
`now+1h..now+2h`, `now+2h..now+1h`). Each start moves down and each end up to
the hour; the 30-minute window in `hibernate.count=1` becomes the whole hour
containing it instead of collapsing. Logging start and end values are
unchanged, as they were already rounded up to the hour.

## 2026-10-23: each hibernation row has an In use checkbox

Change: every hibernation row (`Hibernate`) gains an **In use** checkbox.
`SchedulePanel::load()` checks it for an interval with a real start and leaves
it unchecked for one starting at 0 or INT32_MAX, which it already loaded as 0
to 0; an unchecked row's date pickers are disabled, and `store()` sends it as 0
to 0. Checking a row with no date fills in the logging start, rounded up to the
hour, and an hour after it; the probe does not click, so that is not exercised
here. The rows' date pickers' tooltips also gain "(UTC)", matching the logging
start and end.

646 cases differ, every one in `ui` only; no `sent` or other key changed. In
each, the only changes are one `check text="In use"` line per hibernation row,
the enabled state of the rows' date pickers (`enabled=0` for an unchecked row,
`enabled=1` for a checked one), and " (UTC)" at the end of their tooltips.
Checked rows are exactly the rows sent with a nonzero start, in every case. The
7 `base@RUNNING` cases, where the tab is disabled, gain only the checkbox lines
and the tooltip text. Of IMUTag's cases, which have no hibernation rows, only
the `open:foreign:*` cases changed, since they open another tag type's file,
which has them. `action-states.txt` and `start-checks.txt` are unchanged.

## 2026-10-23: an unset hibernation row is 0, not now

Change: `SchedulePanel::load()` showed an unset hibernation interval (start 0
or INT32_MAX) as now to now, and `store()` sent it back that way, so every
default configuration sent a hibernation window at the current time, and
editing a row's start pushed its end later into a real window. An unset row now
shows and is sent as 0 to 0 (1 January 1970), which is what every
`default-config.json` holds, so defaults round-trip unchanged.

632 cases differ, every one in `sent` and `ui` and nowhere else. Each
difference is an unset hibernation value changing from the probe's fixed now
(1791460923) to 0, in both what is sent and the row's displayed date. Rows that
were set (`now-2h..now-1h`, `now+1h..now+2h`, `now+2h..now+1h`) are unchanged;
`forever` (start INT32_MAX) was already treated as unset and now sends 0. Of
IMUTag's cases, which have no hibernation rows, only the `open:foreign:*`
cases changed, since they open another tag type's file, which has them.

## 2026-10-23: the Configuration tab becomes an editor; Open replaces Restore

Change: the configuration document
([editor design](../../../../qtmon/design/editor-and-start-checks.md), decision 0033).
The tab holds a document, from a tag type's defaults, a file or a tag.
File ▸ Open replaces Restore: the file becomes the document, as its tag type's
defaults with the file merged on top, instead of being merged into the tag's
configuration.

The cases change to match:

- `restore:*` cases are renamed `open:*`, and their `restore` key becomes
  `open` (`Restored` becomes `Opened`).
- Every result gains a `document` key.
- 24 cases are new: `new` and `new@detached` (New from defaults, with and
  without a tag) and `open:own-full@detached`, one of each per tag type. In
  all three the document is unmodified, every control is enabled, and what is
  sent equals the base case, or New with a tag.

Compared with the previous goldens, with ids and keys mapped, only the 56
`open:foreign:*` cases differ. Opening another tag type's file now makes it
the document, with that type's panels and that type's configuration sent.
Before, its shared fields were merged into the attached tag's configuration.
No base, field, schedule or ADXL-combination case changed. Every own-type
`open:*` case (full file, one field, explicit zero) sends exactly what Restore
sent.

`action-states.txt` changes as designed:

- the `restore` column is replaced by `open`, `saveas` and `reset`;
- the `config` column becomes `document`, which is `none`, `same` or `other`;
- Read needs only an attached IDLE tag;
- Start also needs a document of the tag's type;
- Open is always available, and Save, Save As and Reset need a document.

All 34 rows were checked against these rules.

## 2026-10-23: the Configuration tab's buttons become menu actions

Change: commands became actions in menus
([editor design](../../../../qtmon/design/editor-and-start-checks.md), decision 0033).
The save, restore, read and start buttons, and their "Configuration File" and
"Configure Tag" group boxes, leave the Configuration tab. The commands are now
actions in the File and Tag menus, on the tab's popup menu, and (Start) on the
status strip, none of which is part of `ConfigTab`.

Every case's `ui` loses the two group lines and the four button lines. Nothing
was added, and no other key changed in any case. When each command is
available is now checked separately, by `qtmonitor --check-action-states`
against `action-states.txt`, which matches the old buttons' rules row for row.

## 2026-10-23: one page of fixed panels

Change: the fixed panels ([decision 0032](../../../../../../docs/decisions/0032-host-config-shape-and-fixed-panels.md)). The Schedule and Sensors sub-tabs, the four
modules and the visibility table are replaced by fixed panels selected by tag
type. The probe now runs each case once, since there are no sub-tabs to
select.

Compared with the previous goldens, nothing a tag receives changed, and nothing
on screen changed, except:

| Cases | Difference | Reason |
| --- | --- | --- |
| `hibernate.count=3` (7, one per tag type with hibernation) | `sent` and `ui` lose the third hibernation interval | The panel shows at most two rows, the firmware maximum (`Config.hibernate max_count:2`). Every firmware reports two, and none accepts three. |
| 130 `restore:` cases | `ui` loses one set of hibernation rows | A probe artefact in the old goldens, not real screen content. The old `Schedule` removed the rows it replaced with `deleteLater()`, which takes effect only when control returns to the event loop, so the probe saw both sets. In each case, the old fingerprint is exactly the new one plus the base configuration's rows. |
| `bittag_log=BITTAG_UNSPECIFIED`, `restore:zero:bittag_log` | `dialogs` lists the warning once, not twice | The probe now runs each case once. |
| every case | `layout` lists the shown panels instead of sub-tabs | The layout changed, as intended. |

`qtmonitor --check-config-panels` reports that the panels agree with every
tag's default configuration.

## 2026-10-23: Restore copies only what the tag supports and the file states

Change: `ConfigShape` and the shared merge ([decision 0032](../../../../../../docs/decisions/0032-host-config-shape-and-fixed-panels.md)). Restore's hand-written `mergeRestoredConfig()`
is replaced by `ConfigShape::forFile()` and `ConfigShape::merge()` in tagcore.
The visibility table now comes from `ConfigShape` instead of the build-time
generator (`config_shape_check` confirms it is identical for every tag type).

68 cases changed, all of them `restore:` cases. No base, field, schedule or
ADXL-combination case changed. They fall into three groups:

| Cases | Before | Now |
| --- | --- | --- |
| `restore:only:*` (24): the file states one field | A stated `adxl362` or `active_interval` field replaced the whole message, wiping its other fields. A one-field file onto a BitTagNG switched its sensor type to ADXL362 and its inactivity count to the widget minimum; a start-only file set the end time to 0 and switched the schedule to "run until". | Only the stated field changes. |
| `restore:zero:*` (26): the file states a zero for its own tag type | Zero scalars, unset enums and the zero interval end were skipped; a zero inside `adxl362` wiped the message as above. | The stated value is copied. A BitTag file stating `BITTAG_UNSPECIFIED` now reaches the tag, which raises the existing "missing log specification" warning (the one `dialogs` change). |
| `restore:foreign:*` (18): another tag type's full file | `adxl362` was copied whole: a BitTag file put its range, rate and filter on a BitTagNG and changed its sensor type to ADXL362; a BitTagNG file zeroed a BitPresTag's inactive threshold (clamped to 0.03 g). | The file speaks only for its own tag type's fields, and only those the target also has are copied. Save's zero padding for fields the file's type lacks is ignored. |

Two of the foreign cases (`bittag.json` from BitPresTag and BitTag LE) change
the fingerprint only. Before, the range buttons stayed on 4 g while the
threshold spin boxes were sized for 2 g, because the copied message had no
range. Now both reflect 4 g. What is sent is unchanged.

## 2026-10-23: what Start sends no longer depends on the selected sub-tab

Change: `Adxl362Config::GetConfig()` tested sample rate, range, filter and
inactive threshold with `isVisible()`. It now tests `!isHidden()`, which is
true whenever `SetConfig()` showed the control for this tag, whichever sub-tab
is on screen ([decision 0032](../../../../../../docs/decisions/0032-host-config-shape-and-fixed-panels.md)).

Differences from the previous goldens, all in `sent_with_schedule_tab`: that
key disappears from the 69 cases listed under "goldens created" below
(`bittag.json` 39, `bittag_le.json` 15, `bitprestag.json` 15). In each of them,
what is sent now equals the previous Sensors-tab `sent`, which is unchanged. No
other key changed in any case.

## 2026-10-23: goldens created

Reference build: qtmonitor at the commit that added the probe, the first step
of the work recorded in [decision 0032](../../../../../../docs/decisions/0032-host-config-shape-and-fixed-panels.md).
Its configuration code is today's, apart from two changes that do not alter
behaviour: the schedule reads the clock through `ConfigClock`, and Restore's
parse-and-merge moved into `ConfigTab::RestoreFromJsonText()`.

The goldens record one known defect, fixed in the entry above.

**What Start sends depends on the selected sub-tab, in 69 cases.**
`Adxl362Config::GetConfig()` writes sample rate, range, filter and the inactive
threshold only when their widget `isVisible()`. That is false whenever the
Sensors sub-tab is not selected. With the Schedule sub-tab selected, the tag's
original values are sent instead of the widgets' values. The cases that show
it are those where loading changes a value:

- a value the widget clamps, such as a BitPresTag inactive threshold of 6 g,
  sent as 2 g from the Sensors tab and 6 g from the Schedule tab;
- an enum the widget cannot show, such as a BitTag sample rate of 99, sent as
  12.5 Hz from the Sensors tab and 99 from the Schedule tab.

| Case file | Cases with `sent_with_schedule_tab` |
| --- | --- |
| `bittag.json` | 39 |
| `bittag_le.json` | 15 |
| `bitprestag.json` | 15 |

For a user, the same path means that an edit to the accelerometer's sample
rate, range, filter or inactive threshold is silently discarded if the Schedule
sub-tab is selected when Start is pressed. The active threshold and inactivity
time are written unconditionally and are not affected.
