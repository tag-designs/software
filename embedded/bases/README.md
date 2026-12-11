---
type: readme
status: current
summary: Layout, CMake shape and descriptions of the base and programmer board firmware targets -- MCU, board and SWD implementation of each.
---

# Embedded Bases

`embedded/bases` contains firmware targets for base and programmer boards.
These targets use generated board files from `embedded/boards`, shared base
support from `embedded/bases/common`, and ChibiOS sources from the repository
`ChibiOS` submodule. Base targets pass `0` as the protocol target because they
do not compile tag nanopb protocol sources.

## File Organization

```text
embedded/bases/
  CMakeLists.txt              Active base target list
  BUILD_SOURCES.md            Source inventory from successful builds
  design/investigations/      Dated measurement records
  common/
    inc/                      Shared USB, SWD, ST-Link, and app headers
    src/                      Shared USB, SWD, ST-Link, and ADC sources
    make.mk                   Shared ChibiOS make scaffold for STM32F042 bases
    make-c071.mk              Shared ChibiOS make scaffold for STM32C071 bases
    l432/
      make-l432.mk            Shared ChibiOS make scaffold for STM32L432 bases
      src/                    Shared L432 SPI-assisted SWD and USB descriptors
  <base-target>/
    CMakeLists.txt            Firmware target and board dependency
    Makefile                  Includes a shared or target-local make scaffold
    project.mk                Board include and local/shared source list
    cfg/                      ChibiOS configuration overrides
    src/                      Base-local application or SWD implementation
    inc/                      Optional base_board.h target-interface hooks
```

Each active base target follows this CMake shape:

```cmake
add_embedded_target(<base-target> 0)
add_dependencies(<base-target> <board-target>)
```

The corresponding `project.mk` includes the generated board make fragment:

```make
include $(BOARDDIR)/<BOARD_TYPE>/board.mk
```

Generated firmware artifacts are written under the CMake build tree, not the
source tree. The bases passed `DISTRIBUTE` -- `bittag-base-v7`,
`tag-breakout-base-l432-u375-1v8` and `tag-breakout-base-l432-v1` -- are built
by `distributed_firmware`, installed beside the tags' firmware, and archived by
the firmware release workflow, so their images can be written with
`base-flash` (`host/commandline-rs`) on a machine that does not build
firmware. Like a distributed tag, each commits its board's generated files.
Unlike one, a base needs no tag identity record: its identity string names
it. The other bases are not installed or packaged.

## Active Bases

| Base target | Board target | Board include |
| --- | --- | --- |
| `bittag-base-jlcpcb-v3` | `board-bittag-base-jlcpcb-v3` | `bittag-base-jlcpcb-v3/board.mk` |
| `bittag-base-v7` | `board-bittag-base-v7` | `BITTAG_BASE_V7/board.mk` |
| `tag-base-c071` | `board-tag-base-c071v1` | `ST_NUCLEO64_C071RB/board.mk` |
| `tag-breakout-base-jlcpcb32-v1` | `board-tag-breakout-base-jlcpcb32-v1` | `tag-breakout-base-jlcpcb32-v1/board.mk` |
| `tag-breakout-base-l432-v1` | `board-tag-breakout-base-l432-v1` | `Tag_Breakout_Base_L432_V1/board.mk` |
| `tag-breakout-base-l432-u375-1v8` | `board-tag-breakout-base-l432-u375-1v8` | `Tag_Breakout_Base_L432_U375_1V8/board.mk` |
| `tagbase-lipo-v1` | `board-tagbase-lipo-v1` | `TagBase_LiPo_V1/board.mk` |

## Base Descriptions

A base is a USB SWD programmer for tags: it presents itself to the host as an
ST-LINK (`common/src/stlink.c`, over `usbcfg.c`) and drives the tag's SWD lines
from its own MCU. The CMake download targets prefer it by its USB PID,
`0483:3748` (see
[Embedded Source Layout](../design/source-layout.md#tags)). Each base differs in
MCU, board, and how it clocks SWD.

| Base target | Base MCU | Board | SWD implementation |
| --- | --- | --- | --- |
| `bittag-base-jlcpcb-v3` | STM32F042 | BitTag Base JLCPCB v3 | GPIO bitbang, `common/src/ll_swd.c` |
| `bittag-base-v7` | STM32F042x6 | BitTag Base v7 | GPIO bitbang, `common/src/ll_swd.c` |
| `tag-breakout-base-jlcpcb32-v1` | STM32F042 | Tag Breakout Base JLCPCB32 v1 | GPIO bitbang, `common/src/ll_swd.c` |
| `tag-breakout-base-l432-v1` | STM32F042x6 | Tag Breakout Base L432 v1 | optimized GPIO bitbang, local `src/ll_swd.c` |
| `tag-breakout-base-l432-u375-1v8` | STM32L432 | Tag Breakout Base L432 U375 1V8 | hybrid SPI/GPIO, `common/l432/src/ll_swd_spi.c` |
| `tagbase-lipo-v1` | STM32L432 | LiPo Base V1 (`tagbase-lipo-v1`) | hybrid SPI/GPIO, `common/l432/src/ll_swd_spi.c` |
| `tag-base-c071` | STM32C071 | ST Nucleo64-C071RB | hybrid SPI/GPIO, local `src/ll_swd_spi.c` |

The STM32F042 bases build with `common/make.mk`, the STM32L432 bases
(`tag-breakout-base-l432-u375-1v8`, `tagbase-lipo-v1`) with
`common/l432/make-l432.mk`, and `tag-base-c071` with `common/make-c071.mk`. A
local file in a base's `src/` replaces the shared file of the same name: `VPATH`
lists `./src` first, then, for the L432 bases, `common/l432/src`, then
`common/src`. So the L432 bases share one SPI-assisted SWD driver and one USB
descriptor set, and a fix to either reaches both boards.

### Target-Interface Hooks

`common/src/stlink.c` drives the tag's reset and, where a board has one, the
tag-side I/O supply through four macros. A base that needs other behaviour
defines them in `inc/base_board.h`, which `stlink.c` includes when it exists:

| Macro | Called on | Default (no `base_board.h`) |
| --- | --- | --- |
| `TGT_RESET_ASSERT()` | `DRIVE_NRST` 0, and the start of the pulse (2) | `palSetLine(LINE_TGT_RESET)`: an inverting transistor pulls nRST low |
| `TGT_RESET_RELEASE()` | `DRIVE_NRST` 1, and the end of the pulse | `palClearLine(LINE_TGT_RESET)` |
| `TGT_IO_POWER_ON()` | SWD enter, before `SWD_Open()`; must return with the interface usable | nothing |
| `TGT_IO_POWER_OFF()` | `DEBUG_EXIT` after `SWD_Close()`, and a failed SWD enter | nothing |

Only `tagbase-lipo-v1` overrides them. With the defaults every other base
compiles to the same code as before the hooks existed.
Each target's `project.mk` lists exactly what it compiles; see also
[BUILD_SOURCES.md](BUILD_SOURCES.md).

Build any of them with `cmake --build <build-dir> --target <base-target>`.

### `bittag-base-jlcpcb-v3`

For BitTag Base v6 boards (`boards/bittag-base-jlcpcb-v3/Note.txt`).
STM32F042 in a 32-pin LQFP package. Its board still uses the static
`generate_board_files()` path. The previous board revision,
`bittag-base-jlcpcb-v2` (Tagbase v5c, 28-pin PLCC package), has a board
directory but no base target and is not configured.

### `bittag-base-v7`

BitTag Base v7 on an STM32F042x6. SYSCLK is 48 MHz from the PLL fed by HSI/2
(8 MHz / 2 x 12); USB is clocked from HSI48.

### `tag-breakout-base-jlcpcb32-v1`

Tag Breakout Base JLCPCB32 v1 on an STM32F042. Its board still uses the static
`generate_board_files()` path.

### `tag-breakout-base-l432-v1`

An STM32F042x6 SWD bridge, already at the F042's 48 MHz maximum
SYSCLK/HCLK (PLL from HSI/2, USB from HSI48). Its `project.mk` adds
`-DUSEEPRINTF` to `CXXFLAGS`, which no rule in the ChibiOS make scaffold reads,
so it has no effect on these C sources; logging is turned on with
`PROJECT_UDEFS` instead (see [The Base Error Log](#the-base-error-log)). Its local `src/ll_swd.c` is the
optimized bitbang: lower-level GPIO helpers in place of PAL line calls, cached
direction changes, and fixed-width unrolled shift helpers. Keep that file at the
target's normal optimization level; `-O3` was slower and larger
([investigation](design/investigations/2026-06-swd-bitbang-optimization.md)).
The F042's SRAM is essentially full. The directory also holds an
`src/ll_swd_spi.c` that is not compiled.

### `tag-breakout-base-l432-u375-1v8`

STLink-compatible breakout base for an STM32U375 target with 1.8 V analog
buffer enable and explicit SWDIO direction control.

The STM32L432 base MCU runs from an 80 MHz HSI16-derived PLL. USB uses HSI48
with CRS sync. `EN1V8` is a static high board output, `TGT_RESET` is
active-high, and SWD drives `SWDIO_DIR` high for transmit and low for receive.

SWD is hybrid: `SW_ShiftOutBytes()` sends byte-aligned phases through SPI1, and
every other phase -- the odd-width shift-ins above all -- is GPIO bitbang.
`SWD_DELAY_COUNT` and `SWD_SPI_BR` in `project.mk` set the bitbang delay and the
SPI baud-rate divider. `common/l432/src/usbcfg.c` replaces the common one; the
local `src/ll_swd.c` is not compiled.

`LED_GREEN` is PA3 routed to TIM2 channel 4 (`AF1`). The LED flashes only while
`stlink_open` is true. TIM2 drives a 1 kHz PWM brightness carrier, while a
ChibiOS virtual timer separately gates the channel for the visible blink. Tune
apparent brightness with `LED_GREEN_PWM_DUTY_PERCENT`; tune the visible blink
envelope with `LED_GREEN_BLINK_ON_MS` and `LED_GREEN_BLINK_OFF_MS`. This target
uses periodic SysTick timing (`CH_CFG_ST_TIMEDELTA == 0`) so TIM2 is available
to the PWM driver on STM32L432.

### `tagbase-lipo-v1`

The LiPo Base V1 (hardware `BoardDesigns/Bases/tagbase-lipo-v1`) programs a
tag over SWD and charges the tag's LiPo cell from USB through an XC6808 linear
charger. It has the same STM32L432 and the same SWD path as
`tag-breakout-base-l432-u375-1v8`: SPI1 on PB3/PB4/PB5, `SWDIO_DIR` on PA15,
SN74LVC1T45 level shifters to 1.8 V, USB on HSI48 with CRS, and the same
ChibiOS configuration. Reset is the same too: PA10 drives `TAG_RESET`
through R104 (2.2 kOhm) to the tag's RST pad, which on imutag-smps and
TagProtoLiPo is the base of an NPN (Q501) that pulls the MCU's nRST low, so
`LINE_TGT_RESET` is push-pull and stlink.c's active-high default applies. (The
first image, fa95bef1, followed design review item L1 in assuming a direct
nRST and made it open-drain active-low, which can never turn Q501 on.) It
differs in three ways:

- **The 1.8 V level-shifter supply follows the SWD session.** `EN1V8` is PB6
  (PA1 on the breakout), low at reset. `TGT_IO_POWER_ON()` sets it, waiting
  2 ms the first time, before `SWD_Open()`. `TGT_IO_POWER_OFF()` clears it at
  `DEBUG_EXIT` and after a failed enter. So the shifters cannot back-power an
  unpowered tag between sessions, and with their VCCB off both tag pins are
  high impedance. A host that dies without sending `DEBUG_EXIT` leaves the rail
  on until the next session ends. Reset does not pass through the shifters, so
  a host can assert it with the rail off, as attach does.
- **No tag-power sensing.** PA0 carries a TLV9001 follower of `TAG_3V3`, but
  its input (through R5, 1 MOhm) floats when nothing drives `TAG_3V3`, so the
  reading says nothing reliable. It is not used, and the base reports a fixed
  1.80 V target voltage, as the breakout does.
- **Two LEDs and a charger status.** Both LEDs are wired from 3.3 V into
  their pins, so the PWM channels are active-low. Green (PA2, TIM2 channel 3)
  shows the USB connection: steady while a host has configured the base, so
  the tools can use it, and a short flash every 2 s when the base is powered
  without that (a power-only cable or charger, a host that has not enumerated
  it, or a suspended bus). Red (PA3, TIM2 channel 4) shows the charger's CSO
  output on PA1: on while charging, off when charging is complete or there is
  no cell, and blinking at 2.5 Hz on a charger fault, which the XC6808A
  signals by toggling CSO at about 1 kHz. A status thread samples CSO 40
  times, a tick (100 us) apart, every 50 ms; a fault must show in two windows
  in a row. A logging build (see [The Base Error Log](#the-base-error-log))
  also writes each change of charger state, and a summary every minute, to
  the base's serial port.
- **The charger restarts only when USB power returns.** The XC6808ANC28R-G
  has no temperature monitor, so it cannot see a cell being removed or
  inserted. Taking the tag out lets the charger complete at once with nothing
  attached, and after a completion it charges again only when the cell falls
  to 3.9 V. A partly charged cell above 3.9 V put back in the base is
  therefore not charged, and the red LED stays off. To charge a tag, put it
  in the base and then plug in (or replug) the base's USB.

It is not yet passed `DISTRIBUTE`: the board has not been built, and the
target joins the distributed set after bench bring-up.

### `tag-base-c071`

An STM32C071 on an ST Nucleo64-C071RB development board. It links with the
ChibiOS `STM32C071xB.ld` from `$(STARTUPLD)` (`common/make-c071.mk`); the
`STM32C071xB.ld` in the target directory is not used. `project.mk` maps the tag SWD lines onto SPI pins
(`LINE_TAG_SWCLK=LINE_SPI1_SCK`, `LINE_TAG_SWDIO=LINE_SPI1_MOSI`,
`LINE_TAG_SWDIO_IN=LINE_SPI2_MOSI`). Its `src/ll_swd_spi.c` was the reference for
the hybrid approach: SPI handles `SW_ShiftOutBytes()`, and reads switch back to
GPIO bitbang. `src/stlink-local.c` is present but not compiled.

Open work on the bases is in [TODO.md](../../TODO.md#bases).

## Identifying a Base

A base cannot be told apart from a genuine ST-LINK, or from another base, by
the ST-LINK protocol: every base reports itself as an ST-LINK/V2, firmware
V2J37S7. So the bases answer one command of their own, `F6 99`, which is not an
ST-LINK command:

| Bytes | Content |
| --- | --- |
| 0-1 | `0x80 0x00` (`STLINK_DEBUG_ERR_OK`) |
| 2 | format version, `1` |
| 3 | reserved, `0` |
| 4-127 | NUL-padded ASCII `base=<target>;fw=<git hash>;dirty=<0\|1>;date=<commit date>;stlink=V2J37S7` |

The reply is always 128 bytes. `<target>` is the base's CMake target, which
names its hardware; the git fields come from the `version.h` CMake generates
for the target, and `BASE_TARGET` from `PROJECT`, both wired in by the make
scaffolds. The definitions are `STLINK_TAGBASE_*` in `common/inc/stlink.h`.

Bases built before the command answer `F6` with a 2-byte FAULT (2026
firmware) or not at all (the 2022 firmware), so a host reads the full length
with a short timeout and treats anything else as "unidentified". tagcore's
`LinkAdapt::BaseIdentity()` does this, and `tag-info` prints the result as
its first line. The command touches no target state.

## The Base Error Log

`bittag-base-v7` and `tag-breakout-base-l432-v1` can log SWD faults (WAIT
runs, CTRL/STAT sticky bits, parity errors, failed transfers) on a USB virtual
serial port beside the ST-LINK interface. Logging is off in every released
image; when a base misbehaves, build it with logging, flash it, and read the
port. That is how the 0x81 cause
([investigation](design/investigations/2026-10-0x81-dbg-sleep.md)) and the
parity-bit fault
([investigation](design/investigations/2026-11-breakout-parity-bit.md)) were
found.

1. Add to the base's `project.mk`:

   ```make
   PROJECT_UDEFS = -DUSEEPRINTF=1 -DUSE_CDC_EPRINTF=1
   ```

   `common/make.mk` appends `PROJECT_UDEFS` to `UDEFS`, so `EPRINTF()` in
   `ll_swd.c` and `stlink.c` becomes `debug_printf()` in the base's
   `src/usbcfg.c`. Each line starts with the base's uptime in ms.
2. Build and flash it: `base-flash program` with the base in DFU mode. The
   image identifies as `dirty=1` while `project.mk` is edited.
3. Read the port, which ends on every base reset:

   ```sh
   stty -f /dev/cu.usbmodem<N> raw 115200; cat /dev/cu.usbmodem<N>
   ```

`debug_printf()` drops a line rather than block while no program reads the
port, so a logging base runs normally unattended; lines written then are lost.
Revert `project.mk` and reflash a clean image afterwards.

The L432 bases' scaffold, `common/l432/make-l432.mk`, reads `PROJECT_UDEFS`
the same way, so the same line in their `project.mk` turns their log on.

## Labels on Bases vs Boards:

- BitTag Base V5C -- bittag-base-jlcpcb-v2
- BitTag Base V6  -- bittag-base-jlcpcb-v3
- BitTag Base V7  -- bittag-base-v7

## Maintenance Notes

- Update this README when adding, removing, or renaming a base target.
- Update `BUILD_SOURCES.md` when CMake source lists or base build membership
  changes.
- Keep board pin and signal changes in `embedded/boards`; keep base USB, SWD,
  programming, and command behavior here.
