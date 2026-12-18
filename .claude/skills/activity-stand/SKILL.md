---
name: activity-stand
description: Run and score trials on the servo activity test stand. Detector trials use the BitTag edge-log firmware with run_trial.py and analyze_trials.py or analyze_bins.py; power trials use stock firmware under the Joulescope with stand_profile.py and analyze_pareto.py. Use when measuring a tag's accelerometer wake-up detection or the current cost of activity.
---

# Activity test stand

The procedure is `docs/bench/activity-stand.md`. The tools are in
`embedded/tools/activity-stand/`, with a README. Read the lessons learned
(`docs/investigations/2026-10-activity-stand-lessons.md`) and the previous
results (`docs/bench/activity-stand-results.md`) before a new round. The
stand's mechanical design is in `hardware/Mechanical/ActivityTestStand/`.

## Where the data goes

Runs are raw data. They go in the private `data/` repository, never here:

```sh
export ACTIVITY_STAND_RUNS=../data/bench/<date>-<tag>-activity-stand/runs
```

One dataset per campaign holds `runs/`, a `README.md` and a
`MANIFEST.sha256` (written with `tools/manifest.py write` in the data
repository).

## A detector trial

```sh
python3 embedded/tools/activity-stand/run_trial.py <run-name> --act <g> --inact <g> --samples <n> -- <stand_profile args>
python3 embedded/tools/activity-stand/analyze_trials.py $ACTIVITY_STAND_RUNS/<run-name>
```

- `run_trial.py` resets, erases and starts the tag, runs the motion, reads
  the SRAM2 edge log, and downloads the tag's log.
- Reading the edge log attaches, which resets the tag. Read only a run that
  is over.
- Set `TAG_RUST_BIN`, `TAG_TOOLS_BIN` and the programmer as the procedure's
  table says.

## A power trial

Use the `power-measure` skill's set-up first: Joulescope server, supply
(2.5 V for an L432 tag), and no Tag Monitor. Then run `stand_profile.py`
with the motion in the background, and `joulescope_measure.py --use-server`
while it runs. Take two windows that agree. Then download the tag's log and
score it with `analyze_pareto.py`.

## Afterwards

Write the dataset's manifest and README: tag, UUID, firmware, supply, servo
supply, dates. Add a dated entry to `activity-stand-results.md`. A change to a
detector default or a run-time figure also means updating the target's
`endurance.toml` (the `runtime-tables` skill).
