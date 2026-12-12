"""Measures hometop's CPU, memory, output and startup in a private 200x50 terminal.

Usage: python3 -I scripts/bench.py OUT.json -- COMMAND [ARGS...]

Every scenario starts a fresh process with its own config and cache dirs, so the user's settings and cache are never
touched; warm scenarios copy the real cache in first.
It runs against this Mac's real AI logs and signed-in CLIs, so compare runs from the same machine only.
BENCH_RUNS (default 3) repeats each scenario and reports medians; BENCH_ONLY=a,b picks scenarios;
BENCH_SCALE=0.1 shortens every wait for a quick check of the script itself.
"""

import fcntl
import json
import os
import pty
import select
import shutil
import signal
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import time

COLUMNS, ROWS = 200, 50
SAMPLE_SECONDS = 1.0
EXIT_GRACE_SECONDS = 3.0

# name, scene, keys sent after start, seconds before measuring, seconds measured, fresh cache
SCENARIOS = [
    ("overview-nebula", "nebula", b"", 10, 60, False),
    ("overview-lily-pond", "lily", b"", 10, 60, False),
    ("overview-no-wallpaper", "none", b"", 10, 60, False),
    ("system-tab", "none", b"s", 10, 60, False),
    ("idle-after-5min", "nebula", b"", 310, 60, False),
    ("cold-cache-start", "nebula", b"", 0, 30, True),
]


def process_table():
    output = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time="], capture_output=True, text=True).stdout
    table = {}
    for line in output.splitlines():
        pid, ppid, rss, cpu_time = line.split()
        table[int(pid)] = (int(ppid), int(rss) * 1024, parse_cpu_time(cpu_time))
    return table


def parse_cpu_time(text):
    """`ps` prints cumulative CPU as [[dd-]hh:]mm:ss.cc."""
    days, _, clock = text.rpartition("-")
    seconds = 0.0
    for part in clock.split(":"):
        seconds = seconds * 60 + float(part)
    return seconds + (int(days) * 86400 if days else 0)


def descendants(table, root):
    children = {}
    for pid, (ppid, _, _) in table.items():
        children.setdefault(ppid, []).append(pid)
    members, frontier = {root}, [root]
    while frontier:
        for child in children.get(frontier.pop(), []):
            if child not in members:
                members.add(child)
                frontier.append(child)
    return members


def write_config(directory, scene):
    os.makedirs(os.path.join(directory, "hometop"))
    config = {"wallpaper": {"scene": scene, "fish": "auto", "mood": "day"}, "intervalMs": 2000}
    with open(os.path.join(directory, "hometop", "config.json"), "w") as file:
        json.dump(config, file)


def seed_cache(directory):
    """Warm scenarios start from a copy of the real cache, so a bench run never writes the user's own."""
    real = os.path.join(os.environ.get("XDG_CACHE_HOME") or os.path.expanduser("~/.cache"), "hometop")
    os.makedirs(directory)
    if os.path.isdir(real):
        for name in os.listdir(real):
            source = os.path.join(real, name)
            if os.path.isfile(source):
                shutil.copy2(source, directory)


def drain(master):
    while select.select([master], [], [], 0)[0]:
        try:
            if not os.read(master, 1 << 16):
                return
        except OSError:
            return


def stop(pid, master, members):
    """Keeps reading the terminal while the app exits: a full pty buffer would block its last writes forever."""
    os.kill(pid, signal.SIGTERM)
    deadline = time.monotonic() + EXIT_GRACE_SECONDS
    while time.monotonic() < deadline:
        drain(master)
        if os.waitpid(pid, os.WNOHANG)[0] == pid:
            break
        time.sleep(0.05)
    else:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    for member in members - {pid}:
        try:
            os.kill(member, signal.SIGKILL)
        except ProcessLookupError:
            pass
    os.close(master)


def run_once(command, name, scene, keys, warmup, seconds, fresh_cache, scale):
    warmup, seconds = warmup * scale, seconds * scale
    scratch = tempfile.mkdtemp(prefix="hometop-bench-")
    try:
        write_config(os.path.join(scratch, "config"), scene)
        env = dict(os.environ, XDG_CONFIG_HOME=os.path.join(scratch, "config"), TERM="xterm-256color", COLORTERM="truecolor")
        env["XDG_CACHE_HOME"] = os.path.join(scratch, "cache")
        if not fresh_cache:
            seed_cache(os.path.join(scratch, "cache", "hometop"))

        size = struct.pack("HHHH", ROWS, COLUMNS, 0, 0)
        pid, master = pty.fork()
        if pid == 0:
            fcntl.ioctl(sys.stdout.fileno(), termios.TIOCSWINSZ, size)
            try:
                os.execvpe(command[0], command, env)
            except OSError:
                os._exit(127)
        fcntl.ioctl(master, termios.TIOCSWINSZ, size)

        started = time.monotonic()
        first_byte = first_frame = None
        total_bytes = window_bytes = 0
        keys_sent = not keys
        members = {pid}
        last_cpu = {}
        tree_cpu = 0.0
        main_cpu_start = main_cpu_end = None
        samples = []
        deadline = started + warmup + seconds
        next_sample = started + SAMPLE_SECONDS

        while time.monotonic() < deadline:
            ready, _, _ = select.select([master], [], [], 0.05)
            now = time.monotonic()
            measuring = now - started >= warmup
            if ready:
                try:
                    chunk = os.read(master, 1 << 16)
                except OSError:
                    break
                total_bytes += len(chunk)
                if measuring:
                    window_bytes += len(chunk)
                if first_byte is None:
                    first_byte = now - started
                if first_frame is None and total_bytes >= COLUMNS * ROWS:
                    first_frame = now - started
            if not keys_sent and now - started >= 3 * scale:
                os.write(master, keys)
                keys_sent = True
            if now < next_sample:
                continue
            next_sample += SAMPLE_SECONDS
            table = process_table()
            if pid not in table:
                break
            members = descendants(table, pid)
            for member in members:
                cpu = table[member][2]
                if measuring and member in last_cpu:
                    tree_cpu += max(0.0, cpu - last_cpu[member])
                last_cpu[member] = cpu
            if measuring:
                main_cpu_end = table[pid][2]
                if main_cpu_start is None:
                    main_cpu_start = main_cpu_end
                samples.append({"t": now - started, "main_rss": table[pid][1], "tree_rss": sum(table[m][1] for m in members)})

        stop(pid, master, members)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)

    measured = samples[-1]["t"] - samples[0]["t"] if len(samples) > 1 else 0
    mb = 1024 * 1024
    percent = lambda cpu: round(100 * cpu / measured, 2) if measured else None
    return {
        "cpu_percent": percent((main_cpu_end or 0) - (main_cpu_start or 0)),
        "tree_cpu_percent": percent(tree_cpu),
        "rss_mb_avg": round(statistics.mean(s["main_rss"] for s in samples) / mb, 1) if samples else None,
        "rss_mb_max": round(max(s["main_rss"] for s in samples) / mb, 1) if samples else None,
        "tree_rss_mb_max": round(max(s["tree_rss"] for s in samples) / mb, 1) if samples else None,
        "output_kb_per_s": round(window_bytes / 1024 / measured, 1) if measured else None,
        "first_byte_s": round(first_byte, 3) if first_byte is not None else None,
        "first_frame_s": round(first_frame, 3) if first_frame is not None else None,
    }


def median(runs, key):
    values = [run[key] for run in runs if run[key] is not None]
    return round(statistics.median(values), 3) if values else None


def main():
    out, separator, *command = sys.argv[1:]
    if separator != "--" or not command:
        sys.exit(__doc__)
    only = os.environ.get("BENCH_ONLY")
    runs = int(os.environ.get("BENCH_RUNS", "3"))
    scale = float(os.environ.get("BENCH_SCALE", "1"))
    results = []
    for name, *scenario in SCENARIOS:
        if only and name not in only.split(","):
            continue
        attempts = [run_once(command, name, *scenario, scale) for _ in range(runs)]
        result = {"scenario": name, **{key: median(attempts, key) for key in attempts[0]}, "runs": attempts}
        print(json.dumps({key: value for key, value in result.items() if key != "runs"}), flush=True)
        results.append(result)
    with open(out, "w") as file:
        json.dump({"command": command, "columns": COLUMNS, "rows": ROWS, "runs": runs, "results": results}, file, indent=2)


if __name__ == "__main__":
    main()
