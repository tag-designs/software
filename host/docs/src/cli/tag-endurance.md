# tag-endurance

`tag-endurance` reads a configuration file and prints what it implies for a
tag's run time: the current the tag draws while logging, how long the battery
and the storage last, and whether the run outlasts its schedule. It needs no
tag. The figures are the ones Tag Monitor shows in the Configuration tab's
Run Time summary and `tag-start` prints before it starts a tag.

The estimate comes from measurements of each firmware target, made on the
bench and built into the program. A target that has not been measured has
no estimate; the program says so.

## Usage

```sh
tag-endurance -c FILE [options]
```

## Options

| Option | Value | Function |
| --- | --- | --- |
| `-c`, `--config` | file | The configuration, in the protobuf JSON that Tag Monitor saves. Required. |
| `--target` | name | The firmware target to estimate for, such as `PresTag` or `IMUTagNandBmp581`. Default: the usual target for the file's tag type. |
| `--cell` | cell id | The cell the board is assembled with: `MS621FE` (5.5 mAh), `MS920SE` (11 mAh), `LiPo12` or `LiPo20`, from the cells the target accepts. Default: the target's usual cell. |
| `--activity` | `still`, `10`, `15` or `20` | Percent of the time the animal is active, for tags that wake on movement. `still` is a tag that never moves, as on a bench. Default 20. |
| `--now` | seconds since 1970 | The time the schedule is read against. Default: now. |
| `--json` | none | Prints the report as JSON, for scripts. |
| `-h`, `--help` | none | Prints command usage and exits. |

## Examples

```sh
tag-endurance -c prestag.json
```

```sh
tag-endurance -c bittag.json --cell MS920SE --activity 10
```

## Output

```text
Endurance (PresTag, MS621FE-FL11E, 5.5 mAh):
  current while logging: 0.37–0.41 uA
  battery: 560–630 days (an upper bound: nominal capacity)
  storage: 730 days, external flash
  No end is scheduled: the run ends when the battery is empty, after 560–630 days.
```

A range runs from the worst board measured to the best. Battery figures use
the cell's nominal capacity, so they are an upper bound, subject to the
charging protocol and other factors. Days count from the start of logging.
When the run is scheduled to end, the last line says whether the battery and
storage last that long. Notes follow when a setting lies outside what was
measured.

## Exit status

- 0: the estimate was printed.
- 1: the file could not be read, the target has no measurements, or the cell
  is not one the target accepts. The reason is printed.
- 2: an option was not understood.
