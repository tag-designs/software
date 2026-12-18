---
type: procedure
status: current
summary: Watching a prototype board's buses with the Saleae logic analyzer -- what it can reach, wiring and threshold, the channel map, timed and triggered captures with saleae_capture.py, using it beside the Joulescope, and where captures and findings go.
---

# Logic Analyzer

Use the Saleae when the question is what a driver actually puts on the bus:
the transactions, the chip selects, the interrupt and data-ready timing, and
when a power-gated rail comes up. The hardware site's
[Measuring and Debugging](https://tag-designs.github.io/hardware/prototypes/instruments.html)
explains why only a prototype can be watched this way: a finished tag exposes
nothing but power and SWD on its pogo pads. On a finished tag, use the
approaches in [Debugging a Tag](debugging-a-tag.md) instead.

A capture is taken with
[`saleae_capture.py`](../../embedded/tools/saleae_capture.py), which drives
Logic 2 through its automation interface. The tool runs the protocol decoders,
saves the capture so it can be opened in Logic 2, and records how it was taken.
Taking every capture the same way is what makes two of them comparable, so
use the tool even when the Logic 2 window is open beside it.

## 1. Set up

1. **Logic 2** (2.4 or later) on the bench Mac, and a Python with the
   automation client:

   ```sh
   python3 -m venv <venv> && <venv>/bin/pip install logic2-automation
   ```

2. **Let the tool reach Logic 2**, in one of two ways:
   - **Connect to a running Logic 2.** Turn on Preferences, Automation, "Enable
     automation server" (port 10430). The Logic 2 window then shows each
     capture as it is taken.
   - **Pass `--launch`.** The tool starts its own Logic 2 and closes it
     afterwards. Quit any Logic 2 that is already open first: two cannot share
     the analyzer.
3. **Check that the analyzer is seen:**

   ```sh
   <venv>/bin/python embedded/tools/saleae_capture.py --list-devices
   ```

   The device id it prints is what `--device` takes when more than one
   analyzer is connected.

## 2. Wire the board

1. **Ground first.** Connect at least one analyzer ground to the prototype's
   ground before any signal lead. When the Joulescope powers the board as well,
   both instruments share that ground (section 5).
2. **Use the prototype's 1×17 headers.** The breakout base brings out `PA0` to
   `PA15`, `PB0` to `PB15`, `NRST`, `boot0`, `clkout` and the RTC's `rtc_scl`
   and `rtc_sda`. The hardware page lists what each prototype puts on them.
3. **Name each lead by its net**, as the board's contract lists it
   (`https://tag-designs.github.io/hardware/data/contracts/<key>.json`, or the
   board's `hardware.md` in `embedded/boards/<board>/`). The channel map below
   records the wiring, so a capture can be read without asking who wired it.
4. **Set the threshold to the board's I/O supply.** A Logic Pro analyzer takes
   1.2, 1.8 or 3.3 V; set the one that matches the rail the processor's I/O
   runs from, which the schematic shows (the 1.8 V breakout base needs 1.8).
   The other Saleae analyzers have a fixed threshold, so leave it unset for
   them.
5. **Sample at least four times the fastest clock** on an enabled channel.
   The default is 50 MS/s. Logic 2 rejects a rate the analyzer cannot sustain
   with that many channels enabled; enable fewer channels to go faster.

A probe lead is a load. A lead on a high-impedance line, such as a pull-up
strap or an open-drain interrupt with a weak pull, can change what that line
does. If a fault goes away when the analyzer is attached, suspect the lead
before the firmware.

## 3. The channel map

Write one JSON file per wiring. Its nets are the schematic's names, and each
decoder names the nets it reads:

```json
{
  "board": "UIUCBreakout",
  "threshold_volts": 1.8,
  "channels": {"0": "ACCEL_SCK", "1": "ACCEL_MOSI", "2": "ACCEL_MISO",
               "3": "ACCEL_CS", "4": "LPS_PWR", "5": "LPS_RDY"},
  "analyzers": [
    {"type": "SPI", "label": "accel", "Clock": "ACCEL_SCK",
     "MOSI": "ACCEL_MOSI", "MISO": "ACCEL_MISO", "Enable": "ACCEL_CS"}
  ]
}
```

- **Decoder types and settings are Logic 2's own:** `SPI` (`Clock`, `MOSI`,
  `MISO`, `Enable`), `I2C` (`SCL`, `SDA`), `Async Serial` (`Input Channel`,
  `Bit Rate (Bits/s)`).
- **Name the nets, not the channel numbers.** The tool turns each net into its
  channel number. Any other setting the decoder accepts, such as
  `"Bits per Transfer"` or `"Clock Phase"`, is passed to Logic 2 unchanged.
- **Check the SPI mode against the part's datasheet.** Logic 2's default SPI
  decoder is mode 0 (clock idle low, sampled on the leading edge), with an
  active-low enable. A part that uses another mode decodes into nonsense
  without reporting an error. The datasheets are indexed in
  `hardware/BoardDesigns/libraries/datasheets/index.toml`.
- **Check the map before wiring a session's worth of captures:**

  ```sh
  saleae_capture.py --map uiuc.json --out x --duration 1 --dry-run
  ```

  This prints the channels and the decoder settings without touching the
  analyzer.

## 4. Take a capture

Set `--out` to a new directory under the private data repository, named
`data/bench/<YYYY-MM-DD>-<board>-<topic>/<capture>`. The tool refuses a
directory that already exists.

```sh
# A fixed window, from now.
saleae_capture.py --map uiuc.json --out <dir> --duration 2 --note "<image commit>, <label>"

# Wait for an event, and keep 50 ms after it and 10 ms before it.
saleae_capture.py --map uiuc.json --out <dir> --trigger LPS_PWR:rising --after 0.05 --before 0.01
```

- **Trigger on the event you are asking about.** Good triggers are the
  power-gating line coming up (`LPS_PWR`, `FLASH_PWR`), the chip select going
  low (`ACCEL_CS:falling`), or a data-ready line. A trigger that never comes
  blocks the tool, so pass `--timeout` for an event that might not happen.
- **Raise a spare pin when there is no natural event.** Driving a GPIO marker
  (section 4 of [Debugging a Tag](debugging-a-tag.md#4-gpio-markers)) and
  triggering on it pins down a firmware event in time. The same hazards apply:
  a marker left driven against a pull-up costs about 700 µA.
- **Attach the debugger or the monitor only if that is what you are
  watching.** Both keep the tag awake, so the sleep-path traffic you came to
  see may never happen.
- **Take three or four captures of a flaky fault.** One capture of an
  intermittent fault settles nothing.

The tool writes into `<dir>`:

| File | Holds |
| --- | --- |
| `capture.sal` | The whole capture, to open in Logic 2 (File, Open Capture) |
| `<label>.csv` | Each decoder's frames, with times and bytes in hex |
| `digital.csv` | Every edge on every channel, with `--raw` |
| `map.json` | The channel map used |
| `capture.json` | When, which analyzer, sample rate, threshold, trigger, the software commit (and whether its tree was dirty), and `--note` |

`--note` is the only place the firmware image and the board's label are
recorded, because the tool cannot ask the tag. Give both.

## 5. With the Joulescope

The Joulescope powers the board through the base's `J1`. The analyzer watches
the headers. The two instruments have no common clock, so correlate them
through a signal that both can see. A power-gating line is such a signal: it
appears on the analyzer as an edge and in the current trace as a step. Start
the Joulescope recording first, then trigger the analyzer on that line. Follow
[Power Testing](power-testing.md) for the Joulescope side, including keeping
Tag Monitor and the Joulescope desktop app closed.

## 6. Record what you found

- **The capture directories stay in the private `data/` repository.** Copy
  nothing from them into this repository, not even an excerpt.
- **Write the finding up as an investigation**: dated, in
  `docs/investigations/` or the owning code's `design/investigations/`. Give
  the capture's path in `data/`, the map, and the decoded transactions that
  matter, retyped as a short table.
- **When a capture shows a wiring fault rather than a firmware one**, such as
  `tag-breakout-l432v2`'s crossed RTC lines, record it against the board in
  the hardware repository as well (its `.kicad-happy.json` or `TODO.md`).

`saleae_capture.py` has been run only against Logic 2's simulated analyzers,
whose random signals give framing errors but no decoded bytes. The first
capture from a real board should confirm that each `<label>.csv` carries the
decoded data columns.
