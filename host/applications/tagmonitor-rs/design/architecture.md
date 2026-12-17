---
type: design
status: current
summary: How Tag Monitor in Rust is put together - the three layers and two threads, a roadmap of every file and the qtmonitor code it ports, how a command and a form edit travel through the code, where to make common changes, and what keeps it in step with qtmonitor.
---

# Tag Monitor (Rust): architecture and source map

Tag Monitor in Rust (`tagmonitor`) is qtmonitor's behaviour in three layers:

- **`core/`**, the crate `tagmonitor-core`: every rule and all state, with no
  UI toolkit. `src/model/` is pure logic; `src/engine/` runs it on two threads
  and talks to the tag.
- **`ui/`**: a web page that draws the state the engine publishes and sends
  commands. It holds no rules.
- **`app/`**, the crate `tagmonitor`: the Tauri shell that runs the engine and
  connects it to the page, through the shell every application shares,
  [`tagapp-shell`](../../../libraries/tagapp-shell-rs/README.md).

The protocol between engine and page is the
[UI/engine contract](ui-engine-contract.md); building and shipping is
[build and packaging](build-and-packaging.md). To add a tag type, follow
[adding a tag type](adding-a-tag-type.md). Why it was built this way is
[decision 0037](../../../../docs/decisions/0037-host-tagmonitor-rs.md).

## The shape of it

```text
 page (ui/)                      engine thread (engine/monitor.rs)             tag thread (engine/tagthread.rs)
 ─────────                       ───────────────────────────────               ───────────────────────────────
 click ── command ─────────────▶ Monitor::command ── TagCmd ─────────────────▶ runs it on the Tag
                                   uses model/ (rules, document, form)          polls status every 400 ms
 draws ◀── state (whole JSON) ─── view.rs builds the view state   ◀── Report ── statuses, results, downloads
 dialog ◀── state.prompt                                                         (download.rs: C++ writer)
 answer ── command "answer" ───▶ continues what the prompt interrupted
```

- **One owner per thing.** The tag thread is the only code that touches the
  `tagcore::Tag`. The engine thread owns everything else: the
  `MonitorModel`, the `ConfigEditor` (document and form), the queued prompts
  and the progress displays. Nothing is shared between them but the
  download's cancel flag; they exchange messages, `TagCmd` to the tag thread
  and `Report` back.
- **The plumbing is the shared toolkit's.** The `Engine` handle, the
  `Event` type, the engine loop, the prompt queue, the `ready` guard and the
  `UiLogger` come from
  [`tagapp-engine`](../../../libraries/tagapp-engine-rs/README.md). The
  `Monitor` implements its `EngineState`, with the tag thread's `Report`s
  as its messages, which the tag thread posts through the toolkit's
  `Poster`.
- **A panic on the tag thread is a report, not a dead thread.** Each command
  and status read runs through the toolkit's `catch_panic`. A panic drops the
  `Tag` (which detaches it), starts again with a fresh one and sends
  `Report::Fault`; the engine handles it as `Detached` and shows an Internal
  Error alert. Without this the thread ended and the window waited on it
  until restart.
- **The engine never waits on the tag**, so the window stays live during a
  download, and a slow or silent tag shows as "no answer" rather than a hung
  window.
- **The page draws, nothing more.** Every text, every enabled state and every
  dialog comes from the engine. The page's only state is which tab is shown,
  the log text and the log level.

## Source map

Each Rust file names the qtmonitor file it ports in its first lines. Paths
below are relative to `host/applications/tagmonitor-rs`; qtmonitor's are
relative to `host/applications/qtmon`.

### `core/src/model/`: the rules

Pure logic: no threads, no tag, no I/O except reading the embedded default
configurations. Everything here is unit-testable and checked against
qtmonitor's oracles.

| File | Holds | Ports |
| --- | --- | --- |
| `commands.rs` | The twelve commands and the one rule (`availability`) for when each is enabled; the action-state table | `core/commands.h` |
| `menus.rs` | The menu bar as data: each entry's label, tooltip and shortcut, and the order | `core/menus.h` |
| `startchecks.rs` | The checks Start makes (clock, self-test, approval) and their sentences | `core/startchecks.h` |
| `tagrules.rs` | Small tag rules: downloadable states, erase progress size, clock offset, version floor, how a base is listed (plus its identity, which qtmonitor lacks) | `core/tagrules.h` |
| `monitormodel.rs` | What is known about the attached tag, and what each status settles: a self-test's result, a start's success, an erase's end, the tag's debug text as lines | `core/monitormodel.h` |
| `configdocument.rs` | The configuration document: its values, source (defaults, file, tag), unsaved-changes baseline, approval, and the file format | `core/configdocument.h` |
| `configform.rs` | The Configuration tab's form: `Panel`, the panel table, and the panel-table check | `configtab.cpp` (table) |
| `configform/widgets.rs` | The Qt widget behaviour the panels rely on | `hourtime.h`, the Qt widgets |
| `configform/schedule.rs` | The schedule panel and its hibernation rows | `tagconfiguration/*panel*` (schedule), `hibernate.*` |
| `configform/sensors.rs` | The ADXL, BitTag log and LSM6 panels | `tagconfiguration/*panel*` (sensors) |
| `configeditor.rs` | The document and the form together: load with baseline, New, Open, Reset, what Start sends, when the form is editable | `tagconfiguration/configtab.cpp` (logic) |

The form (`configform.rs` and its three child modules) is the largest part
and the one most likely to need work:

- **Widgets** (`configform/widgets.rs`: `DateEdit`, `DoubleSpin`, `IntSpin`, `RadioGroup`, `qt_round`):
  small models of `QDateTimeEdit`, `QDoubleSpinBox`, `QSpinBox` and
  `QButtonGroup`. What Start sends depends on their clamping and rounding,
  so they are reproduced, not approximated.
- **Panels** (`Schedule` with `HibernateRow` in `schedule.rs`; `Adxl` and
  the BitTag log and LSM6 radio groups in `sensors.rs`; gathered in `Panel`
  in `configform.rs`): each has `load`, `store`, `controls`
  (what the page and the probe see), `edit` (one user change) and `paths`
  (the Config fields it owns).
- **The form** (`ConfigForm`): every panel built once, `panels_for_tag`
  choosing which are shown, and `fingerprint`, the probe's description of
  every control.

### `core/src/engine/`: the threads

| File | Holds | Ports |
| --- | --- | --- |
| `mod.rs` | `EngineConfig` and `spawn`: the toolkit's channel, the tag thread (given the `Poster` and the cancel flag), the `Monitor`, then the toolkit's engine loop with a 10 s query timeout, or a `StartError` the shell shows if a thread cannot start; `Engine`, `Event`, `LOGGER`, `StartError` and `UiLogger` re-exported from `tagapp-engine` | `session/livetagsession.*`, `mainwindow.cpp` (wiring) |
| `tagthread.rs` | The tag thread: `TagCmd` in, `Report` out, the status poll, the quiet period after Sync and Self-Test, base identification, recovery from a panic (`Report::Fault`) | `session/livetagsession.cpp` (`TagWorker`) |
| `monitor.rs` | `Monitor`, the engine thread's state: commands (the page's names as `UiCommand` and `UiQuery`), prompts (a `Prompts<PromptKind>` queue) and their answers (`After` says what continues), reports from the tag thread, the recent-files list, the `ready` guard; its `EngineState` impl | `mainwindow.cpp` (commands and session reports), `configtab.cpp` (document commands) |
| `view.rs` | The view state JSON: status strip, Tag Info page, form, actions, prompt, progress; and the `menus` query | `mainwindow.cpp` (`render`), `tagstatusstrip.cpp` |
| `download.rs` | Download Data...: the page loop over the C++ writer, behind the `sqlitelog` feature | `core/downloadjob.cc` |

### `core/tests/` and `core/examples/`: the checks

| File | Checks |
| --- | --- |
| `tests/oracles.rs` | The command table and start checks print exactly qtmonitor's `test/action-states.txt` and `test/start-checks.txt` |
| `tests/core_check.rs` | `qtmon_core_check`'s assertions, and the menu bar against `test/menus.txt` |
| `tests/config_probe.rs` | All 710 configuration probe cases (`test/cases/`) against the goldens (`test/golden/`): bytes sent, document, panels, dialogs, every control |
| `tests/panels.rs` | The panel table against every tag type's default configuration (qtmonitor's `--check-config-panels`) |
| unit tests in `src/` | Edit rules the probe cannot reach, rounding, hour arithmetic, base labels, clock text, download names |
| `src/engine/page_check.rs` | Every command and query `ui/app.js` uses, and every menu entry, is one the engine accepts, and every name the engine accepts is used |
| `examples/session_check.rs` | A whole tag cycle through the engine, on hardware; changes the tag (see its header) |
| `examples/form_view.rs` | Prints one tag type's form as the page receives it; the browser mock's sample |

### `app/`: the shell

| File | Holds |
| --- | --- |
| `src/main.rs` | Describes Tag Monitor to `tagapp-shell` (App Nap opt-out on, closing through the engine on) and builds the engine's configuration (settings path, home directory, user guide URL and `TAGMONITOR_NO_ATTACH`), spawning the engine with the shell's sink. The shell installs the logger and holds the sink (which emits `State` and `Log` and ends the application on `Exit`), the `command` and `query` Tauri commands, the `state` and `log` events, the close hook (a close or Cmd-Q becomes `quit`; the window closes on `Exit`), App Nap and the user guide search |
| `build.rs` | One call to [`tagapp-shell-build`](../../../libraries/tagapp-shell-build-rs/README.md), with the `libtagcore_c` rpath when the `sqlitelog` feature is on: stages `ui/` and `host/ui-kit/` for Tauri and writes the shared capabilities (dialogs, opener, window title) |
| `tauri.conf.json` | The window and the identifier |
| `Cargo.toml` | The `sqlitelog` feature, passed to the core |

### `ui/`: the page

| File | Holds |
| --- | --- |
| `index.html` | The window frame: the menu bar and the root `app.js` renders into |
| `app.js` | Renders the state with Preact and the [UI kit](../../../ui-kit/README.md)'s components: tabs (Configuration, Tag Info, Error Log), status strip, pages, and the generic form (`Panel`, `Controls`, `Radios`, `Field`); builds the menus and popup menu from the `menus` query; shows prompts and sends answers; the progress sheets; keyboard shortcuts |
| `app.css` | Layout only; the look is the UI kit's |
| `mock-engine.js` | A stand-in engine for designing in a browser, with scenarios (`?scenario=`) |
| `screenshots.sh` | The user manual's `tagmonitor` pictures, from the page and the mock |

### The rest

| Path | Holds |
| --- | --- |
| `CMakeLists.txt`, `cmake/Info.plist.in` | The CMake target and per-platform install ([build and packaging](build-and-packaging.md)) |
| `Cargo.toml` | The two crates' manifests; both are members of the host workspace (`host/Cargo.toml`), whose committed `Cargo.lock` release builds use |
| `design/` | This page, the contract, packaging, adding a tag type |

## How a command travels: Start

1. The page's Start button (or Tag ▸ Start) sends `command("start")`.
2. `Monitor::command` finds the command in `ALL_COMMANDS` and runs it only if
   `availability` (`commands.rs`) enables it now.
3. `start_with_checks` asks `startchecks.rs` which checks fail. If any do, it
   queues a `StartAnyway` prompt and stops there.
4. The page shows the prompt (once, by id) and answers
   `answer {id, button: "start"}`; `Monitor::answer` takes the prompt from
   the toolkit's queue (`Prompts::answer`, which ignores a stale id) and
   calls `start`.
5. `start` asks `ConfigEditor::get_config` for what the form would send and
   sends `TagCmd::Start` to the tag thread.
6. The tag thread calls `Tag::start` and reports `Report::StartSent` (with the
   tag's message if the call failed), then reads a status.
7. `Monitor::report` records the start in the `MonitorModel`. Each later
   status goes through `MonitorModel::apply_status`, which settles the start
   once the tag reaches RUNNING or CONFIGURED (`StartSucceeded`), or reports
   `StartFailed` after 7 s, which the monitor turns into an alert.
8. After each message the loop rebuilds the view state (`view.rs`) and sends
   it if it changed; the page redraws.

A prompt that needs more than one answer carries its continuation:
`Unsaved(After)` runs the `After` once the user saves or discards, so Open,
Read, New and Quit all pass through the same unsaved-changes question.

## How a form edit travels

1. The page sends `set_field {id: "adxl.range", value: 1}`.
2. `ConfigEditor::edit` passes it to `ConfigForm::edit`, which offers it to
   each shown panel; `Adxl::edit` checks the button and runs `range_clicked`,
   which re-limits both thresholds (`DoubleSpin::set_range` clamps them), as
   the Qt panel's slot does.
3. The edit withdraws approval; `is_modified` compares what the form would
   send now with what it sent just after loading.
4. The next view state carries the clamped values; the page shows them.

## Where to change what

| To change | Edit | Then check |
| --- | --- | --- |
| When a command is enabled | `model/commands.rs` | `tests/oracles.rs`; update `tests/data/action-states.txt` |
| A menu label, tooltip or order | `model/menus.rs` | `tests/core_check.rs` against `tests/data/menus.txt` |
| A start check | `model/startchecks.rs` | `tests/oracles.rs`; update `tests/data/start-checks.txt` |
| What a status means (test, start, erase) | `model/monitormodel.rs` | `tests/core_check.rs` |
| A configuration panel's rules | `model/configform/` (the panel's file) | `tests/config_probe.rs`; bless an intended change ([test data](../core/tests/data/README.md)) |
| A tag type | see [adding a tag type](adding-a-tag-type.md) | `tests/panels.rs`, `tests/config_probe.rs` |
| A dialog or what follows it | `PromptKind` and `Monitor::answer` (`engine/monitor.rs`), its JSON in `engine/view.rs`, and `showPrompt` in `ui/app.js`; document it in the contract | run the app, or the mock |
| Something the window shows | `engine/view.rs`, then `ui/app.js`; keep `ui/mock-engine.js` and the contract in step | the mock in a browser |
| The status poll or quiet periods | `engine/tagthread.rs` | `examples/session_check.rs` on a tag |
| Download | `engine/download.rs`; the file format is the C++ writer's | `examples/session_check.rs` |

## Keeping in step with qtmonitor

Two Tag Monitors ship. They are held to the same behaviour by qtmonitor's own
test files, which the Rust tests read in place (`host/applications/qtmon/test/`):
`action-states.txt`, `start-checks.txt`, `menus.txt`, the probe `cases/` and
`golden/`. A change to qtmonitor's behaviour updates those files in the same
commit, and the Rust port then fails until it is changed to match. Deliberate
differences are listed in the [contract](ui-engine-contract.md#deliberate-differences-from-qtmonitor).

## Checking a change

```sh
cd host/applications/tagmonitor-rs
cargo test                                   # every check above but the hardware one
cargo clippy --workspace --all-targets       # no warnings, documentation included
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items
open ui/index.html                           # the page against the mock
```
