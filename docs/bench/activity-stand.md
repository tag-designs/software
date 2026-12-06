---
type: procedure
status: current
summary: How to run a trial on the servo activity test stand -- the rig, the firmware for detector and power trials, the run directory in the data repository, run_trial.py and stand_profile.py, scoring, and what to record afterwards.
---

# Activity Test Stand

The activity test stand tilts a tag through a scripted motion with an LX-16A
servo. Use it to measure what a tag's accelerometer wake-up detector does
with a known movement, and what the movement costs in current. There are two
kinds of trial:

- **Detector trials** run the BitTag edge-log firmware, which timestamps every
  activity change to 1 ms in SRAM2. `run_trial.py` runs one end to end, and
  `analyze_trials.py` or `analyze_bins.py` scores it.
- **Power trials** run stock firmware under the Joulescope, while
  `stand_profile.py` drives a logged motion. `analyze_pareto.py` compares the
  tag's own log with the motion.

The tools are in [`embedded/tools/activity-stand/`](../../embedded/tools/activity-stand/README.md).
What the first campaign found is in the [results](activity-stand-results.md).
Read the [lessons learned](../investigations/2026-10-activity-stand-lessons.md)
before a new round. The stand's mechanical design is in the hardware
repository, `Mechanical/ActivityTestStand/`.

## The rig

| | |
| --- | --- |
| Tag | On a tag base fixed to the stand's rotor. Give the base cables and Joulescope leads a slack loop along the tilt axis |
| Servo | LX-16A, ID 1, through a BusLinker V3.0 (USB serial, 115200 8N1) |
| Servo supply | 6.0-8.4 V under load. The 7.5 V adapter sags to 4.2 V at swing reversals and stalls the servo; use the replacement supply |

**Serial access on Linux.** The device is `root:dialout`. Add yourself to
`dialout` (then log in again), or for one session run
`sudo setfacl -m u:$USER:rw /dev/ttyACM0`. If the board is passed through to
a VM, release it first.

**Check the servo before a trial:**

```sh
python3 lx16a.py status     # position, voltage, temperature, limits
```

`stand_profile.py` logs the servo's voltage and temperature on every row. It
warns when the voltage leaves 6.0-8.4 V or the temperature reaches 70 °C, and
ends with a summary of the extremes. **Read that summary before trusting a
run.**

## The firmware

| Trial | Firmware |
| --- | --- |
| Detector | The BitTag edge-log build: branch `accel-testing` (`757b1150`, `cc2fb9b9`), built with `BITTAG_EDGE_LOG=1`. It is not on main. Its firmware string ends ", edge log", so `tag-info` shows which image is on the tag |
| Power | The released image of the tag under test, with the configuration being measured |

Flash with the [flashing protocol](../../AGENTS.md#firmware-and-bench-work):
check the supply, record the UUID, erase with the firmware that wrote the
log, flash, then run `tag-test`.

## The run directory

Run files are raw data, so they go in the private data repository, never in
this one. Make one dataset per campaign,
`../data/bench/<date>-<tag>-activity-stand/`, holding `runs/`, a
`README.md` and a `MANIFEST.sha256`, as that repository's README requires.
Point the tools at it:

```sh
export ACTIVITY_STAND_RUNS=../data/bench/2026-12-10-bittag-activity-stand/runs
```

## A detector trial

`run_trial.py` resets and erases the tag, starts it with the ADXL362
settings given, runs the motion (everything after `--` goes to
`stand_profile.py`), reads the edge log over SWD, and downloads the tag's own
log. Every tag tool is retried, because attaches fail intermittently.

```sh
python3 run_trial.py 2026-12-10-act035 --act 0.35 --inact 0.15 --samples 3 \
    -- steps --angles 16.3,18.4 --reps 3 --move-ms 1500
python3 analyze_trials.py $ACTIVITY_STAND_RUNS/2026-12-10-act035
```

The tools need:

| Variable | Default | For |
| --- | --- | --- |
| `TAG_RUST_BIN` | the directory of `tag-start` on `PATH` | `tag-reset`, `tag-start` |
| `TAG_TOOLS_BIN` | a 3.2 C++ tools download | `tag-dwnld -f text`. The analysis reads the retired text format; porting it to the Rust `tag-dwnld`'s SQLite output is in the root `TODO.md` |
| `edge_log.py --programmer` | STM32CubeProgrammer under `~/Software` | the SRAM2 dump |

Reading the edge log attaches, and an attach resets the tag and ends the run.
Read only a run that is over.

## A power trial

Follow [power testing](power-testing.md) first. In particular:
- detach the Joulescope desktop app and Tag Monitor;
- hold `joulescope_server.py` open;
- set and confirm the tag's supply (2.5 V for an L432 tag) before connecting
  it.

Then start the tag, start the motion, and measure while it runs:

```sh
python3 stand_profile.py pareto --duty 0.2 --seed 1 --angle 30 --move-ms 600 \
    --minutes 44 -o $ACTIVITY_STAND_RUNS/<name>-stand.csv &
python embedded/tools/joulescope_measure.py --use-server --duration 1200 --window 0.5
```

Take two windows that agree, after the tag has settled. When the motion ends,
stop the tag and download its log, then compare the log with the motion:

```sh
python3 analyze_pareto.py $ACTIVITY_STAND_RUNS/<name>
```

The 2026-10-29 campaign scripts in the data repository
(`bench/2026-10-28-bittag-activity-stand/runs/2026-10-29-p*.sh`) are complete
examples. They use the stand's old paths.

## Afterwards

1. Write the dataset's manifest (`tools/manifest.py write <dataset>` in the
   data repository), and record the conditions in its README: tag, UUID,
   firmware, supply, servo supply and dates.
2. Add a dated entry to the [results](activity-stand-results.md), naming the
   dataset and the runs.
3. If a figure that an endurance file models changed, such as the cost of a
   bout, update that file in the same commit
   ([endurance estimates](../shared/design/proposals/configuration-endurance-estimates.md)),
   and regenerate the user manual's run-time tables with
   `ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables`.
