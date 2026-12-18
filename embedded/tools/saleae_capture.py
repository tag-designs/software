#!/usr/bin/env python3
"""Take a Saleae Logic 2 capture of a prototype board, decoded and recorded.

The procedure is docs/bench/logic-analyzer.md. A capture is described by a
channel map, a JSON file saying which analyzer input carries which net and
which protocol decoders to run:

  {
    "board": "UIUCBreakout",
    "threshold_volts": 1.8,
    "channels": {"0": "ACCEL_SCK", "1": "ACCEL_MOSI", "2": "ACCEL_MISO",
                 "3": "ACCEL_CS", "4": "LPS_PWR"},
    "analyzers": [
      {"type": "SPI", "label": "accel", "Clock": "ACCEL_SCK",
       "MOSI": "ACCEL_MOSI", "MISO": "ACCEL_MISO", "Enable": "ACCEL_CS"}
    ]
  }

Net names are the schematic's, as the board's contract lists them. In an
analyzer, a value that names a net in "channels" becomes that channel's number;
every other key and value goes to Logic 2 unchanged, so any setting its
analyzer accepts ("Bits per Transfer", "Bit Rate (Bits/s)") can be given.
"threshold_volts" applies only to the Logic Pro analyzers (1.2, 1.8 or 3.3 V);
leave it out for the others.

  saleae_capture.py --map uiuc.json --out <dir> --duration 2
  saleae_capture.py --map uiuc.json --out <dir> --trigger LPS_PWR:rising --after 0.05
  saleae_capture.py --map uiuc.json --out <dir> --duration 1 --dry-run
  saleae_capture.py --list-devices

<dir> must not exist; it receives capture.sal (open it in Logic 2), one CSV
per analyzer, the channel map, and capture.json (when, which device, what
settings, and the software commit). Captures are bench recordings: put <dir>
under the private data repository's bench/, never in this one.

By default this connects to a running Logic 2 with its automation server
enabled (Preferences, Automation, port 10430). --launch starts Logic 2 itself
and closes it afterwards. Needs the logic2-automation package (import
saleae.automation); run it with a Python that has it.

Exit status: 0 captured, 1 the capture failed, 2 a bad map or arguments.
"""

import argparse
import datetime
import json
import shutil
import subprocess
import sys
from pathlib import Path

DEFAULT_PORT = 10430
DEFAULT_RATE = 50_000_000
MAC_APP = "/Applications/Saleae Logic.app/Contents/MacOS/Logic"


class MapError(Exception):
    """The channel map is malformed or does not fit the arguments."""


def load_map(path: Path) -> dict:
    """Read a channel map and resolve its net names to channel numbers.

    @return The map with "channels" as {int: net} and each analyzer's
            "settings" ready for Capture.add_analyzer.
    """
    try:
        raw = json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as exc:
        raise MapError(f"{path}: {exc}") from exc

    channels = {}
    for key, net in (raw.get("channels") or {}).items():
        try:
            ch = int(key)
        except ValueError as exc:
            raise MapError(f"channel {key!r} is not a number") from exc
        if not isinstance(net, str) or not net:
            raise MapError(f"channel {ch} has no net name")
        if net in channels.values():
            raise MapError(f"net {net} is on two channels")
        channels[ch] = net
    if not channels:
        raise MapError("the map lists no channels")
    by_net = {net: ch for ch, net in channels.items()}

    analyzers = []
    labels = set()
    for i, spec in enumerate(raw.get("analyzers") or []):
        spec = dict(spec)
        kind = spec.pop("type", None)
        if not kind:
            raise MapError(f"analyzer {i} has no type")
        label = spec.pop("label", None) or f"{kind.lower()}{i}"
        if label in labels:
            raise MapError(f"two analyzers are labelled {label}")
        labels.add(label)
        settings = {}
        for key, value in spec.items():
            settings[key] = by_net.get(value, value) if isinstance(value, str) else value
        analyzers.append({"type": kind, "label": label, "settings": settings})

    return {
        "board": raw.get("board"),
        "threshold_volts": raw.get("threshold_volts"),
        "sample_rate": raw.get("sample_rate"),
        "channels": channels,
        "by_net": by_net,
        "analyzers": analyzers,
    }


def parse_trigger(text: str, by_net: dict) -> tuple:
    """Split NET:edge into (channel, edge), checking both."""
    net, _, edge = text.partition(":")
    edge = edge.lower() or "rising"
    if net not in by_net:
        raise MapError(f"trigger net {net} is not in the map")
    if edge not in ("rising", "falling", "pulse_high", "pulse_low"):
        raise MapError(f"trigger edge {edge} is not rising, falling, pulse_high or pulse_low")
    return by_net[net], edge


def software_commit() -> dict:
    """The commit of this checkout, for the record."""
    root = Path(__file__).resolve().parents[2]

    def git(*args):
        try:
            return subprocess.run(["git", "-C", str(root), *args], capture_output=True,
                                  text=True, check=True).stdout.strip()
        except (OSError, subprocess.CalledProcessError):
            return None

    return {"commit": git("rev-parse", "HEAD"),
            "dirty": bool(git("status", "--porcelain", "--untracked-files=no"))}


def describe(cmap: dict, args, rate: int, threshold) -> str:
    """What will be captured, in words."""
    lines = [f"board        {cmap['board'] or '(not named)'}",
             f"sample rate  {rate / 1e6:g} MS/s",
             f"threshold    {threshold if threshold is not None else 'device default'}"]
    if args.trigger:
        lines.append(f"mode         trigger on {args.trigger}, {args.after:g} s after")
    else:
        lines.append(f"mode         timed, {args.duration:g} s")
    for ch, net in sorted(cmap["channels"].items()):
        lines.append(f"  D{ch:<3} {net}")
    for a in cmap["analyzers"]:
        lines.append(f"  {a['type']} '{a['label']}': {a['settings']}")
    return "\n".join(lines)


def open_manager(args):
    """Connect to Logic 2, or launch it."""
    from saleae import automation
    if args.launch:
        app = args.app
        if app is None and sys.platform == "darwin":
            app = MAC_APP  # launch() cannot find it by itself on macOS
        return automation.Manager.launch(application_path=app, port=args.port)
    return automation.Manager.connect(port=args.port, connect_timeout_seconds=10)


def list_devices(args) -> int:
    with open_manager(args) as manager:
        for d in manager.get_devices(include_simulation_devices=args.simulation):
            sim = " (simulation)" if d.is_simulation else ""
            print(f"{d.device_id}  {d.device_type.name}{sim}")
    return 0


def capture(args, cmap: dict, rate: int, threshold) -> int:
    from saleae import automation

    device_config = automation.LogicDeviceConfiguration(
        enabled_digital_channels=sorted(cmap["channels"]),
        digital_sample_rate=rate,
        digital_threshold_volts=threshold,
    )
    if args.trigger:
        ch, edge = parse_trigger(args.trigger, cmap["by_net"])
        mode = automation.DigitalTriggerCaptureMode(
            trigger_type=getattr(automation.DigitalTriggerType, edge.upper()),
            trigger_channel_index=ch,
            after_trigger_seconds=args.after,
            trim_data_seconds=args.before,
        )
    else:
        mode = automation.TimedCaptureMode(duration_seconds=args.duration)
    capture_config = automation.CaptureConfiguration(capture_mode=mode)

    out = args.out
    out.mkdir(parents=True)
    shutil.copyfile(args.map, out / "map.json")
    started = datetime.datetime.now(datetime.timezone.utc)

    with open_manager(args) as manager:
        devices = manager.get_devices(include_simulation_devices=args.simulation)
        if args.device:
            devices = [d for d in devices if d.device_id == args.device]
        if not devices:
            print("no Logic analyzer found (is it plugged in, and Logic 2 open?)",
                  file=sys.stderr)
            return 1
        device = devices[0]
        print(f"capturing on {device.device_id} ({device.device_type.name})", flush=True)

        with manager.start_capture(device_id=device.device_id,
                                   device_configuration=device_config,
                                   capture_configuration=capture_config) as cap:
            cap.wait(timeout_seconds=args.timeout)
            handles = []
            for a in cmap["analyzers"]:
                handle = cap.add_analyzer(a["type"], label=a["label"], settings=a["settings"])
                handles.append((a["label"], handle))
            for label, handle in handles:
                cap.export_data_table(
                    str(out / f"{label}.csv"),
                    [automation.DataTableExportConfiguration(handle, automation.RadixType.HEXADECIMAL)])
            if args.raw:
                cap.export_raw_data_csv(str(out), digital_channels=sorted(cmap["channels"]))
            cap.save_capture(str(out / "capture.sal"))

    record = {
        "captured_at": started.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "board": cmap["board"],
        "device": {"id": device.device_id, "type": device.device_type.name,
                   "simulation": device.is_simulation},
        "sample_rate": rate,
        "threshold_volts": threshold,
        "mode": ({"trigger": args.trigger, "after_s": args.after, "before_s": args.before}
                 if args.trigger else {"duration_s": args.duration}),
        "channels": {str(ch): net for ch, net in sorted(cmap["channels"].items())},
        "analyzers": [a["label"] for a in cmap["analyzers"]],
        "software": software_commit(),
        "note": args.note,
    }
    (out / "capture.json").write_text(json.dumps(record, indent=2) + "\n")
    print(f"wrote {out}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Take a decoded Saleae Logic 2 capture of a prototype board.",
        formatter_class=argparse.RawDescriptionHelpFormatter, epilog=__doc__)
    parser.add_argument("--map", type=Path, help="channel map (JSON)")
    parser.add_argument("--out", type=Path, help="new directory for the capture")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--duration", type=float, help="timed capture, seconds")
    mode.add_argument("--trigger", metavar="NET[:EDGE]",
                      help="wait for an edge on a net (rising, falling, pulse_high, pulse_low)")
    parser.add_argument("--after", type=float, default=1.0,
                        help="with --trigger, seconds to keep after the trigger (default 1)")
    parser.add_argument("--before", type=float, default=None,
                        help="with --trigger, seconds to keep before it (default: all)")
    parser.add_argument("--timeout", type=float, default=None,
                        help="give up waiting for the capture after this many seconds")
    parser.add_argument("--sample-rate", type=int, help=f"samples/s (default: the map's, else {DEFAULT_RATE})")
    parser.add_argument("--threshold", type=float, help="volts, Logic Pro only (default: the map's)")
    parser.add_argument("--raw", action="store_true", help="also export every channel's edges as CSV")
    parser.add_argument("--note", help="free text kept in capture.json (image, label, what was done)")
    parser.add_argument("--device", help="device id, when more than one is connected")
    parser.add_argument("--port", type=int, default=DEFAULT_PORT, help="automation port (default 10430)")
    parser.add_argument("--launch", action="store_true", help="start Logic 2 rather than connect to it")
    parser.add_argument("--app", help=f"with --launch, the Logic 2 executable (macOS default: {MAC_APP})")
    parser.add_argument("--simulation", action="store_true",
                        help="allow Logic 2's simulated device (to test this tool without hardware)")
    parser.add_argument("--list-devices", action="store_true", help="list analyzers and exit")
    parser.add_argument("--dry-run", action="store_true", help="check the map and print the plan")
    args = parser.parse_args()

    try:
        import saleae.automation  # noqa: F401
    except ImportError:
        if not args.dry_run:
            print("needs logic2-automation: pip install logic2-automation", file=sys.stderr)
            return 2

    if args.list_devices:
        return list_devices(args)

    if not args.map or not args.out:
        parser.error("--map and --out are required")
    if args.duration is None and not args.trigger:
        parser.error("give --duration or --trigger")
    if args.out.exists():
        parser.error(f"{args.out} exists; captures are never overwritten")

    try:
        cmap = load_map(args.map)
        if args.trigger:
            parse_trigger(args.trigger, cmap["by_net"])
    except MapError as exc:
        print(f"map: {exc}", file=sys.stderr)
        return 2

    rate = args.sample_rate or cmap["sample_rate"] or DEFAULT_RATE
    threshold = args.threshold if args.threshold is not None else cmap["threshold_volts"]
    print(describe(cmap, args, rate, threshold), flush=True)
    if args.dry_run:
        return 0
    return capture(args, cmap, rate, threshold)


if __name__ == "__main__":
    sys.exit(main())
