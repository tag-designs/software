---
type: procedure
status: current
summary: Where each kind of developer document lives, the front matter it carries, and how the index and portal are generated.
---

# Developer Documentation Guide

Every developer document has exactly one **type**, lives in the place that type
belongs, and carries front matter saying what it is. The index, the portal
sidebar and the portal's staging list are all generated from that front matter
by [`docs/tools/docs.py`](tools/docs.py), so there is no list to keep in sync by
hand.

This guide covers Markdown. API contracts are documented in Doxygen comments;
the standard for those is in [AGENTS.md](../AGENTS.md#documentation-standards-c--c--cmake).

## Document types

Most documents that read as stream of consciousness are two or three of these
types in one file. Split them.

| Type | Answers | Tense | Lifecycle | Where it lives |
| --- | --- | --- | --- | --- |
| `readme` | What is here, how do I build and use it | Present | Edited in place, always current | `README.md` next to the code |
| `design` | How it works now, and why | Present | Rewritten when the code changes; no history inside | `design/` next to the owning code |
| `decision` | What was chosen, what was rejected, the evidence | Past | Written once, then frozen; superseded rather than edited | [`docs/decisions/`](decisions/), numbered |
| `proposal` | What is planned but not built | Future | Becomes a `design` doc and a `decision` when built; marked `historical` or deleted if dropped | `design/proposals/` next to the owner |
| `investigation` | What was measured or tried while chasing a fault | Past, dated | Append while open, then `closed` with a link to the decision or fix | `design/investigations/` next to the owner, or [`docs/investigations/`](investigations/) when cross-cutting |
| `procedure` | How to do a repeatable task | Imperative | Edited in place | [`docs/bench/`](bench/), [`docs/release/`](release/), or the owning tool's README |
| `results` | Raw measurements with the build and conditions | Past, dated | Append-only | Beside the procedure that produced them |
| `worklist` | What is still open | Present | Items deleted when done, never struck through | The one root [`TODO.md`](../TODO.md), in the owning directory's section |
| `index` | A list of other documents | — | Generated | [`docs/index.md`](index.md) |

## Rules

1. **A design doc describes the shipped system only.** "We first tried X" goes
   to a decision record or an investigation, and the design doc keeps a
   one-line link to it.
2. **The first paragraph states the current answer**, for example "Terminal
   sleep is Stop 3; Standby is not used on U375."
3. **One fact, one home.** Link rather than restate. Measured numbers live in a
   `results` log; other documents quote them with a link.
4. **Lowercase, hyphenated file names.** `README.md`, `TODO.md` and the
   generated `BUILD_SOURCES.md` are the only exceptions.
5. **Platform before family before target.** Behaviour shared by every tag on
   an MCU belongs under `embedded/tags/common/`; a family's `design/` holds only
   what the family does differently; a target gets its own `design/` only when
   it has forked from its family.
6. **The user manual is separate.** `host/docs/src/` is packaged for end users
   and has its own MkDocs site. Developer material does not go there.

## Front matter

Every developer document starts with:

```yaml
---
type: design            # one of the types above
status: current         # see below
summary: One sentence saying what a reader gets from this document.
---
```

| Status | Meaning |
| --- | --- |
| `current` | Describes the tree as it is |
| `proposed` | A proposal not yet built |
| `accepted` | A decision record in force |
| `superseded` | Replaced; add `superseded-by: <path>` |
| `open` | An investigation still in progress |
| `closed` | An investigation finished |
| `historical` | Kept for the record; do not quote it as current |

Optional fields: `title` (overrides the first heading in the index),
`superseded-by`, and `last-verified` (a commit at which the document was last
checked against the code).

## Where cross-cutting documents go

`docs/` holds only material with no single owning directory:

| Directory | Holds |
| --- | --- |
| [`docs/architecture/`](architecture/) | How the host, the tags and the data fit together |
| [`docs/shared/`](shared/) | Contracts both host and firmware depend on: `proto/`, `include/`, log formats, the monitor protocol |
| [`docs/build/`](build/) | The build and reproducibility model |
| [`docs/release/`](release/) | Qualifying, programming and publishing a release |
| [`docs/bench/`](bench/) | Hardware procedure: verifying a change, power testing, debugging, capturing a tag |
| [`docs/decisions/`](decisions/) | Numbered decision records, `NNNN-short-title.md` |
| [`docs/investigations/`](investigations/) | Cross-cutting investigations, `YYYY-MM-short-title.md` |

Everything else lives next to the code it describes.

## What belongs on the project site instead

The project site, <https://tag-designs.github.io/>, published from the
`tag-designs.github.io` repository, carries what the tags are, the tag
families for users, and the steps for building and deploying tags. This
repository's two sites link to those pages rather than repeat them:

- The user guide (`host/docs/`) documents each tool field by field, and the
  file formats. The steps of a deployment, which use several tools, are on the
  project site's Use pages.
- Measured figures stay here, in design documents and endurance files. The
  project site renders the run-time tables from
  `host/docs/src/data/endurance-tables.json`, so a change to an endurance file
  reaches it with no hand edit. Renaming a target that has a table breaks
  that site's build until its page is changed to match.

The project site's README has the
[ownership table](https://github.com/tag-designs/tag-designs.github.io#which-site-a-page-belongs-on)
for all three sites.

## Commands

```sh
docs/tools/docs.py check    # front matter, names, relative links, index freshness
docs/tools/docs.py index    # regenerate docs/index.md after adding or retitling a document
cmake --build <build-dir> --target developer_docs   # build the portal
```

Link to source files, scripts and other documents with ordinary relative
links; `check` verifies they resolve in the repository. When the portal is
built, a Markdown page a developer document links to (a user-manual page, say)
is published with it, and links to files the portal does not publish (sources,
scripts, JSON) are pointed at the file on GitHub's `main` branch.

Run `check` before committing a documentation change. Adding a document needs
nothing more than its front matter and `docs.py index`: the portal stages every
document `docs.py list` reports and builds its sidebar from the same data.

## The other repositories

The `hardware` repository and the project site (`tag-designs.github.io`) use
the same front matter, checked and indexed by this same script. Each has a
`docs-config.json` at its root that sets what this repository hard-codes:
which paths are documents, extra types (`page` for a published site page,
`review` for a board design review), defaults (a published page gets `type:
page` and `status: current`, so it needs only the `description` MkDocs already
reads, which serves as its summary), the index's location and groups, and
whether file names must be lowercase. The settings are described in
`load_config()` in [`docs.py`](tools/docs.py). From a sibling checkout:

```sh
../software/docs/tools/docs.py --root . check    # in hardware or tag-designs.github.io
../software/docs/tools/docs.py --root . index    # regenerates its docs-index.md
```

Their CI fetches this script from `main` and runs `check`, so a change to the
script must keep working for them; run `check` in all three before
publishing one.

To search every repository at once, `catalogue` lists their documents
together, one a line: path, type, status, title and summary, tab-separated.

```sh
software/docs/tools/docs.py catalogue software hardware tag-designs.github.io
```
