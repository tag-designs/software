---
type: readme
status: historical
summary: qtmonitor's own test tools (the configuration probe runner, compare.py, the core and session checks, and the case generator); the cases, goldens and tables they produced now belong to Tag Monitor.
---

# qtmonitor test tools (retired)

qtmonitor is retired: only the Rust Tag Monitor is developed and released.
The data these tools produced -- the configuration probe's cases and goldens,
`expected-differences.md`, and the command, start-check and menu tables --
moved on 2026-12-06 to
[`host/applications/tagmonitor-rs/core/tests/data/`](../../tagmonitor-rs/core/tests/data/README.md),
where Tag Monitor's own tests check them and its own build regenerates the
goldens.

What remains here is qtmonitor's side of that work, kept for the record:

| File | What it was |
| --- | --- |
| `probe.sh`, `compare.py` | Ran `qtmonitor --config-probe` over the cases and compared result directories |
| `qtmon_core_check.cc`, `qtmon_session_check.cpp` | qtmonitor's core assertions and hardware session check, ported as `core_check.rs` and `examples/session_check.rs` |
| `config_probe_cases.cc` | Generates the probe's cases. Still the only generator; a Rust port is listed in the root `TODO.md` |
