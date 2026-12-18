---
name: firmware-release
description: Release tag firmware and put it on field tags. Tag fw-vX.Y, qualify each released image on hardware with tag_release_check.py, program field tags from the release with flash_release.py, and record what went on each tag. Use for a firmware release, qualification, or programming tags for deployment.
---

# Release firmware and program field tags

The procedure is `docs/release/release-procedure.md`. Its sections are
"Order of operations for a firmware release", "Qualifying a release" and
"Programming a tag with a released binary". Host tool releases are its
section 3.

## Rules

- **A field tag is programmed from a release, never from a build tree.**
- **Qualify the released image** (`--skip-build`), not a rebuild.
- **Tagging `fw-vX.Y` publishes a release.** It is the user's decision. Ask
  first, and check that `main` matches `origin/main` and the tree is clean.
- Nothing checks that the board matches the image. Confirm the board's label
  and family with the user before flashing.

## 1. Release

Commit and push, tag `fw-vX.Y`, and let CI build the distributed targets with
their manifests. Download the release archive and unpack it.

## 2. Qualify, once per target that will fly

Set up the bench as the `power-measure` skill says: the Joulescope server
running, the Joulescope app and Tag Monitor closed, and the supply set. Then:

```sh
python3 embedded/tools/flash_release.py <release>/<Tag> --label <board-label> --json <record>.jsonl
python3 embedded/tools/tag_release_check.py --skip-build --target <Tag> --bin-dir <released tools> --use-server ...
```

- `--bin-dir` holds the released command-line tools. IMUTag also needs
  `tag-attach-cycle`, built from the same host code.
- CompassTag needs `--config` and its bounds. See "Before starting".
- Keep the `release-checks/…` directory. Write the release tag and the image
  SHA-256 into it: `results.json` does not name the image.
- Publish the qualification as the procedure's "Publishing the qualification"
  says.

## 3. Program field tags

For each tag:

```sh
python3 embedded/tools/flash_release.py <release>/<Tag> --label <label> --json <record>.jsonl
tag-test
tag-info --json
```

Enter one row per tag in the board database, joining the flash record (image
SHA-256) and `tag-info` (UUID) by hand. The image hash can only be captured
now. The database is kept outside this repository.

## If something fails

Report the failing check's output. Do not relax a bound to pass. A failed
board can be captured with the `debug-tag` skill before it is touched again.
