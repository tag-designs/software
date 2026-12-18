---
name: power-measure
description: Measure a tag's current with the Joulescope (JS320) through its base, using joulescope_server.py and the qualification tools in embedded/tools, and record the result. Use after a firmware change to boot, sleep, the state machine or power sequencing, when checking a run-time figure, or when qualifying a release.
---

# Measure a tag's current

The procedure is `docs/bench/power-testing.md`. Read it before the first
measurement in a session. Each target's window, thresholds and configuration
are in the plan it links. `docs/bench/verifying-firmware.md` says when a
measurement is required and how to bisect one that is wrong. The hardware
site's `hardware/docs/src/prototypes/instruments.md` shows where the Joulescope
connects (`J1` on every base).

## Rules that are easy to break

- **Run one `joulescope_server.py` for the whole session**, and pass
  `--use-server` to every tool that offers it. Opening and closing the
  instrument per run wedges it, or leaves the tag unpowered. Do not change the
  statistics window on a running server.
- **Close the Joulescope desktop app and Tag Monitor.** Do not use the
  `joulescope-js220` MCP server: it holds the instrument and does not drive a
  JS320.
- **Set and confirm the supply before connecting the tag**, and record the
  voltage with every number.
- **Flash with `mode=UR`, and measure after an attach and a clean detach**,
  not from a cold boot.
- **Read `charge/time`, never the window mean.** Use windows that hold a whole
  number of the target's repeating unit, and take two or more that agree.
- **Leave the range on auto**, and check that it is.
- **Distrust a surprisingly low reading** as much as a high one.
- If a probe reports `Unable to get core ID`, check that the server's range
  mode is not 0 (sense path open, tag unpowered) before suspecting the tag.

## Commands

Run from `software/`, with a Python that can import `pyjoulescope_driver`
(set `JOULESCOPE_PYTHON` or pass `--measure-python`):

```sh
<python> embedded/tools/joulescope_server.py --start &
embedded/tools/joulescope_server.py --status
embedded/tools/tag_lifecycle_check.py --use-server ...     # the default after a firmware change
embedded/tools/joulescope_measure.py --use-server --duration <s> --repeat 2   # one state, by hand
embedded/tools/joulescope_server.py --stop
```

`tag_release_check.py` qualifies an image (the `firmware-release` skill).
For PresTag, `prestag_mkconfig.py` writes a test configuration,
`prestag_check_download.py` checks a downloaded log's structure and values,
and `prestag_power_model.py` fits the Shutdown-regime current law.
`tag_attach_storm.py` and `power_experiment.py` are described in section 6 of
the procedure. Check each tool's `--help` for the target's bounds.

## Gate and report

- Report no number from a build that failed to compile or flash. Check for no
  `error:` and for "download complete".
- Do not relax a failing bound to make a run pass without first showing the
  bound is wrong.
- For every session, record what section 7 of the procedure lists: the
  commit, whether the tree was dirty, the target, the board and UUID, the
  supply, and the windows.
- Results go in the target's `power-results.md`, which is append-only.
- A measured change to a modelled figure also means updating the target's
  `endurance.toml` (the `runtime-tables` skill).
- Bench recordings belong in the private `data/` repository, not here.
