---
name: txt-log
description: Convert an old BitTag or PresTag text log (.txt) to SQLite (.db3) with tag-txt-import, check the conversion, and open it in Tag View. Use when the user has an old .txt log to read, plot or analyse.
---

# Convert and view an old text log

The user guide's page `host/docs/src/cli/tag-txt-import.md` describes the
tool, the five generations of the text format, and the report. The SQLite
format is `host/docs/src/reference/sqlite-logs.md`.

## Keep the data private

Logs are recordings from real deployments. Read them where they are, and
write the `.db3` beside the `.txt` (or where the user says). Never copy a log,
an excerpt, coordinates or a site name into a public repository: the
`tag-designs` repositories are public, and recordings belong in the private
`data/` repository.

## Find the tools

`tag-txt-import` is C++. It is built by the host CMake build and installed
with the other command-line tools; there is no Rust version. Tag View is
`tagview`. Look in the host build's `bin/` (or `Release/bin/`), or in an
installed `tag_tools/bin/`. If neither exists, build the host tools as
`README.md` describes, in a build directory outside the source tree.

## Convert

```sh
tag-txt-import <log>.txt -o <log>.db3 --report <log>.report.json
```

- Success prints one line: the variant letter, the number of records, and
  "round trip passed". Quote that line to the user.
- On failure no `.db3` is written, and the message names the first line that
  differed. Report it. Do not use `--keep-failed` output for analysis.
- Variant **A** (2019–2020 RTCv4 logs) is translated without a round-trip
  check. Say so when reporting.
- Files that are not logs (notes, macOS `._` files) are refused and skipped.
- For a folder, see "Converting a folder" in the tool's page.

## View

```sh
tagview <log>.db3
```

Tag View opens the file named on its command line. It only reads it. Check
the **File Info** tab for the tag type and what the log holds, then the
**Plot** tab. The user guide's `host/docs/src/apps/tagview.md` describes both.

## Analyse

To compute from the data, read the `.db3` with SQLite as
`sqlite-logs.md` describes. Leave the original `.txt` unchanged.
