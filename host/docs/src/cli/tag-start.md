# tag-start

`tag-start` starts logging with the tag's current configuration when the tag is
idle.

> Fill in: describe how the tag should be configured before using this command
> and how users should confirm that logging has started.

## Usage

```sh
tag-start [options]
```

## Options

| Option | Value | Function |
| --- | --- | --- |
| `-d`, `--debug` | none | Enables debug logging. |
| `-b`, `--base` | `BUS:DEVICE` | Selects a specific USB device by bus and device address. |
| `-c`, `--config` | file | Writes this configuration, in the protobuf JSON that Tag Monitor saves, to the tag before starting it. |
| `--merge` | none | With `--config`, copies only the fields the tag supports onto its stored configuration, instead of replacing it. |
| `--set-rtc` | none | Sets the tag's clock from the computer before starting. |
| `--start-now` | none | Sets the start delay to zero, so logging begins at once. |
| `--cell` | cell id | The cell the board is assembled with, for the run-time estimate: `MS621FE` (5.5 mAh), `MS920SE` (11 mAh), `LiPo12` or `LiPo20`, from the cells the tag accepts. Default: the tag's usual cell. |
| `--activity` | `10`, `15` or `20` | Percent of the time the animal is active, for the run-time estimate of tags that wake on movement. Default 20. |
| `--require-endurance` | none | Refuses to start, with exit status 1, when the run-time estimate says the tag will stop before its schedule ends. |
| `--start-timeout` | seconds | How long to wait for the tag to leave `IDLE` after the start is accepted. Current tag firmware reports its new state in its reply, so no wait is needed; this applies to older firmware. Default 10. |
| `--settle-timeout` | seconds | How long to wait after connecting for the tag to report its state. Connecting restarts the tag, which reports no definite state while it boots. Default 10. |
| `-h`, `--help` | none | Prints command usage and exits. |

## Preconditions

Fill in:

- Required tag/base connection.
- Required tag state.
- Required configuration workflow before starting.

## Examples

```sh
tag-start
```

```sh
tag-start --base 20:7
```

## Output

Before starting, `tag-start` prints the configuration it will send, then its
run-time estimate, as Tag Monitor's **Run Time** shows it: the current, how
long the battery and the storage last, and how that compares with the
schedule. For example:

```text
Endurance (PresTag, MS621FE-FL11E, 5.5 mAh):
  current while logging: 0.37–0.41 uA
  battery: 560–630 days (an upper bound: nominal capacity)
  storage: 730 days, external flash
  No end is scheduled: the run ends when the battery is empty, after 560–630 days.
```

The battery figure uses the cell's nominal capacity, so it is an upper bound.
The storage figure uses the size of the tag's own memory, as its firmware
describes it. If the firmware lays out its data differently from the
measured firmware, storage is not estimated.
When the schedule has an end and the estimate says the tag will stop before
it, `tag-start` prints a warning on stderr and starts anyway, unless
`--require-endurance` is given. A tag type with no measurements prints
`Endurance: No endurance data for ...`.

After the start is accepted, `tag-start` reads the tag's state until it leaves
IDLE, and prints it:

- `State: RUNNING` or `State: CONFIGURED` -- logging has started, or will start
  at the configured time. Exit status 0.
- `State: not confirmed (last read: ...)` -- the start was accepted, and the
  tag then left the debug link before its new state could be read. This is
  normal for tags that go to sleep as soon as they start, such as UIUCTag: a
  tag must give up its debug interface to sleep. Exit status 0. To confirm,
  run `tag-start` again; it reports `Start skipped: tag is already RUNNING`.
- Any other state, such as ABORTED, or a tag still IDLE after
  `--start-timeout` seconds -- the start failed. Exit status 1.
- `Start failed: ...` -- the tag refused the start, for example because the
  configuration was not accepted. Exit status 1.

## Troubleshooting

Fill in: include common messages such as "No matching device", "Attach failed",
and cases where the tag is not idle.
