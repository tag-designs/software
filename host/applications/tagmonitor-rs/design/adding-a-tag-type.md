---
type: procedure
status: current
summary: How to make Tag Monitor support a new tag type - the TagType value, the default configuration, the panel table, a new panel when the tag has new fields, the probe cases and goldens, downloads, and the checks that say it is done.
---

# Adding a tag type to Tag Monitor

Tag Monitor knows a tag type in four places:

| Where | What it decides |
| --- | --- |
| `TagType` in `proto/tagdata.proto` | The type's name and number |
| `embedded/proto-c/<name>-proto-c/default-config.json` | Which Config fields the tag has (its ConfigShape), and New Configuration's values |
| The panel table (`panels_for_tag` in `core/src/model/configform.rs`) | Which panels the Configuration tab shows |
| The SQLite writer (`host/libraries/tagcore/sqlitelog.cc` and `sqlitelog/`) | Whether Download Data... can write its log |

qtmonitor, the Qt Tag Monitor this one was ported from, is retired and gets
no new tag types.

Nothing else in Tag Monitor is per tag type, except three details listed under
[Other per-type rules](#other-per-type-rules). The commands, start checks,
status strip, prompts and menus treat every tag type alike.

Work through the steps in order. Paths are relative to the repository root.

## 1. The TagType value

Add the value to `enum TagType` in `proto/tagdata.proto`, if the firmware
does not already report one. The protobuf types are generated from this file
for the firmware (nanopb), the C++ host libraries and tagcore-rs; nothing in
Tag Monitor lists tag types by hand. Read `proto/README.md` before changing
the proto: a value once used must keep its number.

## 2. The default configuration

The tag's `default-config.json` is the source of truth for which Config
fields it has. It lists every field the tag supports, zeros included,
because a proto3 message cannot otherwise say which zero-valued fields are
meaningful ([configuration model](../../../../docs/shared/design/configuration-model.md)).

- A new tag gets one in its proto-c directory,
  `embedded/proto-c/<name>-proto-c/default-config.json`, made when the tag
  directory is created from the template (`embedded/tags/README.md`,
  **Template Tag Directory**). It must name the new `tag_type`.
- tagcore-rs embeds every `default-config.json` when it is built
  (`host/libraries/tagcore-rs/build.rs`); the C++ tagcore reads them when
  CMake configures, so **re-run CMake** after adding or changing one.
- Two directories may share a tag type; the first by directory name is used.

From this alone, New Configuration lists the type, opening a file of that
type works, and Start sends the file's fields merged onto these defaults.
(New Configuration leaves out a type that is supported but no longer
released, as it does the classic `BITTAG`: see
`offered_for_new_configuration` in `core/src/model/tagrules.rs`.)

## 3. The panel table

Decide which panels show the tag's fields. The panels, in page order:

| Index | Name | Owns |
| --- | --- | --- |
| 0 | `IntervalSchedule` | `active_interval`, `hibernate` |
| 1 | `IntervalScheduleWithPeriod` | the above, and `period` |
| 2 | `StartDelaySchedule` | `start_delay` |
| 3 | `BitTagLogFormat` | `bittag_log` |
| 4 | `Adxl362Standard` | `adxl362.range`, `freq`, `filter`, both thresholds, `inactive_sec` |
| 5 | `Adxl362Wake` | `adxl362` thresholds and `inactive_sec` (range fixed at 4 g) |
| 6 | `Adxl367Wake` | `adxl362.act_thresh_g`, `inactive_sec` |
| 7 | `Adxl367WakeWithType` | the above, and `adxl362.accel_type` |
| 8 | `Lsm6Imu` | `lsm6.odr`, `accel_rng`, `gyro_rng` |

`Panel::paths` in `configform.rs` is the exact list for each.

**If existing panels cover every field the default configuration lists**, add
one row to the table:

```rust
// core/src/model/configform.rs, panels_for_tag()
TagType::Newtag => &[0, 6],
```

Then check the table against every default configuration:

```sh
cd host/applications/tagmonitor-rs && cargo test --test panels
```

It names any field the tag lists that no panel edits, any panel field the
tag does not have, and any tag type with a default configuration but no
panels. A field that a panel's field lies inside (or around) counts as
covered, so `adxl362` passes through whole when only some of its fields are
edited; a field no panel owns is sent as the document holds it.

## 4. A new panel, when the tag has new fields

If the tag has fields no panel edits, write a panel for them under
`core/src/model/configform/`, starting from the closest existing panel
(`schedule.rs` for timing, `sensors.rs` for a sensor's settings, or a new
child module declared in `configform.rs`):

1. Model the panel's state with the widget types (`DoubleSpin`, `IntSpin`,
   `DateEdit`, `RadioGroup`). They keep the Qt widgets' behaviour the panels
   were ported from: a `DoubleSpin` rounds its limits to the decimals in force
   when they are set, so set decimals before ranges, as the existing panels
   do.
2. Add a `Panel` variant (or a new variant of an existing panel, as
   `AdxlVariant` does), and give it `load` and `store` that read and write
   exactly its `paths`. Order matters: a value set before or after its range
   clamps differently.
3. `controls`: one `Control` per widget, with its group titles (`path`),
   label, tooltip and enabled state.
4. `edit`: what each user change does, including any knock-on effect (as a
   range button re-limits the thresholds). Give each control an `id` no other
   shown panel uses.
5. `paths`, `title`, the `Panel` dispatch arms, a name in `PANEL_NAMES` and
   an entry in `ConfigForm::new`, at the same index (all in
   `configform.rs`).

The page needs no change unless the panel needs a kind of control the
renderer does not draw (radio, check, number, datetime); then add it to the
`Field` component in `ui/app.js` and to the form section of the
[contract](ui-engine-contract.md).

## 5. Probe cases and goldens

The configuration probe guards what each tag type's form sends and shows. Its
cases and goldens are in `core/tests/data/`
([README](../core/tests/data/README.md)). A new type needs a case file there.
The generator is still qtmonitor's, so until its Rust port (root `TODO.md`)
write the file by hand from the closest existing type's. Then record the new
type in `core/tests/data/expected-differences.md`, write its golden from this
build, and read what it records before committing it:

```sh
cd host/applications/tagmonitor-rs
TAGMONITOR_PROBE_BLESS=1 cargo test -p tagmonitor-core --test config_probe
```

A golden blessed from the build it checks proves nothing about that build on
the day; it guards every later change. So check the new type's results
against the firmware by hand -- that Start sends what the tag's `readConfig()`
reports back -- and on a tag with `session_check` (below).

For a change to an existing type, run the probe before blessing:

```sh
cd host/applications/tagmonitor-rs && cargo test --test config_probe -- --nocapture
```

It prints each differing case by key (`sent_hex`, `document`, `layout`,
`dialogs`, `open`, `ui`), with the lines that differ. `ui` differences name
the control; `sent_hex` alone usually means a `store` that writes a field
differently, or a widget set up in another order.

## 6. Downloads

Download Data... writes through the C++ SQLite writer, which must know the
tag's log format. Follow the recipe at the top of
`host/libraries/tagcore/sqlitelog.cc` and `host/libraries/tagcore/sqlitelog/README.md`
(the schema in `host/docs/src/reference/sqlite-logs.md`). Its first step,
`isTagLogStorageFormatSupported()`, is the one that is easy to miss.

Tag Monitor needs no change: `tagcore_c` is rebuilt with the writer, and a
CMake build links it. Until the writer supports the type, Download refuses
with the writer's own message ("Could not open output: ... does not support
tag type ..."), before writing anything.

## 7. Run time

The Run Time summary and the Endurance start check read the firmware
target's `embedded/tags/<target>/endurance.toml` (`tagcore::endurance`;
[the design](../../../../docs/shared/design/run-time-estimates.md)).
Every target the firmware build adds needs one, and every tag type with a
default configuration needs a target marked `default_for_type`, or
`cargo test -p tagcore` fails. Until the tag is measured, write a file with a
`no_data` reason, as `embedded/tags/BitTagNG/endurance.toml` does; Tag
Monitor then says "No endurance data" for the type. A model's `[effects]`
must name every field of the new default configuration. A model with
`[[manual]]` rows gets a run-time table in the user manual: add an
`endurance-table` marker to the type's section of
`host/docs/src/apps/tagmonitor.md` and generate it with
`ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables`.

## Other per-type rules

Only three rules outside the form look at the tag type:

- `offered_for_new_configuration` in `core/src/model/tagrules.rs` leaves the
  classic BitTag (`BITTAG`) out of New Configuration, because BitTag LE is
  the BitTag that is released. A new type is offered unless it is added there.
- `erase_sector_maximum` in `core/src/model/tagrules.rs` estimates an IMUTag's erase from its page count, for
  firmware that does not report the erase total. A tag that reports
  `erase_sectors_total_plus_one`, as current firmware does, needs nothing.
- Start is offered only when the document's type is the attached tag's
  (`commands.rs`), which needs nothing either.

## Docs and samples

- The user manual's **Settings by tag type** section, in
  `host/docs/src/apps/tagmonitor.md`, gets a subsection for the type. A
  screenshot comes from the mock (`ui/screenshots.sh`).
- Add the type to `ui/mock-forms.sh` and run it, so the browser mock can show
  the type's form (`?tag=NEWTAG`), then add a line for it to
  `ui/screenshots.sh` and run that.

## Done when

- [ ] `cargo test --test panels` passes;
- [ ] `cargo test` passes, `config_probe` included, with the new type's
      golden blessed and read;
- [ ] `cargo test -p tagcore` passes, with an `endurance.toml` for the new
      target;
- [ ] New Configuration ▸ the type shows the expected panels, in the app
      (`TAGMONITOR_NO_ATTACH=1 cargo run -p tagmonitor`);
- [ ] on a tag of the type, `core/examples/session_check.rs` passes: attach,
      sync, self-test, read, start, run, stop, download, erase. It changes the
      tag; follow the bench procedure first (`docs/bench/`).
