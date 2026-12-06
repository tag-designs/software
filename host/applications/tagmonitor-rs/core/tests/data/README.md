---
type: readme
status: current
summary: Tag Monitor's committed test data -- the configuration probe's cases and goldens, the command, start-check and menu tables -- what each holds, and how to accept an intended change by blessing the goldens from the Rust build.
---

# Tag Monitor test data

The tests in `core/tests/` compare Tag Monitor's rules with the committed files
here. They began as qtmonitor's results, which proved the Rust port equivalent
([decision 0037](../../../../../../docs/decisions/0037-host-tagmonitor-rs.md)).
qtmonitor is retired, and these files are now Tag Monitor's own: they guard
against unintended change.

| Path | What it is | Test |
| --- | --- | --- |
| `cases/<tag>.json` | The configuration probe's cases, one file per tag type | `config_probe.rs` |
| `golden/<tag>.json` | What each case produces | `config_probe.rs` |
| `action-states.txt` | Which commands are enabled, disabled or hidden in which state | `oracles.rs` |
| `start-checks.txt` | Which start checks fail for which clock, self-test and approval | `oracles.rs` |
| `menus.txt` | The menu bar: entries, shortcuts, tooltips and separators | `core_check.rs` |
| `expected-differences.md` | Every accepted change to these files, newest first, with its reason | -- |

Run them all with:

```sh
cd host/applications/tagmonitor-rs
cargo test -p tagmonitor-core
```

## The configuration probe

The configuration screen takes in a `Config` -- from the tag, a tag type's
defaults, or an opened file -- and hands one back to Start, with no hardware
in between. The probe runs every case through a fresh editor and records:

| Key | Meaning |
| --- | --- |
| `sent_hex` | The bytes Start would send |
| `get_config_ok` | Whether the form produced a configuration |
| `document` | The document's source (`Defaults`, `File` or `Tag`), tag type, and whether it has unsaved changes |
| `layout` | The panels shown |
| `dialogs` | The text of each message raised |
| `open` | `Opened`, `ParseError` or `NoDefaults` for a case that opens a file |
| `ui` | One line per control: group, kind, label, value, range, step, decimals, suffix, enabled and tooltip, sorted |

Every case has an `id`, a fixed `now`, the tag `state` and the `config` as the
tag would send it, and optionally `"new": true` (start from the tag type's
defaults), `"open"` (the text of a file to open) or `"attached": false` (no
tag attached).

## Accepting an intended change

A difference is either a defect or an intended change. For an intended change:

1. Add an entry to `expected-differences.md`: what changed, which cases, and
   why.
2. Rewrite the goldens from this build:

   ```sh
   TAGMONITOR_PROBE_BLESS=1 cargo test -p tagmonitor-core --test config_probe
   ```

3. Read the goldens' diff. It must hold exactly the change the entry
   describes, and nothing else.
4. Commit the code, the entry and the goldens together.

The tables (`action-states.txt`, `start-checks.txt`, `menus.txt`) have no
bless mode: edit them by hand in the same commit as the rule they record.

## Regenerating the cases

The cases were written by `config_probe_cases`
(`host/applications/qtmon/test/config_probe_cases.cc`), which builds only in
qtmonitor's CMake project and so needs Qt. They are deterministic and
committed, so nothing needs them rebuilt until a tag type or a field is added.
A Rust port of the generator is listed in the root
[`TODO.md`](../../../../../../TODO.md); until it exists, a new tag type's
cases are written by hand from an existing type's file.
