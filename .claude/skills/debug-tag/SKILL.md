---
name: debug-tag
description: Find out what a tag's firmware is actually doing on the bench, or rescue its data. Covers the SRAM2 scratchpad, GDB over SWD through ST's OpenOCD, current, GPIO markers and the monitor, choosing the one that disturbs least, and capturing a failed or returned tag before anything resets it. Use when a tag misbehaves, will not sleep, or must be read without booting.
---

# Debug a tag

The procedures are in `docs/bench/`:

- `debugging-a-tag.md`: the approaches, what each costs and disturbs, and the
  working GDB configuration.
- `capturing-a-tag.md`: capturing a tag before anything touches it, and
  rebuilding its download.
- `verifying-firmware.md`: proving a change does what it should.

Read the relevant one before touching the tag. Known unfixed defects are in
`TODO.md`.

## First: is there something to preserve?

If the tag failed on the bench, or came back from the field, **capture it
before anything else**:

```sh
tag-capture ...      # holds the core at its reset vector; the firmware never runs
tag-rebuild ...      # turns the capture into the .db3 a download would have written
```

Then decode what was captured, with the scripts in `embedded/tools/`:
`decode_capture.py` (a capture directory's retained state),
`decode_scratchpad.py` (the SRAM2 scratchpad), and `decode_tag_identity.py`
(the identity record, from an image or a capture). `tag_rebuild_check.py`
checks that a capture rebuilds to the same SQLite file as a download.

Any monitor attach (`tag-info`, `tag-reset`, Tag Monitor) boots the firmware.
That clears the reset flags, can rewrite `pState`, and can append to the flash
log. Usage of these tools is in `host/commandline/README.md#tag-capture`. They
are built into `<build>/<Config>/bin/internal`.

## Then choose the approach that disturbs least

In order (`debugging-a-tag.md`, "Choosing an approach"):

1. **SRAM2 scratchpad.** The firmware writes, and the host reads it back later
   with `tag-flash read`. Nearly free.
2. **Joulescope.** Current only, but truthfully. Use the `power-measure`
   skill.
3. **GPIO markers.** Coarse timing. They cost 700 µA if left driven. Know the
   four artefacts in section 4 before believing one.
4. **GDB over SWD.** Shows everything, but costs hundreds of µA while enabled.
   - Use ST's OpenOCD fork: probe-rs and stock OpenOCD do not know the
     STM32U3.
   - Halt the core before attaching GDB.
   - Flash with STM32CubeProgrammer, not OpenOCD: OpenOCD's work area
     overwrites the monitor mailbox.
   - The monitor and OpenOCD share the ST-Link.
5. **The monitor.** The tag never sleeps while it is attached.

The `embedded-debugger` MCP server and skill that `debugging-a-tag.md`
mentions may not be installed. Check before relying on them, and use
`arm-none-eabi-gdb` against OpenOCD's port 3333 otherwise.

## Bus-level questions

A logic analyzer reaches only the prototype boards, whose headers expose the
buses. The hardware site's `hardware/docs/src/prototypes/instruments.md` lists
what each prototype shows, and the `logic-analyzer` skill takes the capture. A
finished tag can be watched only through current and the methods above.

## Rules

- Draw no conclusion from one measurement of a flaky fault. Take three or four
  trials per point.
- Report nothing from a build that failed to compile or flash.
- Do not suppress a tool's output and then interpret its silence.
- Compare `.list` disassembly between builds, never checksums.
- Write findings up as an investigation (`docs/investigations/`, or the
  owner's `design/investigations/`), dated. Raw captures go in the private
  `data/` repository.
