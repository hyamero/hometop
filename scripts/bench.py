"""Measures hometop's CPU, memory, output and startup in a private 200x50 terminal.

Usage: python3 -I scripts/bench.py OUT.json -- COMMAND [ARGS...]

Every scenario starts a fresh process with its own config and cache dirs, so the user's settings and cache are never
touched; warm scenarios copy the real cache in first.
It runs against this Mac's real AI logs and signed-in CLIs, so compare runs from the same machine only.
The agents-tab scenario instead gets a fake HOME with five Claude sessions and an OpenCode session, plus two http.server
listeners left orphaned in a git repo under that HOME, so they list as stale and sort first, and a real repo with two
worktrees under its ~/.worktrees, one holding a few thousand files for the size walk; all are spawned here and killed at
the end, and the run fails unless every listener's port and both worktrees are on screen and every spawned process lived
to the end.
The overview-agents scenario has the same setup on the Overview tab, to measure what scanning for dev servers costs off the Agents tab;
after measuring it switches to the Agents tab and makes the same checks there.
BENCH_RUNS (default 3) repeats each scenario and reports medians; BENCH_ONLY=a,b picks scenarios;
BENCH_SCALE=0.1 shortens every wait for a quick check of the script itself.
"""

import fcntl
import json
import os
import pty
import re
import select
import shutil
import signal
import sqlite3
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time

COLUMNS, ROWS = 200, 50
SAMPLE_SECONDS = 1.0
EXIT_GRACE_SECONDS = 3.0

# name, scene, keys sent after start, seconds before measuring, seconds measured, fresh cache, fake agent sessions
SCENARIOS = [
    ("overview-nebula", "nebula", b"", 10, 60, False, False),
    ("overview-lily-pond", "lily", b"", 10, 60, False, False),
    ("overview-no-wallpaper", "none", b"", 10, 60, False, False),
    ("system-tab", "none", b"s", 10, 60, False, False),
    ("agents-tab", "none", b"a", 10, 60, False, True),
    ("overview-agents", "none", b"", 10, 60, False, True),
    ("idle-after-5min", "nebula", b"", 310, 60, False, False),
    ("cold-cache-start", "nebula", b"", 0, 30, True, False),
]

FAKE_CLAUDE_SESSIONS = 5
OPENCODE_ROWS = 50_000
LISTENERS = 2
EXPECTED_SESSIONS = FAKE_CLAUDE_SESSIONS + 1
ANSI_SEQUENCE = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")
RUNNING_COUNT = re.compile(rb"(\d+) running")
SERVING_PORT = re.compile(r"Serving HTTP on \S+ port (\d+)")
LISTENER_START_SECONDS = 5.0
AGENTS_TAB_SECONDS = 5.0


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
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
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


def parse_lstart(text):
    """`ps` prints the day before the month on some systems and after it on others."""
    for layout in ("%a %b %d %H:%M:%S %Y", "%a %d %b %H:%M:%S %Y"):
        try:
            return time.strptime(text, layout)
        except ValueError:
            pass
    raise ValueError(f"unreadable process start {text!r}")


def utc_ctime(pid):
    """A process's start as `ctime` text in UTC, the form Claude writes as `procStart`."""
    local = subprocess.run(["ps", "-o", "lstart=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    started = time.mktime(parse_lstart(local))
    return time.asctime(time.gmtime(started))


def spawn_sleep(program, cwd, spawned):
    process = subprocess.Popen([program, "600"], cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    spawned.append(process)
    return process


def assistant_line(session_id, cwd, index):
    stamp = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
    message = {
        "id": f"msg_{index}",
        "type": "message",
        "role": "assistant",
        "model": "claude-opus-5-5",
        "content": [{"type": "text", "text": "bench reply"}],
        "usage": {"input_tokens": 10, "cache_creation_input_tokens": 100, "cache_read_input_tokens": 20000, "output_tokens": 50},
    }
    line = {"type": "assistant", "message": message, "requestId": f"req_{index}", "uuid": f"a{index}", "timestamp": stamp, "cwd": cwd, "sessionId": session_id}
    return json.dumps(line) + "\n"


def write_fake_claude(home, project, spawned):
    sessions = os.path.join(home, ".claude", "sessions")
    projects = os.path.join(home, ".claude", "projects", "-bench")
    os.makedirs(sessions)
    os.makedirs(projects)
    transcripts = []
    for index in range(FAKE_CLAUDE_SESSIONS):
        process = spawn_sleep("/bin/sleep", project, spawned)
        session_id = f"bench-{index}"
        now_ms = int(time.time() * 1000)
        session = {
            "pid": process.pid,
            "sessionId": session_id,
            "cwd": project,
            "startedAt": now_ms,
            "procStart": utc_ctime(process.pid),
            "version": "0.0.0",
            "kind": "interactive",
            "entrypoint": "cli",
            "status": "busy" if index % 2 == 0 else "idle",
            "updatedAt": now_ms,
            "statusUpdatedAt": now_ms,
        }
        with open(os.path.join(sessions, f"{process.pid}.json"), "w") as file:
            json.dump(session, file)
        path = os.path.join(projects, f"{session_id}.jsonl")
        with open(path, "w") as file:
            file.write(assistant_line(session_id, project, 0))
        transcripts.append((session_id, path))
    return transcripts


def append_transcripts(transcripts, project, stop):
    index = 1
    while not stop.wait(1.0):
        for session_id, path in transcripts:
            with open(path, "a") as file:
                file.write(assistant_line(session_id, project, index))
        index += 1


def write_fake_opencode(home, scratch, project, spawned):
    """An `opencode` process in `project` and a database of OPENCODE_ROWS messages with no index on time_updated."""
    bin_dir = os.path.join(scratch, "bin")
    os.makedirs(bin_dir)
    program = os.path.join(bin_dir, "opencode")
    shutil.copy("/bin/sleep", program)
    subprocess.run(["codesign", "-s", "-", "-f", program], check=True, capture_output=True)
    spawn_sleep(program, project, spawned)
    directory = os.path.join(home, ".local", "share", "opencode")
    os.makedirs(directory)
    db = sqlite3.connect(os.path.join(directory, "opencode.db"))
    db.execute("CREATE TABLE message (id text, session_id text, time_created integer, time_updated integer, data text)")
    # The session only matches the process if its newest row was updated after the process started.
    base = int(time.time() * 1000) - (OPENCODE_ROWS - 1) * 1000
    rows = []
    for index in range(OPENCODE_ROWS):
        created = base + index * 1000
        role = "user" if index % 2 == 0 else "assistant"
        data = {"role": role, "time": {"created": created, "completed": created + 500}, "path": {"cwd": project, "root": project}}
        if role == "assistant":
            data.update(modelID="claude-opus-5-5", tokens={"input": 10, "output": 50, "reasoning": 0, "cache": {"read": 2000, "write": 100}})
        rows.append((f"msg_{index}", "ses_bench", created, created + 500, json.dumps(data)))
    db.executemany("INSERT INTO message VALUES (?, ?, ?, ?, ?)", rows)
    db.commit()
    db.close()


def read_line(stream, deadline):
    line = b""
    while not line.endswith(b"\n"):
        if not select.select([stream], [], [], max(0.0, deadline - time.monotonic()))[0]:
            raise RuntimeError(f"no line from a listener in time, got {line!r}")
        byte = os.read(stream.fileno(), 1)
        if not byte:
            raise RuntimeError(f"a listener closed its output, got {line!r}")
        line += byte
    return line.decode()


def write_fake_listeners(home, orphans):
    """Each listener is started through a shell that exits at once, leaving it orphaned in a repo under the fake HOME.
    Returns the ports they chose; `orphans` gets their pids, which are not our children and are killed by pid."""
    repo = os.path.join(home, "server-repo")
    os.makedirs(os.path.join(repo, ".git"))
    ports = []
    for _ in range(LISTENERS):
        launcher = subprocess.Popen(
            ["/bin/sh", "-c", '"$@" & echo $!', "sh", sys.executable, "-I", "-u", "-m", "http.server", "0", "--bind", "127.0.0.1"],
            cwd=repo,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        deadline = time.monotonic() + LISTENER_START_SECONDS
        orphans.append(int(read_line(launcher.stdout, deadline)))
        launcher.wait()
        serving = SERVING_PORT.search(read_line(launcher.stdout, deadline))
        if not serving:
            raise RuntimeError("http.server did not say which port it serves")
        ports.append(int(serving.group(1)))
        launcher.stdout.close()
    return ports


WORKTREE_FILES = 3000
WORKTREE_NAMES = (b"bench-repo/bench-a", b"bench-repo/bench-b")


def bench_git(cwd, *args):
    subprocess.run(
        ["git", "-c", "user.name=bench", "-c", "user.email=bench@example.invalid", "-c", "init.defaultBranch=main", *args],
        cwd=cwd,
        env={key: value for key, value in os.environ.items() if key not in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE")}
        | {"GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1"},
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def write_fake_worktrees(home):
    """A repo with two linked worktrees under the fake HOME's ~/.worktrees, so the worktrees poller has git to ask and
    a tree to walk."""
    repo = os.path.join(home, "bench-repo")
    os.makedirs(repo)
    bench_git(repo, "init", "-q")
    with open(os.path.join(repo, "readme"), "w") as out:
        out.write("bench\n")
    bench_git(repo, "add", "readme")
    bench_git(repo, "commit", "-q", "-m", "first")
    for branch in ("bench-a", "bench-b"):
        bench_git(repo, "worktree", "add", "-q", "-b", branch, os.path.join(home, ".worktrees", "bench-repo", branch))
    files = os.path.join(home, ".worktrees", "bench-repo", "bench-a", "build")
    os.makedirs(files)
    for index in range(WORKTREE_FILES):
        with open(os.path.join(files, f"{index}.o"), "wb") as out:
            out.write(b"x" * 4096)


def require_worktrees(screen):
    shown = ANSI_SEQUENCE.sub(b"", bytes(screen))
    missing = [name.decode() for name in WORKTREE_NAMES if name not in shown]
    if missing:
        raise RuntimeError(f"hometop never showed the bench's worktrees {missing}")


def require_sessions(screen):
    """The Agents tab's header counts the sessions it sees; the load is only real if it counts all of them."""
    counts = RUNNING_COUNT.findall(ANSI_SEQUENCE.sub(b"", bytes(screen)))
    seen = int(counts[-1]) if counts else 0
    if seen != EXPECTED_SESSIONS:
        raise RuntimeError(f"hometop shows {seen} running sessions, expected {EXPECTED_SESSIONS}")


def require_servers(screen, ports):
    """The bench's own listeners must each be on screen, not just some count of servers."""
    shown = ANSI_SEQUENCE.sub(b"", bytes(screen))
    missing = [port for port in ports if f":{port}".encode() not in shown]
    if missing:
        raise RuntimeError(f"hometop never showed the bench's listeners on {missing}")


def require_alive(spawned):
    dead = [f"{process.args[0]} ({process.returncode})" for process in spawned if process.poll() is not None]
    if dead:
        raise RuntimeError(f"spawned processes exited during the run: {', '.join(dead)}")


def agents_tab_screen(master, ports):
    """Switches to the Agents tab and reads until it shows the bench's sessions and listeners, or time runs out."""
    os.write(master, b"a")
    screen = bytearray()
    deadline = time.monotonic() + AGENTS_TAB_SECONDS
    while time.monotonic() < deadline:
        if select.select([master], [], [], 0.05)[0]:
            screen += os.read(master, 1 << 16)
            try:
                require_sessions(screen)
                require_servers(screen, ports)
                require_worktrees(screen)
                break
            except RuntimeError:
                pass
    return screen


def child_env(scratch, home):
    env = {key: value for key, value in os.environ.items() if not key.startswith("XDG_") and key not in ("CLAUDE_CONFIG_DIR", "CODEX_HOME")}
    env.update(HOME=home, XDG_CONFIG_HOME=os.path.join(scratch, "config"), XDG_CACHE_HOME=os.path.join(scratch, "cache"))
    return env


def run_once(command, name, scene, keys, warmup, seconds, fresh_cache, fake_agents, scale):
    warmup, seconds = warmup * scale, seconds * scale
    scratch = os.path.realpath(tempfile.mkdtemp(prefix="hometop-bench-"))
    spawned = []
    orphans = []
    ports = []
    pid = master = None
    members = set()
    screen = bytearray()
    stop_writing = threading.Event()
    writer = None
    try:
        write_config(os.path.join(scratch, "config"), scene)
        if fake_agents:
            home = os.path.join(scratch, "home")
            project = os.path.join(scratch, "project")
            os.makedirs(project)
            transcripts = write_fake_claude(home, project, spawned)
            write_fake_opencode(home, scratch, project, spawned)
            ports = write_fake_listeners(home, orphans)
            write_fake_worktrees(home)
            writer = threading.Thread(target=append_transcripts, args=(transcripts, project, stop_writing), daemon=True)
            writer.start()
            env = child_env(scratch, home)
        else:
            env = dict(os.environ, XDG_CONFIG_HOME=os.path.join(scratch, "config"))
        env.update(TERM="xterm-256color", COLORTERM="truecolor")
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
                if fake_agents:
                    screen += chunk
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

        if fake_agents:
            require_alive(spawned)
            if keys != b"a":
                screen = agents_tab_screen(master, ports)
            require_sessions(screen)
            require_servers(screen, ports)
            require_worktrees(screen)
    finally:
        if pid:
            stop(pid, master, members)
        stop_writing.set()
        if writer:
            writer.join()
        for process in spawned:
            process.kill()
            process.wait()
        for orphan in orphans:
            try:
                os.kill(orphan, signal.SIGKILL)
            except ProcessLookupError:
                pass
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
