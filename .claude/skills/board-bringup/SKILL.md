---
name: board-bringup
description: Bring up firmware for a new or revised tag or base board. Create the board directory (pin customization JSON, CMake board target, generated board files) from the hardware's contract, check it against the schematic, and add the tag or base target that uses it. Use when hardware hands over a new board.
---

# Bring up a board in the firmware

The owning documents are:
- `embedded/boards/tools/README.md`: the customization JSON, `fmpp`, the CMake
  pattern, and "Checking a board against its hardware";
- `embedded/boards/README.md`: the board inventory and build checks;
- `embedded/tags/README.md` and `embedded/bases/README.md`: firmware targets.

`hardware/BoardDesigns/breakout-prompt.txt` is an example of the hand-over
this skill starts from.

## 1. Get the board's facts from hardware

- The board's contract: `hardware/docs/src/data/contracts/<key>.json`, or the
  published copy. If the design has none, use the `board-contract` skill
  first: add it to `contracts.toml` and generate it.
- The pin map with alternate functions: `stm32_pinmap.py`, from the board's
  directory in `hardware` (see that repository's `AGENTS.md`).
- The parts and their datasheets: listed in the contract.

Ask the designer about any pin whose intent the net name does not make clear,
such as a direction control, an enable that must be high, or a clock into
LSE bypass.

## 2. Create the board directory

- Copy the nearest board directory in `embedded/boards/` that uses the same
  processor family. Set `board_name`, `board_id` and the processor metadata in
  `cfg/board-customizations.json`.
- Name each pin after its schematic net. Configure unused pins analog with no
  pull. Set standby pulls where the board needs them (the
  `IMUTagNandv2/standby-pins.md` pattern).
- Add the board's `CMakeLists.txt` (`generate_configured_board_files()`),
  then its `add_subdirectory` in `embedded/boards/CMakeLists.txt`.
- Add `hardware.json` naming the contract. Run the check and write
  `hardware.md`:

  ```sh
  BOARD_CONTRACTS=../hardware/docs/src/data/contracts \
    python3 embedded/boards/tools/check_board_contract.py --write embedded/boards/<board>
  ```

  Resolve every error and warning, or accept it with a reason.

## 3. The firmware target

- A tag: a directory in `embedded/tags/` with its `project.mk`,
  `CMakeLists.txt` (`add_embedded_target`, `add_dependencies` on the board
  target), `inc/custom.h`, and an `endurance.toml`. The host tests require
  one for every configured target.
- A base: follow `embedded/bases/README.md`. The base's SWD implementation
  and clock follow the nearest base with the same processor.

Configure and build in a build directory outside the source tree whose path
has no spaces (fmpp fails on one):

```sh
cmake -S . -B <build-dir> -DBUILD_HOST=OFF -DBUILD_HOST_DOCS=OFF -DBUILD_EMBEDDED=ON
cmake --build <build-dir> --target <target>
```

A distributed target commits its generated board files (configure with
`-DREGENERATE_SOURCES=AUTO`). See `docs/build/firmware-reproducibility.md`.

## 4. Prove it on the bench

Flash it, attach with `tag-info` or `tag-test`, then use the `debug-tag` and
`power-measure` skills. Add the board to the tables in the boards tools
README and the boards README. Regenerate `docs/index.md` with
`docs/tools/docs.py index`.
