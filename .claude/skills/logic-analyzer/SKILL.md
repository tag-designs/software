---
name: logic-analyzer
description: Capture and decode a prototype board's SPI, I2C and GPIO traffic with the Saleae logic analyzer (Logic 2), using embedded/tools/saleae_capture.py, and record the capture. Use when a driver, a power-gating sequence or a suspected wiring fault has to be seen on the bus. Prototype boards only; a finished tag cannot be probed.
---

# Watch a prototype's buses with the Saleae

The procedure is `docs/bench/logic-analyzer.md`. Read it before the first
capture in a session. The hardware site's
`hardware/docs/src/prototypes/instruments.md` lists what each prototype brings
out to its headers. On a finished tag, use the `debug-tag` skill instead.

## Rules that are easy to break

- **Prototype boards only.** A finished tag exposes only power and SWD.
- **Ground before any signal lead.** Set the threshold to the board's I/O
  supply (Logic Pro: 1.2, 1.8 or 3.3 V), and sample at four times the fastest
  clock or more.
- **Write a channel map before capturing**, with the schematic's net names
  (from the board's contract or `embedded/boards/<board>/hardware.md`), and
  check it with `--dry-run`. Ask the user which lead is on which net: never
  guess the wiring.
- **Check each SPI part's mode against its datasheet.** A wrong mode decodes
  into plausible nonsense, without an error.
- **The debugger and Tag Monitor keep the tag awake.** Detach both unless they
  are part of what is being watched.
- **Three or four captures of a flaky fault**, not one.
- **Suspect a probe lead first** when a fault disappears with the analyzer
  attached.

## Commands

Run from `software/`, with a Python that has `logic2-automation` installed.
Make its venv on the external disk.

```sh
<python> embedded/tools/saleae_capture.py --list-devices          # add --launch if Logic 2 is not open
<python> embedded/tools/saleae_capture.py --map <map.json> --out <dir> --duration 1 --dry-run
<python> embedded/tools/saleae_capture.py --map <map.json> --out <dir> --duration 2 --note "<image>, <label>"
<python> embedded/tools/saleae_capture.py --map <map.json> --out <dir> --trigger <NET>:rising --after 0.05 --timeout 60
```

Connecting needs Logic 2's automation server turned on (Preferences,
Automation, port 10430). Otherwise pass `--launch`, after the user has quit
Logic 2. `--simulation` uses Logic 2's simulated analyzers to test the tool
without hardware. Their signals are random, so they decode to nothing.

## Gate and report

- Report decoded traffic only from a capture whose `capture.json` names the
  analyzer, the rate, the threshold and the firmware image (in `--note`).
- Captures go under `data/bench/<date>-<board>-<topic>/`, in the private
  `data/` repository. Copy nothing from them into a public repository.
- Write findings up as a dated investigation. Retype the transactions that
  matter as a table, and give the capture's path in `data/`.
- A wiring fault found this way is also recorded against the board in
  `hardware` (the `design-review` skill's accepted-findings file, or its
  `TODO.md`).
