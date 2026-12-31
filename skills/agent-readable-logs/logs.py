#!/usr/bin/env python3
"""Logs that people and coding agents can read a little at a time.

  python3 scripts/logs.py read  logs/dev.log [-n 50] [--level warn] [--id ID] [--find TEXT]
  python3 scripts/logs.py check logs/dev.log [more logs]
  python3 scripts/logs.py run   NAME -- COMMAND [ARGUMENTS]

read   prints the newest lines that fit, at most 200, and never a whole log.
check  tests that each line is one event in the agreed shape. Exits with 1 if not.
run    runs a command, writes its output to logs/NAME.log in that shape, keeps
       its exit code, hides what looks like a password, and ends with what failed, why, and what to do next.

One event is one line of JSON, with no objects or lists in it:
  {"ts": "2026-01-31T09:12:01Z", "level": "info", "msg": "order saved", "service": "api", "trace_id": "..."}

From Kothar's skill agent-readable-logs, version 1. Python 3.8, no packages.
"""
import argparse, collections, datetime, json, os, re, subprocess, sys, uuid

LEVELS = ["trace", "debug", "info", "warn", "error", "fatal"]
NEEDED = ["ts", "level", "msg", "service"]
KEY = re.compile(r"^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$")
SECRET = re.compile(r"(^|[_.])(password|passwd|secret|token|api_?key|authorization|cookie|private_?key)$")
TIME = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?(Z|[+-]\d\d:\d\d)$")
BAD = re.compile(r"\b(\w*error|\w*exception|failed|failure|fatal|traceback|panic)\b", re.I)
FINE = re.compile(r"\b(0|no) (errors?|failed|failures?)\b", re.I)
HIDE = re.compile(r"((?:password|passwd|secret|token|api_?key|authorization|cookie|private_?key)[\"']?\s*[=:]\s*(?:bearer\s+)?[\"']?)([^\s\"',;&]+)", re.I)
MOST = 200
WIDE = 600


def problems(line):
    """What is wrong with one line, as a list of short texts."""
    try:
        event = json.loads(line)
    except ValueError:
        return ["is not JSON"]
    if not isinstance(event, dict):
        return ["is not a JSON object"]
    out = ['has no "%s"' % k for k in NEEDED if event.get(k) in (None, "")]
    if "ts" not in out and event.get("ts") and not TIME.match(str(event["ts"])):
        out.append('has a "ts" that is not like 2026-01-31T09:12:01Z')
    if event.get("level") and event["level"] not in LEVELS:
        out.append('has a "level" that is not one of ' + ", ".join(LEVELS))
    for key, value in event.items():
        if not KEY.match(key):
            out.append('has a key that is not in small_letters: "%s"' % key)
        if isinstance(value, (dict, list)):
            out.append('has an object or a list in "%s"' % key)
        if SECRET.search(key) and value not in (None, "", "[redacted]"):
            out.append('may hold a secret in "%s"' % key)
    return out


def check(paths):
    failed = False
    for path in paths:
        lines, wrong, first = 0, collections.Counter(), {}
        try:
            with open(path, encoding="utf-8") as f:
                for number, line in enumerate(f, 1):
                    if not line.strip():
                        continue
                    lines += 1
                    for p in problems(line):
                        wrong[p] += 1
                        first.setdefault(p, number)
        except (OSError, UnicodeDecodeError) as e:
            wrong["cannot be read: %s" % e] += 1
        if not lines and not wrong:
            wrong["is empty, so nothing was checked"] += 1
        failed = failed or bool(wrong)
        print("%s: %d lines, %s" % (path, lines, "%d kinds of problems" % len(wrong) if wrong else "all in the agreed shape"))
        for p, n in wrong.most_common(10):
            print("  %d times: a line %s (first in line %s)" % (n, p, first[p]) if p in first else "  " + p)
    return 1 if failed else 0


def read(path, count, level, trace, find):
    keep = collections.deque(maxlen=max(1, min(count, MOST)))
    seen = 0
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.rstrip("\n")
                if not line or (find and find.lower() not in line.lower()):
                    continue
                if level or trace:
                    try:
                        event = json.loads(line)
                    except ValueError:
                        continue
                    if not isinstance(event, dict):
                        continue
                    name = event.get("level")
                    if level and (name not in LEVELS or LEVELS.index(name) < LEVELS.index(level)):
                        continue
                    if trace and trace not in (event.get("trace_id"), event.get("run_id")):
                        continue
                seen += 1
                keep.append(line if len(line) <= WIDE else line[:WIDE] + "... (cut)")
    except OSError as e:
        print("Reading the log failed.\nReason: %s\nNext: run what writes it first, and check the path." % e, file=sys.stderr)
        return 1
    for line in keep:
        print(line)
    print("(the last %d of %d lines that fit)" % (len(keep), seen), file=sys.stderr)
    return 0


def run(name, command):
    if not re.match(r"^[a-z0-9][a-z0-9_-]*$", name) or not command:
        print("Nothing was run.\nReason: it needs a NAME in small letters, then -- and a command.\nNext: python3 scripts/logs.py run test -- COMMAND", file=sys.stderr)
        return 2
    os.makedirs("logs", exist_ok=True)
    run_id, path = uuid.uuid4().hex[:12], os.path.join("logs", name + ".log")
    # Each run has its own file, so that two runs at a time do not mix. The
    # fixed name is always the last run that ended.
    own = os.path.join("logs", "%s.%s.tmp" % (name, run_id))
    last_bad = ""
    with open(own, "w", encoding="utf-8") as log:
        def event(level, msg, **more):
            now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
            log.write(json.dumps(dict(ts=now, level=level, msg=msg, service=name, run_id=run_id, **more), ensure_ascii=False) + "\n")
            log.flush()

        event("info", "run started", program=os.path.basename(command[0]))
        try:
            child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace")
            for line in child.stdout:
                sys.stdout.write(line)
                sys.stdout.flush()
                line = HIDE.sub(r"\1[redacted]", line.rstrip())
                if line:
                    bad = BAD.search(line) and not FINE.search(line)
                    last_bad = line if bad else last_bad
                    event("error" if bad else "info", line)
            code = child.wait()
        except OSError as e:
            code, last_bad = 127, str(e)
        # A program that a signal ended has a negative code here.
        code = code if code >= 0 else 128 - code
        event("info" if code == 0 else "error", "run ended", exit_code=code)
    os.replace(own, path)
    if code:
        print("\n%s failed with exit code %d.\nReason: %s\nNext: python3 scripts/logs.py read %s --level error" % (name, code, last_bad[:300] or "it printed no error", path), file=sys.stderr)
    return code


def main():
    args = sys.argv[1:]
    if args[:1] == ["run"] and "--" in args:
        cut = args.index("--")
        return run(args[1] if cut == 2 else "", args[cut + 1:])
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="what", required=True)
    r = sub.add_parser("read")
    r.add_argument("log")
    r.add_argument("-n", type=int, default=50)
    r.add_argument("--level", choices=LEVELS)
    r.add_argument("--id", help="a trace_id or run_id")
    r.add_argument("--find")
    c = sub.add_parser("check")
    c.add_argument("logs", nargs="+")
    sub.add_parser("run", help="NAME -- COMMAND")
    a = p.parse_args(args)
    if a.what == "check":
        return check(a.logs)
    if a.what == "read":
        return read(a.log, a.n, a.level, a.id, a.find)
    return run("", [])


if __name__ == "__main__":
    sys.exit(main())
