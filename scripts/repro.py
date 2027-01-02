"""Classify a sanitized CI job or replay the fixed pagination test locally."""

import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time


def classify(job):
    if not isinstance(job, dict) or job.get("status") != "completed":
        return "unknown"
    steps = job.get("steps")
    if not isinstance(steps, list) or not all(isinstance(s, dict) for s in steps):
        return "unknown"
    if job.get("conclusion") == "cancelled":
        runner = job.get("runner_id", -1)
        if (not steps and (runner is None or (type(runner) is int and runner == 0))
                and job.get("runner_name", "?") in (None, "")
                and job.get("started_at", "?") is None):
            return "unassigned-cancellation"
        return "unknown"
    if job.get("conclusion") != "failure":
        return "unknown"
    failed = [s for s in steps if s.get("conclusion") == "failure"]
    if len(failed) != 1 or failed[0].get("status") != "completed":
        return "unknown"
    name = failed[0].get("name")
    evidence = failed[0].get("diagnostic", "")
    if not isinstance(evidence, str):
        return "unknown"
    if name in ("Set up job", "Set up Rust", "Cache cargo artifacts", "Checkout"):
        return "environment"
    if name not in ("Format", "Test", "Build", "Run"):
        return "unknown"
    if evidence in ("No space left on device", "Cannot assign requested address",
                    "Too many open files", "Address already in use"):
        return "environment"
    if ((name == "Test" and re.fullmatch(r"test .+ \.\.\. FAILED", evidence))
            or (name == "Format" and evidence.startswith("Diff in "))
            or (name in ("Build", "Test") and re.fullmatch(r"error\[E\d{4}\]: .+", evidence))):
        return "code-check"
    return "unknown"


COMMAND = (
    "cargo", "test", "--offline", "--locked", "-j1", "--manifest-path", "rust/Cargo.toml",
    "-p", "bb-cli", "--test", "cli_smoke", "--", "--exact", "pagination_fixture",
    "--nocapture", "--test-threads=1",
)
REQUESTS_PER_TEST = 8
MAX_REQUESTS = 24


def run_once(deadline):
    with subprocess.Popen(
        COMMAND, cwd=Path(__file__).resolve().parents[1], start_new_session=True,
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    ) as child:
        try:
            output, _ = child.communicate(timeout=max(0, deadline - time.monotonic()))
        except BaseException:
            # Cargo, the test harness and bb share this new process group.
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            raise
    requests = output.count(b"pagination-fixture: request")
    if child.returncode == 0 and b"test result: ok. 1 passed;" in output and requests == REQUESTS_PER_TEST:
        return "passed", requests
    if requests and child.returncode != 0 and b"test result: FAILED. 0 passed; 1 failed;" in output:
        return "failed", requests
    return "unknown", requests


def replay():
    deadline = time.monotonic() + 60
    requests = failures = 0
    for attempt in range(1, 4):
        if requests + REQUESTS_PER_TEST > MAX_REQUESTS or time.monotonic() >= deadline:
            print("budget exhausted")
            return 2
        try:
            result, count = run_once(deadline)
        except subprocess.TimeoutExpired:
            print("deadline reached, incomplete request count")
            return 2
        except OSError:
            print("could not run the local check")
            return 2
        requests += count
        print(f"attempt={attempt} result={result} observed_requests={requests}")
        if result == "unknown" or count > REQUESTS_PER_TEST or time.monotonic() >= deadline:
            return 2
        if result == "failed":
            failures += 1
            if failures == 2:
                print("same hypothesis failed twice")
                return 1
    return int(failures > 0)


def main(args):
    if args == ["classify"]:
        try:
            result = classify(json.load(sys.stdin))
        except (ValueError, RecursionError):
            result = "unknown"
        print(result)
        return 2 if result == "unknown" else 0
    if args == ["replay"] and os.name == "posix":
        return replay()
    print("usage: python3 scripts/repro.py classify | replay (POSIX)", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
