# Ultralight Tags Developer Docs

!!! info ""
    You are in the **software developer** part of [Tag Designs](https://tag-designs.github.io/),
    for people working on the firmware and host software. The high-level
    picture is the project site's
    [System Architecture](https://tag-designs.github.io/design/architecture/).


This site is the browser entry point for understanding and navigating the code.
It is separate from the end-user manuals under `host/docs`, which are packaged
with the host tools.

- [Developer Documentation Index](reference/docs/index.md): every developer
  document, grouped by the code that owns it.
- [Documentation Guide](reference/docs/documentation-guide.md): the document
  types, where each lives, and the front matter that drives this site.
- [API Reference](api.md): Doxygen output for project-owned C and C++ source.
- [Rust Reference](rust.md): rustdoc output for the Rust crates.

The sidebar under **Source Tree** mirrors the repository and is generated from
each document's front matter. The pages are staged from their source locations
during the build; edit the original files in the repository, not the generated
build tree.
