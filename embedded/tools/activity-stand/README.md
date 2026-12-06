---
type: readme
status: current
summary: The activity test stand's Python tools -- the LX-16A servo driver, the motion runner, the end-to-end trial runner, the edge-log reader and the three scoring scripts.
---

# Activity test stand tools

These tools drive the servo activity test stand and score what a tag did. The
procedure is [Activity Test Stand](../../../docs/bench/activity-stand.md), and
the results are in [activity-stand-results.md](../../../docs/bench/activity-stand-results.md).
They moved here on 2026-12-06 from the hardware repository,
`Mechanical/ActivityTestStand/` at `feeb03e`. The stand's mechanical design
stays there, and the run data is in the private data repository.

| Tool | Role |
| --- | --- |
| `lx16a.py` | Driver for the LX-16A bus servo's full protocol: moves, position, voltage and temperature read-back, torque, stored limits. Corrects two errata in the vendor's protocol PDF, which is in the hardware repository. Also a command line (`status`, `move`, `angle`, `watch`, `unload`) |
| `stand_profile.py` | Runs a motion profile -- `still`, `pulses`, `bouts`, `agitate`, `steps`, `gaps`, `nudge`, `blip`, `rock`, `pareto` -- and logs every command plus position, voltage and temperature to CSV in host UTC |
| `run_trial.py` | One detector trial end to end: configuration, `tag-reset`, `tag-start`, the profile, the edge log, the download |
| `edge_log.py` | Dumps SRAM2 from the BitTag edge-log build and decodes its ring of wake records into edges |
| `analyze_trials.py` | Scores a trial's motion against the tag's edges, by profile |
| `analyze_bins.py` | Predicts every activity-log bin from the edges and compares it with the tag's download, in all four formats |
| `analyze_pareto.py` | For power trials, which have no edge log: the tag's 1 s log against the motion's bout schedule |

Run them from this directory; each takes `--help`. They need Python 3 and
`pyserial`. Run files go wherever `--runs` or `ACTIVITY_STAND_RUNS` points,
which is a dataset directory in the data repository.

Two dependencies are older than the rest of this tree:

- `run_trial.py` downloads with the C++ `tag-dwnld -f text`, because
  `analyze_bins.py` and `analyze_pareto.py` parse the retired text format.
- `edge_log.py` dumps SRAM2 with STM32CubeProgrammer.

Porting the download to the Rust `tag-dwnld` (SQLite) and the dump to the
Rust SWD tools is in the root [`TODO.md`](../../../TODO.md).
