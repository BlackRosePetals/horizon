#!/usr/bin/env python3
"""How long `horizon-server` takes to start, and to come back from a restart with players on.

Each run starts `horizon-server` (regions on) on a fresh copy of the world, times launch → status answered,
joins `horizon-bots --reconnect` (spread out so each is a region of its own), restarts it and times the five
phases of the downtime:

  stop    the trigger (`horizon-server restart`, or with `--countdown` the game's "Stopping server" line after
          `/restart`'s 60 s) → the old game process exits
  gap     old process exits → new process spawned
  start   new process spawned → `Done (`
  ready   `Done (` → a status request answered by the game
  rejoin  status answered → every bot is back in play, holding the chunks round it

Process spawn and exit are watched on the processes themselves (pidfd). Each `--bin` is a folder holding
horizon-server, horizon-client and horizon-bots (and, if it has one, a server.properties whose lines are added
to the server's); several are measured in turn (base, branch, base, branch...).
Both game processes write `HORIZON_STARTUP_TRACE`, and the named steps in each phase are printed. Linux only.
The server needs a large stack: the tool raises its own limit with `sudo -n prlimit`.

    python3 tools/server_restart_bench.py --bin ~/bench/base --bin ~/bench/branch --world ~/world --bots 80 --runs 10
    python3 tools/server_restart_bench.py --bin ~/bench/base --startup-only --cold --world ~/world
    python3 tools/server_restart_bench.py --bin ~/bench/base --make-world ~/world --bots 80 --explore 900
"""
import argparse
import json
import math
import os
from pathlib import Path
import resource
import select
import shutil
import signal
import socket
import statistics
import struct
import subprocess
import sys
import threading
import time

try:
    from . import lab
    from .startup_trace import read_trace
except ImportError:
    import lab
    from startup_trace import read_trace

PHASES = ("stop", "gap", "start", "ready", "rejoin", "downtime")
# Blocks between two bots' spots: at view and simulation distance 10, far enough to tick as separate regions.
SPACING = 1024


def raise_stack():
    """The game needs a 136 MiB stack; a runner's hard limit is often lower."""
    if resource.getrlimit(resource.RLIMIT_STACK)[1] != resource.RLIM_INFINITY:
        subprocess.run(["sudo", "-n", "prlimit", f"--pid={os.getpid()}", "--stack=unlimited:unlimited"],
                       check=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def varint(n):
    out = bytearray()
    n &= 0xFFFFFFFF
    while True:
        byte, n = n & 0x7F, n >> 7
        out.append(byte | (0x80 if n else 0))
        if not n:
            return bytes(out)


def packet(body):
    return varint(len(body)) + body


def read_varint(sock):
    value = 0
    for shift in range(0, 35, 7):
        byte = sock.recv(1)
        if not byte:
            raise OSError("closed")
        value |= (byte[0] & 0x7F) << shift
        if not byte[0] & 0x80:
            return value
    raise OSError("varint too long")


def status(port):
    """The server list's answer, or None."""
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=1) as s:
            s.settimeout(1)
            host = b"127.0.0.1"
            s.sendall(packet(b"\0" + varint(-1) + varint(len(host)) + host + struct.pack(">H", port) + varint(1))
                      + packet(b"\0"))
            length = read_varint(s)
            data = b""
            while len(data) < length:
                chunk = s.recv(length - len(data))
                if not chunk:
                    return None
                data += chunk
            # Packet id (0), then the JSON's length and text.
            i = 1
            while data[i] & 0x80:
                i += 1
            return json.loads(data[i + 1:])
    except (OSError, ValueError, IndexError):
        return None


def game_answers(port):
    """True when the game itself answers, not the proxy's "Restarting" stand-in."""
    answer = status(port)
    if answer is None:
        return False
    description = answer.get("description")
    return not (isinstance(description, dict) and description.get("translate") == "horizon.proxy.restarting")


class Watcher(threading.Thread):
    """The supervisor's game processes: when each appeared, when it exited, its peak RSS."""

    def __init__(self, supervisor):
        super().__init__(daemon=True)
        self.supervisor = supervisor
        self.games = []
        self.done = False
        self.start()

    def children(self):
        found = []
        try:
            for task in os.listdir(f"/proc/{self.supervisor}/task"):
                with open(f"/proc/{self.supervisor}/task/{task}/children") as f:
                    found += map(int, f.read().split())
        except OSError:
            pass
        return found

    def run(self):
        fds = {}
        tick = 0
        while not self.done:
            # Listing every thread's children costs with a proxy's threads: every 2 ms only while no game runs.
            if not fds or tick % 10 == 0:
                for pid in self.children():
                    if any(g["pid"] == pid for g in self.games):
                        continue
                    seen = time.time()
                    try:
                        # Only the game itself: not the `--help` check before it, nor a child between fork and exec.
                        with open(f"/proc/{pid}/cmdline", "rb") as f:
                            if b"\0--dedicated\0" not in f.read():
                                continue
                        fds[pid] = os.pidfd_open(pid)
                    except OSError:
                        continue
                    self.games.append({"pid": pid, "spawned": seen, "exited": None, "peak_mb": 0.0})
            for game in self.games:
                fd = fds.get(game["pid"])
                if fd is None:
                    continue
                if select.select([fd], [], [], 0)[0]:
                    game["exited"] = time.time()
                    os.close(fds.pop(game["pid"]))
                elif tick % 10 == 0:
                    try:
                        with open(f"/proc/{game['pid']}/status") as f:
                            for line in f:
                                if line.startswith("VmHWM:"):
                                    game["peak_mb"] = int(line.split()[1]) / 1024
                    except OSError:
                        pass
            tick += 1
            time.sleep(0.002)
        for fd in fds.values():
            os.close(fd)


class Lines(threading.Thread):
    """A process's output, each line with the time it arrived."""

    def __init__(self, stream, log):
        super().__init__(daemon=True)
        self.stream, self.log, self.lines = stream, log, []
        self.start()

    def run(self):
        with open(self.log, "w") as log:
            for line in self.stream:
                self.lines.append((time.time(), line.rstrip("\n")))
                log.write(line)
                log.flush()

    def first(self, needle, since=0.0):
        for at, line in list(self.lines):
            if at >= since and needle in line:
                return at
        return None


def wait_for(what, probe, timeout, process=None, interval=0.005):
    end = time.time() + timeout
    while time.time() < end:
        got = probe()
        if got is not None and got is not False:
            return got
        if process is not None and process.poll() is not None:
            raise RuntimeError(f"the server ended while waiting for {what}")
        time.sleep(interval)
    raise RuntimeError(f"no {what} within {timeout} s")


def server_env(trace):
    env = lab.game_env(HORIZON_TELEMETRY_URL="off")
    if trace:
        env["HORIZON_STARTUP_TRACE"] = str(trace)
    return env


# Marks a folder as the tool's own: only such a folder is ever cleared.
MARKER = ".restart-bench"


def claim(folder):
    """Makes `folder` the tool's own, refusing one that holds files it did not put there."""
    if folder.exists() and not (folder / MARKER).is_file() and any(folder.iterdir()):
        sys.exit(f"{folder} holds files this tool did not make; move them or pick another --work")
    folder.mkdir(parents=True, exist_ok=True)
    (folder / MARKER).touch()


def refuse_in_work(option, path, work):
    if path.is_relative_to(work):
        sys.exit(f"{option} {path} is inside {work}, which the tool clears; keep it elsewhere")


def prepare(args, binary, folder, port):
    """A server folder with server.toml for `binary`. Its `.horizon-cache` stays from run to run."""
    claim(folder)
    for name in os.listdir(folder):
        if name in (".horizon-cache", MARKER):
            continue
        path = folder / name
        shutil.rmtree(path) if path.is_dir() and not path.is_symlink() else path.unlink()
    props = {"level-seed": args.seed, "view-distance": args.view, "simulation-distance": args.view,
             "online-mode": "false", "white-list": "false", "gamemode": "creative", "force-gamemode": "true", "spawn-protection": "0",
             "max-players": "200", "difficulty": "easy", "server-port": port, "server-ip": "127.0.0.1"}
    extra = binary / "server.properties"  # a build's own settings, such as a mod's permission handler
    (folder / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items())
                                              + (extra.read_text() if extra.exists() else ""))
    (folder / "eula.txt").write_text("eula=true\n")
    subprocess.run([binary / "horizon-server", "--dir", folder, "import", folder / "server.properties"], check=True,
                   capture_output=True)
    toml = folder / "server.toml"
    text = toml.read_text().replace('bind = "127.0.0.1:8130"', 'bind = ""') + "\n[regions]\nenabled = true\n"
    if args.proxy == "on":
        text += "\n[proxy]\nenabled = true\n"
    if args.world:
        # A world from a server with code mods the box lacks still opens.
        text += "\n[missing_mods]\nallow = true\n"
    toml.write_text(text)


def copy_world(source, target):
    subprocess.run(["cp", "-a", "--reflink=auto", str(source), str(target)], check=True)
    (target / "session.lock").unlink(missing_ok=True)


def host_cpu():
    """(all CPU ticks, those stolen by the hypervisor) since boot."""
    with open("/proc/stat") as f:
        ticks = [int(v) for v in f.readline().split()[1:9]]
    return sum(ticks), ticks[7]


def process_cpu(pid):
    """CPU seconds a process has used, all threads; 0 once it is gone."""
    try:
        with open(f"/proc/{pid}/stat") as f:
            fields = f.read().rsplit(")", 1)[1].split()
    except OSError:
        return 0.0
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def cpu_model():
    """The CPU's name, with its family and model numbers: a virtual machine's name says little."""
    with open("/proc/cpuinfo") as f:
        fields = dict(line.split(":", 1) for line in f.read().split("\n\n")[0].splitlines() if ":" in line)
    get = {k.strip(): v.strip() for k, v in fields.items()}.get
    return f"{get('model name', 'unknown')} (family {get('cpu family')}, model {get('model')})"


def drop_caches():
    subprocess.run("sync; echo 3 | sudo -n tee /proc/sys/vm/drop_caches >/dev/null", shell=True, check=True)


class Server:
    def __init__(self, binary, folder, out, label, trace=True):
        self.binary, self.folder = binary, folder
        self.trace = out / f"{label}-trace-{{pid}}.jsonl" if trace else None
        self.launched = time.time()
        self.process = subprocess.Popen([binary / "horizon-server", "--dir", folder, "run"], cwd=folder,
                                        env=server_env(self.trace), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, text=True, errors="replace")
        self.watcher = Watcher(self.process.pid)
        self.output = Lines(self.process.stdout, out / f"{label}-server.log")

    def console(self, line):
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()

    def wait_up(self, port, since, timeout):
        """(Done seen, status answered) after `since`."""
        answered = []

        def probe():
            while not self.watcher.done and not answered:
                if game_answers(port):
                    answered.append(time.time())
                time.sleep(0.01)

        prober = threading.Thread(target=probe, daemon=True)
        prober.start()
        done = wait_for("`Done (`", lambda: self.output.first("Done (", since), timeout, self.process)
        return done, wait_for("status answer", lambda: answered[0] if answered else None, timeout, self.process)

    def stop(self):
        if self.process.poll() is None:
            try:
                self.console("stop")
                self.process.wait(300)
            except (BrokenPipeError, subprocess.TimeoutExpired):
                self.process.kill()
                self.process.wait()
                print("warning: the server had to be killed", file=sys.stderr)
        # A killed supervisor can leave its game saving into the folder the next run clears.
        for game in self.watcher.games:
            if game["exited"] is None:
                try:
                    wait_for("the game to exit", lambda: game["exited"], 60)
                except RuntimeError:
                    os.kill(game["pid"], signal.SIGKILL)
        self.watcher.done = True


class Bots:
    """`horizon-bots --reconnect`, and which bots are in play as its event lines tell."""

    def __init__(self, binary, port, args, out, label, behaviour="idle", extra=()):
        self.n = args.bots
        self.process = subprocess.Popen(
            [binary / "horizon-bots", "--server", f"127.0.0.1:{port}", "--bots", str(args.bots), "--reconnect",
             "--behaviour", behaviour, "--height", "0", "--join-every", str(args.join_every), "--seconds", "100000",
             "--view-distance", str(args.view), "--stdin-stop", "--report", str(out / f"{label}-bots.json"), *extra],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.output = Lines(self.process.stdout, out / f"{label}-bots.log")

    def events(self):
        for _, line in list(self.output.lines):
            if line.startswith('{"') and '"event"' in line:
                e = json.loads(line)
                yield e["event"], e["bot"], e["unix_ms"] / 1000

    def in_play(self, until=float("inf")):
        """The bots in play (at `until`)."""
        last = {bot: what for what, bot, at in sorted(self.events(), key=lambda e: e[2]) if at <= until}
        return {bot for bot, what in last.items() if what == "ready"}

    def returned(self, since):
        """{bot: when it came back to play} for the bots in play now that were out of play at or after `since`."""
        out = set(range(self.n)) - self.in_play(since)
        back = {}
        for what, bot, at in sorted(self.events(), key=lambda e: e[2]):
            if at < since:
                continue
            if what == "lost":
                out.add(bot)
                back.pop(bot, None)
            elif bot in out:
                back.setdefault(bot, at)
        return back

    def wait_all(self, count, limit, server):
        """Waits until `count()` reaches every bot, at most `limit` seconds: a stuck bot is given up on."""
        end = time.time() + limit
        while count() < self.n and time.time() < end:
            if server.process.poll() is not None:
                raise RuntimeError("the server ended while the bots joined")
            time.sleep(0.05)

    def stop(self):
        if self.process.poll() is None:
            try:
                self.process.stdin.write("stop\n")
                self.process.stdin.flush()
                self.process.wait(30)
            except (BrokenPipeError, subprocess.TimeoutExpired):
                self.process.kill()
                self.process.wait()


def spot(i, bots):
    """Bot i's spot on a square grid round the origin. The origin's own cell is left out (the bot there takes the
    one after the last): a player saved at the world spawn may never finish joining with regions on."""
    side = math.ceil(math.sqrt(bots + 1))
    if (i % side, i // side) == (side // 2, side // 2):
        i = bots
    return (i % side - side // 2) * SPACING, (i // side - side // 2) * SPACING


def spread_bots(server, bots, args, height=120):
    server.console("gamerule respawn_radius 0")
    for i in range(args.bots):
        x, z = spot(i, args.bots)
        server.console(f"tp Bot{i} {x} {height} {z}")
        time.sleep(0.05)


def step_times(trace_path):
    """(name, thread, start, end) on the wall clock, and {mark: time}."""
    events = read_trace(trace_path)
    origin = next((e["args"]["unix_us"] for e in events if e.get("name") == "trace.origin"), None)
    if origin is None:
        return [], {}
    threads = {e["tid"]: e["args"]["name"] for e in events if e.get("ph") == "M"}
    at = lambda us: (origin + us) / 1e6
    steps, marks = [], {}
    for e in events:
        if e.get("ph") == "X":
            steps.append((e["name"], threads.get(e["tid"], "?"), at(e["ts"]), at(e["ts"] + e["dur"])))
        elif e.get("ph") == "i":
            marks.setdefault(e["name"], at(e["ts"]))
    return steps, marks


def phase_steps(window, steps):
    """{(thread, name): ms inside the window}; many workers of one name share a row."""
    out = {}
    for name, thread, start, end in steps:
        inside = min(end, window[1]) - max(start, window[0])
        if inside > 0:
            key = (thread.rstrip("0123456789- "), name)
            out[key] = out.get(key, 0.0) + inside * 1000
    return out


def run_once(args, binary, folder, out, label):
    port = free_port()
    prepare(args, binary, folder, port)
    if args.world:
        copy_world(args.world, folder / "world")
    if args.empty_cache:
        shutil.rmtree(folder / ".horizon-cache", ignore_errors=True)
    os.sync()
    if args.cold:
        drop_caches()
    result = {"label": label}
    server = Server(binary, folder, out, label)
    bots = None
    try:
        done, answered = server.wait_up(port, server.launched, args.timeout)
        first = wait_for("the game process", lambda: server.watcher.games[0], 5)
        result["startup"] = {"launch_to_spawn": (first["spawned"] - server.launched) * 1000,
                             "launch_to_done": (done - server.launched) * 1000,
                             "launch_to_status": (answered - server.launched) * 1000}
        first_window = {"startup": (server.launched, answered)}
        if not args.startup_only:
            bots = Bots(binary, port, args, out, label)
            joined = time.time()
            bots.wait_all(lambda: len(bots.in_play()), args.rejoin_limit, server)
            result["joined"] = len(bots.in_play())
            if not args.world:
                spread_bots(server, bots, args)
            time.sleep(args.settle)
            result["join_ms"] = (time.time() - joined) * 1000
            if args.empty_cache:
                shutil.rmtree(folder / ".horizon-cache", ignore_errors=True)
            if args.cold:
                drop_caches()
            trigger = time.time()
            stat0 = host_cpu()
            if args.countdown:
                server.console("restart")
                restart = None
                t0 = wait_for("the end of the countdown",
                              lambda: server.output.first("Stopping server", trigger), 90, server.process)
            else:
                restart = subprocess.Popen([binary / "horizon-server", "--dir", folder, "restart"],
                                           stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
                t0 = trigger
            old = wait_for("the old process to exit",
                           lambda: first if first["exited"] is not None else None, args.timeout, server.process)
            new = wait_for("the new process", lambda: server.watcher.games[1] if len(server.watcher.games) > 1 else None,
                           args.timeout, server.process)
            done2, answered2 = server.wait_up(port, new["spawned"], args.timeout)
            limit = max(0.0, answered2 + args.rejoin_limit - time.time())
            sampled, used = time.time(), (process_cpu(new["pid"]), process_cpu(bots.process.pid))
            bots.wait_all(lambda: len(bots.returned(t0)), limit, server)
            span = time.time() - sampled
            if span > 0:  # cores busy while the bots came back
                result["rejoin_cores"] = {"server": (process_cpu(new["pid"]) - used[0]) / span,
                                          "bots": (process_cpu(bots.process.pid) - used[1]) / span}
            stat1 = host_cpu()
            result["steal_pct"] = 100 * (stat1[1] - stat0[1]) / max(1, stat1[0] - stat0[0])
            # A bot that dropped again leaves the count.
            time.sleep(3)
            back = {bot: at for bot, at in bots.returned(t0).items() if at <= answered2 + args.rejoin_limit}
            if restart:
                restart.wait(60)
            # Per bot, from the status answer. A run with a bot missing has no `rejoin` or `downtime`.
            waits = sorted((at - answered2) * 1000 for at in back.values())
            result["back"] = len(waits)
            result["complete"] = len(waits) == args.bots
            if waits:
                rank = lambda q: waits[max(0, math.ceil(q * len(waits)) - 1)]
                result["rejoin_bots"] = {"p50": rank(0.5), "p95": rank(0.95), "last": waits[-1]}
            last = max(back.values(), default=answered2)
            times = [t0, old["exited"], new["spawned"], done2, answered2, last]
            result["phases"] = {name: (b - a) * 1000 for name, a, b in zip(PHASES, times, times[1:])}
            if result["complete"]:
                result["phases"]["downtime"] = (last - t0) * 1000
            else:
                del result["phases"]["rejoin"]
            stopping = server.output.first("Stopping server", trigger)
            result["trigger_to_stopping_ms"] = (stopping - trigger) * 1000 if stopping else None
            windows = dict(zip(PHASES, zip(times, times[1:])))
            result["rss_mb"] = {"old": old["peak_mb"], "new": new["peak_mb"]}
            result["log_regions"] = sum("region" in line.lower() for _, line in server.output.lines)
        else:
            time.sleep(args.settle)
            result["rss_mb"] = {"old": first["peak_mb"]}
    finally:
        if bots:
            bots.stop()
        server.stop()
    result["steps"] = {}
    old_steps, old_marks = step_times(str(server.trace).format(pid=first["pid"]))
    for name, window in first_window.items():
        result["steps"][name] = [[*k, v] for k, v in phase_steps(window, old_steps).items()]
    if "phases" in result:
        new_steps, new_marks = step_times(str(server.trace).format(pid=new["pid"]))
        for name, window in windows.items():
            if name == "downtime":
                continue
            steps = old_steps if name == "stop" else new_steps
            result["steps"][name] = [[*k, v] for k, v in phase_steps(window, steps).items()]
        if "stop.exit" in old_marks:
            result["teardown_ms"] = (old["exited"] - old_marks["stop.exit"]) * 1000
        if "stop.game_dropped" in old_marks:
            result["game_drop_ms"] = (old_marks["stop.game_dropped"] - old_marks["stop.server_done"]) * 1000
        if "stop.server_done" in old_marks:
            result["drop_ms"] = (old_marks["stop.exit"] - old_marks["stop.server_done"]) * 1000
    return result


def spread_line(values):
    values = sorted(values)
    quartile = lambda q: values[min(len(values) - 1, int(q * (len(values) - 1) + 0.5))]
    d = 1 if values[-1] < 20 else 0  # cores and percentages need a decimal
    return (f"{statistics.median(values):8.{d}f}  [{values[0]:.{d}f}..{values[-1]:.{d}f}]"
            f" iqr {quartile(0.25):.{d}f}..{quartile(0.75):.{d}f}")


def summarize(results, labels, floor):
    rows = [("startup: launch→spawn", lambda r: r["startup"]["launch_to_spawn"]),
            ("startup: launch→Done", lambda r: r["startup"]["launch_to_done"]),
            ("startup: launch→status", lambda r: r["startup"]["launch_to_status"])]
    if any("phases" in r for r in results):
        rows += [(name, lambda r, name=name: r["phases"].get(name)) for name in PHASES]
        rows += [("bots back (a count)", lambda r: r["back"])]
        rows += [(f"per bot, status→back: {k}", lambda r, k=k: r.get("rejoin_bots", {}).get(k))
                 for k in ("p50", "p95", "last")]
        rows += [("trigger→Stopping server", lambda r: r.get("trigger_to_stopping_ms")),
                 ("old: the game's drop", lambda r: r.get("game_drop_ms")),
                 ("old: drop (in process)", lambda r: r.get("drop_ms")),
                 ("old: teardown after main", lambda r: r.get("teardown_ms")),
                 ("cores busy during rejoin, server", lambda r: r.get("rejoin_cores", {}).get("server")),
                 ("cores busy during rejoin, bots", lambda r: r.get("rejoin_cores", {}).get("bots")),
                 ("CPU time stolen, % (restart)", lambda r: r.get("steal_pct")),
                 ("peak RSS MB, old", lambda r: r["rss_mb"]["old"]),
                 ("peak RSS MB, new", lambda r: r["rss_mb"]["new"])]
    else:
        rows += [("peak RSS MB", lambda r: r["rss_mb"]["old"])]
    medians = {}
    for label in labels:
        runs = [r for r in results if r["bin"] == label and "complete" in r]
        if runs:
            print(f"{label}: {sum(r['complete'] for r in runs)}/{len(runs)} runs complete"
                  " (rejoin and downtime count only those)")
    for title, get in rows:
        unit = "" if "cores" in title or "%" in title or "count" in title or "MB" in title else "ms, "
        print(f"-- {title} ({unit}median [min..max])")
        for label in labels:
            values = [get(r) for r in results if r["bin"] == label and get(r) is not None]
            if values:
                medians[(title, label)] = statistics.median(values)
                delta = ""
                if label != labels[0] and (title, labels[0]) in medians:
                    delta = f"  Δ {statistics.median(values) - medians[(title, labels[0])]:+.0f}"
                print(f"   {label:<10} {spread_line(values)} n={len(values)}{delta}")
    for label in labels:
        runs = [r for r in results if r["bin"] == label]
        for phase in ("startup", *PHASES[:-1]):
            totals = {}
            for r in runs:
                for thread, name, ms in r["steps"].get(phase, []):
                    totals.setdefault((thread, name), []).append(ms)
            top = sorted(((statistics.median(v), k, len(v)) for k, v in totals.items()), reverse=True)
            if top:
                print(f"== {label} {phase}: named steps (median ms inside the phase)")
                for ms, (thread, name), n in top:
                    if ms >= floor:
                        print(f"   {ms:8.0f}  {name:<36} [{thread}] ({n}/{len(runs)})")


def make_world(args, binary, folder, out):
    """Bots spread over a grid and explore outwards (`--explore` seconds); then, on a restarted server, they go
    back to their spots and stay, so their player data is saved there. It is made in the scratch folder and
    moved to `--make-world` once every session is done; an existing path there is never touched."""
    args.world, world = None, Path(args.make_world).resolve()
    if world.exists():
        sys.exit(f"--make-world {world} exists already; name a new folder")
    port = free_port()
    prepare(args, binary, folder, port)
    sessions = ([("explore", args.explore)] if args.explore else []) + [("idle", 20)]
    for behaviour, seconds in sessions:
        # A server of its own each: the second bots join a freshly started one, as after a restart.
        server = Server(binary, folder, out, f"make-{behaviour}", trace=False)
        bots = None
        try:
            server.wait_up(port, server.launched, args.timeout)
            extra = ["--explore-distance", str(args.explore * 22)] if behaviour == "explore" else []
            bots = Bots(binary, port, args, out, f"make-{behaviour}", behaviour, extra)
            wait_for("every bot in play", lambda: len(bots.in_play()) == args.bots, args.timeout, server.process, 0.5)
            spread_bots(server, bots, args)
            time.sleep(seconds)
            if behaviour == "idle":
                wait_for("every bot in play", lambda: len(bots.in_play()) == args.bots, args.timeout,
                         server.process, 0.5)
        finally:
            if bots:
                bots.stop()
            server.stop()
    shutil.move(folder / "world", world)
    subprocess.run(["du", "-sh", world], check=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--bin", action="append", required=True, help="folder of binaries (repeat to compare)")
    ap.add_argument("--world", help="a world folder (it holds level.dat): every run gets a fresh copy")
    ap.add_argument("--seed", type=int, default=12345)
    ap.add_argument("--bots", type=int, default=80)
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--view", type=int, default=10)
    ap.add_argument("--proxy", choices=("on", "off"), default="off")
    ap.add_argument("--startup-only", action="store_true", help="no bots, no restart")
    ap.add_argument("--cold", action="store_true", help="drop the disk cache before the start and the restart")
    ap.add_argument("--empty-cache", action="store_true", help="delete .horizon-cache before the start and restart")
    ap.add_argument("--countdown", action="store_true", help="restart with /restart and its 60 s countdown")
    ap.add_argument("--join-every", type=float, default=0.1)
    ap.add_argument("--settle", type=float, default=20, help="seconds between every bot in play and the restart")
    ap.add_argument("--timeout", type=float, default=600)
    ap.add_argument("--rejoin-limit", type=float, default=120,
                    help="seconds a bot has to be back in play before it is given up on (the run is incomplete)")
    ap.add_argument("--floor", type=float, default=20, help="hide steps shorter than this (ms)")
    ap.add_argument("--work", default="~/restart-bench", help="scratch folder; --out defaults inside it")
    ap.add_argument("--out", help="logs, traces and results.json")
    ap.add_argument("--make-world", help="make the large world here instead of measuring")
    ap.add_argument("--explore", type=float, default=600, help="seconds the bots explore in --make-world")
    args = ap.parse_args()
    work = Path(args.work).expanduser().resolve()
    for option, value in (("--world", args.world), ("--make-world", args.make_world)):
        if value:
            refuse_in_work(option, Path(value).expanduser().resolve(), work)
    raise_stack()
    out = Path(args.out).expanduser().resolve() if args.out else work / time.strftime("out-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    bins = [Path(b).expanduser().resolve() for b in args.bin]
    if args.world:
        args.world = Path(args.world).expanduser().resolve()
    if args.make_world:
        make_world(args, bins[0], work / "make", out)
        return
    labels = [b.name for b in bins]
    if len(set(labels)) != len(labels):
        ap.error("each --bin folder needs a name of its own: it names the runs")
    print(f"host: {os.cpu_count()} x {cpu_model()}", flush=True)
    folders = [work / f"server-{label}" for label in labels]
    # One start per binary first fills its `.horizon-cache`, as a server that has run before has it.
    for binary, folder, label in zip(bins, folders, labels):
        claim(folder)
        shutil.rmtree(folder)
        prime = argparse.Namespace(**{**vars(args), "startup_only": True, "cold": False, "empty_cache": False,
                                      "settle": 2})
        run_once(prime, binary, folder, out, f"{label}-prime")
    results = []
    for run in range(args.runs):
        for binary, folder, label in zip(bins, folders, labels):
            try:
                result = run_once(args, binary, folder, out, f"{label}-{run + 1}")
            except (RuntimeError, subprocess.CalledProcessError) as e:
                print(f"{label} run {run + 1} failed: {e}", flush=True)
                continue
            result["bin"] = label
            results.append(result)
            (out / "results.json").write_text(json.dumps(results))
            shown = {k: round(v) for k, v in {**result["startup"], **result.get("phases", {})}.items()}
            if "steal_pct" in result:
                shown["steal%"] = round(result["steal_pct"], 1)
                shown.update({f"{k}_cores": round(v, 1) for k, v in result.get("rejoin_cores", {}).items()})
            if "back" in result:
                shown["back"] = f"{result['back']}/{args.bots}"
                shown.update({k: round(v) for k, v in result.get("rejoin_bots", {}).items()})
                if not result["complete"]:
                    shown["INCOMPLETE"] = True
            print(f"{label} run {run + 1}: {json.dumps(shown)} rss {result['rss_mb']}", flush=True)
    summarize(results, labels, args.floor)
    print(f"results: {out}")


if __name__ == "__main__":
    main()
