---
name: runtime-tables
description: Regenerate the tag run-time (endurance) tables after an endurance.toml, cell or configuration change (the Tag Monitor manual's tables and endurance-tables.json, which the user guide publishes and both sites render). Use when manual_tables tests fail or a target's power figures change.
---

# Regenerate the run-time tables

The design is `docs/shared/design/run-time-estimates.md`. Read its sections
"The user manual" and "How it stays in step" for what each file holds and
what triggers an update.

## Sources and outputs

- **Sources:** `embedded/tags/<target>/endurance.toml` (one per configured
  target) and `embedded/tags/common/cells.toml`.
- **Outputs, both committed:**
  - the tables between the `endurance-table` markers in
    `host/docs/src/apps/tagmonitor.md`;
  - `host/docs/src/data/endurance-tables.json`, published at
    `https://tag-designs.github.io/software/user/data/endurance-tables.json`.
    The hardware site's tag pages and the project site's family pages render it
    with `endurance_table()`.

## Steps

From `software/host/`. Cargo writes a `target/` directory, so set
`CARGO_TARGET_DIR` to a build directory outside the source tree, in the same
command, as the user's instructions require:

```sh
CARGO_TARGET_DIR=<build-dir>/cargo ENDURANCE_MANUAL_BLESS=1 cargo test -p tagcore --lib manual_tables
CARGO_TARGET_DIR=<build-dir>/cargo cargo test -p tagcore --lib endurance::
```

The second command must pass without the bless variable. It also checks that
every configured target has an endurance file, and that every tag type has a
`default_for_type` target.

## Check the readers

Renaming a target, or removing its `[[manual]]` rows, breaks the sites that
render it. Build both against the local file before publishing:

- **Project site:** the `site-check` skill, with `ENDURANCE_TABLES` set to
  this repository's `host/docs/src/data/endurance-tables.json`.
- **Hardware site:** from `hardware/docs`, build with the same variable set.

Then update `docs/index.md` if a document changed (`docs/tools/docs.py --root
. check`).

## Publish

Software before the project site. Use the `publish` skill.
