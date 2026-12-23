#!/usr/bin/env python3
r"""Measure a single-point TNT chain in a disposable creative world.

python3 tools/tnt_chain_bench.py --client target/fast/horizon-client \
    --resources .local/horizon-client/26.4.1 --side 10 --repeats 3 --out /tmp/tnt-10

Use --mode tick-sprint for the 22³, 400-tick server workload.
Use a fresh output directory per run. Compare the same build settings and GPU.
Offscreen throughput excludes presentation. Use --windowed for player FPS.
The CSV uses reply timestamps and counter deltas. A slow reply spans the stall.
Ticks are client updates, not server TPS. Active TNT is a sampled count, not
the total exploded. Completion means the chain subsided, not that every block
exploded. Large cubes can stall the client or exhaust memory. Start small.
"""

import argparse
import csv
import hashlib
import json
import re
import subprocess
import tempfile
import time
from pathlib import Path

if __package__:
    from . import lab, perf_bench as bench
else:
    import lab
    import perf_bench as bench


def slabs(side):
    """Inclusive boxes of at most 32768 blocks, centered below the camera axis."""
    lo = -(side // 2)
    hi = lo + side - 1
    depth = 32768 // (side * side)
    for y in range(lo, hi + 1, depth):
        yield lo, 200 + y, lo, hi, 200 + min(hi, y + depth - 1), hi


def setup(control, side):
    bench.wait_loaded(control, lambda p: True, 120, bench.view_chunks(12))
    control("setblock 0 198 96 obsidian")
    control("tp 0.5 199 96.5")
    control("look-at 0 200 0")
    bench.wait_loaded(control, lambda p: abs(p[2] - 96.5) < 1, 120, bench.view_chunks(12))
    placed = 0
    for box in slabs(side):
        placed += control("fill " + " ".join(map(str, box)) + " tnt", timeout=30)["count"]
    if placed != side**3:
        raise RuntimeError(f"placed {placed} of {side**3} TNT")
    time.sleep(2)


def rates(first, last):
    seconds = last[0] - first[0]
    return [(last[i] - first[i]) / seconds for i in (1, 2)]


def sample(control, origin, timeout):
    status = control("status", timeout=timeout)
    elapsed = time.monotonic() - origin
    if status["screen"] != "playing":
        raise RuntimeError(f"unexpected screen: {status['screen']}")
    active = status["server"]["entities"].get("minecraft:tnt", 0)
    return (elapsed, status["frames"], status["ticks"], active)


def measure(control, side, limit, stream, report):
    writer = csv.writer(stream)
    writer.writerow(["seconds", "frames", "client_ticks", "active_tnt", "fps", "client_ticks_s"])

    def record(point, previous):
        interval = rates(previous, point) if previous else ["", ""]
        writer.writerow([*point, *interval])
        stream.flush()

    # The final baseline reply immediately precedes the ignition request.
    baseline = []
    start = time.monotonic()
    while not baseline or baseline[-1][0] < 3:
        if baseline:
            time.sleep(0.2)
        baseline.append(sample(control, start, 10))
        if baseline[-1][3]:
            raise RuntimeError("TNT primed before ignition")
    report["baseline_fps"] = rates(baseline[0], baseline[-1])[0]
    origin = time.monotonic()
    previous = None
    for seconds, *counts in baseline:
        point = (seconds + start - origin, *counts)
        record(point, previous)
        previous = point
    control(f"setblock 0 200 {(side + 1) // 2} redstone_block", timeout=5)
    # Avoid a tiny, noisy interval between the final baseline and the ignition reply.
    time.sleep(max(0, 0.2 - (time.monotonic() - origin)))
    chain_start = quiet_start = None
    primed = False
    while True:
        remaining = limit - (time.monotonic() - origin)
        if remaining <= 0:
            raise TimeoutError("chain did not settle before deadline")
        point = sample(control, origin, min(10, remaining))
        record(point, previous)
        elapsed, _, ticks, active = point
        report["last_sample_s"] = elapsed
        report["peak_active"] = max(active, report.get("peak_active", 0))
        if active:
            primed = True
            quiet_start = None
            report["last_active_s"] = elapsed
        elif not primed and elapsed > 2:
            raise RuntimeError("ignition not observed")
        elif primed and quiet_start is None:
            quiet_start = point
        # Include the interval containing the first blast, even if it stalls.
        if active > 1 and chain_start is None:
            chain_start = previous
            report["first_secondary_s"] = elapsed
        if chain_start and (quiet_start is None or quiet_start == point):
            fps = rates(previous, point)[0]
            report["min_interval_fps"] = min(fps, report.get("min_interval_fps", fps))
        if quiet_start and ticks - quiet_start[2] >= 40:
            if chain_start is None:
                raise RuntimeError("no secondary TNT observed")
            report["quiet_s"] = quiet_start[0]
            report["chain_fps"], report["client_ticks_s"] = rates(chain_start, quiet_start)
            report["recovery_fps"] = rates(quiet_start, point)[0]
            return
        previous = point
        time.sleep(0.2)


SPRINT_TICKS = 400


def game_time(control):
    for line in reversed(control("command time query gametime")["chat"]):
        match = re.search(r"The game time is (\d+) tick", line)
        if match:
            return int(match[1])
    raise RuntimeError("missing game time response")


def tnt_count(control, side):
    return sum(control("blocks " + " ".join(map(str, box)))["counts"].get("minecraft:tnt", 0)
               for box in slabs(side))


def sprint(control, side, limit, report):
    """Use the integrated server's sprint clock, excluding setup and IPC."""
    control("command tick freeze")
    report["before_count"] = tnt_count(control, side)
    if report["before_count"] != side**3:
        raise RuntimeError("incomplete TNT cube")
    before = game_time(control)
    control(f"setblock 0 200 {(side + 1) // 2} redstone_block")
    start = time.monotonic()
    reply = control(f"command tick sprint {SPRINT_TICKS}", timeout=limit)
    while True:
        remaining = limit - (time.monotonic() - start)
        if remaining <= 0:
            raise TimeoutError("missing tick sprint completion report")
        match = re.search(r"Sprint completed with (\d+) ticks per second, or (\d+(?:\.\d+)?) ms per tick",
                          " ".join(reply["chat"]))
        if match:
            break
        time.sleep(min(0.1, remaining / 2))
        remaining = limit - (time.monotonic() - start)
        if remaining <= 0:
            raise TimeoutError("missing tick sprint completion report")
        reply = control("chat-log 10", timeout=remaining)
    report.update(sprint_reply=match[0], wall_s=time.monotonic() - start,
                  sprint_mspt=float(match[2]), sprint_tps=int(match[1]))
    report["sprint_ms"] = round(report["sprint_mspt"] * SPRINT_TICKS, 2)
    report["ticks"] = game_time(control) - before
    if report["ticks"] != SPRINT_TICKS:
        raise RuntimeError(f"expected {SPRINT_TICKS} game ticks, saw {report['ticks']}")
    report["remaining_count"] = tnt_count(control, side)
    report["active_count"] = control("status")["server"]["entities"].get("minecraft:tnt", 0)
    if report["remaining_count"] >= side**3 - 1:
        raise RuntimeError("no secondary TNT removed")


class ClientExit(Exception):
    pass


def run(args, report, directory, repeat):
    with tempfile.TemporaryDirectory(prefix="tnt-") as scratch:
        root = Path(scratch)
        sock = root / ("ctl" + bench.control_path().suffix)
        env = lab.game_env(HORIZON_HOME=root, HORIZON_LAUNCHER_HOME=root / "launcher",
                           XDG_CONFIG_HOME=root / "config", XDG_DATA_HOME=root / "data")
        command = [str(args.client.resolve()), "--resources", str(args.resources.resolve()),
                   "--game-dir", scratch, "--control-socket", str(sock),
                   "--world", "Chain", "--creative", "--seed", "42", "--no-pause",
                   "--weather", "clear", "--time", "6000", "--render-distance", "12"]
        if not args.windowed:
            command.append("--offscreen")
        (root / "options.txt").write_text(
            'lang:en_us\nsimulationDistance:12\nenableVsync:false\nmaxFps:260\ninactivityFpsLimit:"minimized"\n'
        )
        with (directory / "client.log").open("w") as log:
            proc = subprocess.Popen(command, cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT)
            control = bench.Control(sock)
            try:
                def checked(line, timeout=10):
                    if proc.poll() is not None:
                        raise ClientExit(f"client exited ({proc.returncode}), see client.log")
                    return control(line, timeout=timeout)

                setup(checked, args.side)
                status = checked("status")
                report.update(renderer=status["renderer"], render_distance=status["render_distance"])
                if args.mode == "tick-sprint":
                    sprint(checked, args.side, args.timeout, report)
                    return None
                # A single capture keeps stats serialization out of the timed chain.
                checked("stats reset")
                with (directory / "samples.csv").open("w", newline="") as stream:
                    measure(checked, args.side, args.timeout, stream, report)
                raw = checked("stats raw")
                times = raw["frame_ms"]
                if not times or len(times) >= 1 << 20 or min(times) <= 0:
                    raise RuntimeError("empty or truncated frame capture")
                return bench.frames("tnt_trial", repeat, times, raw.get("cpu_ms", ()), raw.get("gpu_ms", ()))
            finally:
                if proc.poll() is None:
                    try:
                        control("quit", timeout=2)
                        proc.wait(timeout=5)
                    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired):
                        proc.kill()
                        proc.wait()


def client_app(log):
    """Identify the measured binary independently of the driver's Git checkout."""
    with log.open(errors="replace") as stream:
        line = stream.readline().strip()
    app = {"name": "horizon-client", "version": "unknown"}
    if line.startswith("Horizon "):
        app["version"] = line.removeprefix("Horizon ")
        if match := re.fullmatch(r"Nightly (\d{4}-\d{2}-\d{2}) · ([a-f0-9]+)", app["version"]):
            app.update(version="nightly-" + match[1], commit=match[2])
    return app


def aggregate(runs):
    """Each trial has equal weight regardless of the number of frames it rendered."""
    if not runs or not all(r.get("complete") for r in runs):
        raise ValueError("incomplete TNT series")
    first = runs[0]
    mode = first.get("mode", "realtime")
    entries = [r["frames"] for r in runs if "frames" in r]
    if entries and len(entries) != len(runs):
        raise ValueError("inconsistent frame capture across repeats")
    for run in runs:
        if run.get("mode", "realtime") != mode:
            raise ValueError("cannot mix benchmark modes")
        if any(run[k] != first[k] for k in
               ("side", "seed", "render_distance", "offscreen", "client_sha256", "app")):
            raise ValueError("incomplete or incompatible TNT runs")
        if any(run["renderer"].get(k) != first["renderer"].get(k)
               for k in ("size", "gpu", "driver", "backend")):
            raise ValueError("renderer changed between repeats")
    side = first["side"]
    conditions = dict(scenario=f"tnt_chain:{side}x{side}x{side}", seed=str(first["seed"]),
                      render_distance=first["render_distance"], simulation_distance=12,
                      window=first["renderer"]["size"], vsync=False, offscreen=first["offscreen"],
                      repeats=len(runs), warmup_s=2)
    if first.get("load_before") is not None:
        conditions["load_avg_1m"] = bench.rnd(first["load_before"])
    metrics = {}
    if mode == "tick-sprint":
        conditions["scenario"] += f":tick-sprint-{SPRINT_TICKS}"
        for key in ("sprint_mspt", "sprint_ms", "wall_s", "remaining_count", "active_count"):
            metrics["tnt." + key] = bench.summary([r[key] for r in runs])
        return bench.game_report(first["app"], f"tnt-sprint-{side}", first["renderer"], conditions, metrics, [])
    for key in ("baseline_fps", "chain_fps", "min_interval_fps", "recovery_fps",
                "first_secondary_s", "last_active_s", "quiet_s", "peak_active"):
        name = "peak_active_count" if key == "peak_active" else key
        metrics["tnt." + name] = bench.summary([r[key] for r in runs])
    if entries:
        for key in ("avg_fps", "low_1pct_fps", "low_01pct_fps"):
            metrics["fps.tnt_trial." + key] = bench.summary([entry[key] for entry in entries])
    return bench.game_report(first["app"], f"tnt-{side}", first["renderer"], conditions, metrics, entries)


def series(args):
    runs = []
    with args.client.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    for repeat in range(args.repeats):
        directory = args.out if args.repeats == 1 else args.out / f"run-{repeat + 1:03d}"
        directory.mkdir(exist_ok=True)
        report = dict(mode=args.mode, side=args.side, blocks=args.side**3, seed=42, offscreen=not args.windowed,
                      timeout_s=args.timeout, client_sha256=digest, load_before=bench.load_average(),
                      complete=False)
        try:
            entry = run(args, report, directory, repeat)
            report["app"] = client_app(directory / "client.log")
            report["complete"] = True
            if entry is not None:
                report["frames"] = entry
            runs.append(report)
        except (OSError, RuntimeError, ValueError, ClientExit) as error:
            report["error"] = str(error)
            raise
        finally:
            report["load_after"] = bench.load_average()
            (directory / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
    return aggregate(runs)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--client", required=True, type=Path)
    parser.add_argument("--resources", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--windowed", action="store_true", help="include window presentation")
    parser.add_argument("--repeats", type=int, default=1, help="independent worlds, one at a time")
    parser.add_argument("--mode", choices=("realtime", "tick-sprint"), default="realtime")
    parser.add_argument("--side", type=int, help="cube edge (default 10, or 22 for tick-sprint)")
    parser.add_argument("--timeout", type=int, default=60, help="seconds after ignition or sprint request")
    args = parser.parse_args()
    if args.side is None:
        args.side = 22 if args.mode == "tick-sprint" else 10
    if not 2 <= args.side <= 100 or args.timeout < 5:
        parser.error("use --side 2..100 and --timeout >= 5")
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    if args.out.exists():
        parser.error("--out must be a new directory")
    args.out.mkdir(parents=True)
    try:
        result = series(args)
    except (OSError, RuntimeError, ValueError, ClientExit) as error:
        parser.exit(1, f"TNT benchmark failed: {error}\n")
    path = args.out / "report.json"
    path.write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
    print(path)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
