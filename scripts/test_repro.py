import io
import subprocess
import unittest
from unittest.mock import patch

import repro


class DiagnosisTests(unittest.TestCase):
    def test_cancellation_needs_explicit_evidence_of_no_assignment(self):
        job = dict(status="completed", conclusion="cancelled", steps=[],
                   runner_id=0, runner_name=None, started_at=None)
        self.assertEqual(repro.classify(job), "unassigned-cancellation")
        for change in [
            dict(runner_id=42), dict(runner_name="host"), dict(steps=[{}]),
            dict(started_at="2026-12-28T00:00:00Z"), dict(status="queued"),
            dict(runner_id=False), dict(conclusion="skipped"),
        ]:
            self.assertEqual(repro.classify({**job, **change}), "unknown", change)
        for key in ("runner_id", "runner_name", "started_at", "steps"):
            self.assertEqual(repro.classify({k: v for k, v in job.items() if k != key}), "unknown")

    def test_failed_step_and_diagnostic_must_agree(self):
        for name, diagnostic, expected in [
            ("Set up Rust", "", "environment"),
            ("Test", "Cannot assign requested address", "environment"),
            ("Build", "No space left on device", "environment"),
            ("Test", "test pagination_fixture ... FAILED", "code-check"),
            ("Build", "error[E0308]: mismatched types", "code-check"),
            ("Format", "Diff in src/main.rs:3:", "code-check"),
            ("Test", "process exited with code 1", "unknown"),
            ("Build", "test pagination_fixture ... FAILED", "unknown"),
            ("Unknown", "Cannot assign requested address", "unknown"),
            ("Test", "test runner timed out", "unknown"),
        ]:
            step = dict(status="completed", conclusion="failure", name=name, diagnostic=diagnostic)
            job = dict(status="completed", conclusion="failure", steps=[step])
            self.assertEqual(repro.classify(job), expected, step)
            self.assertEqual(repro.classify(dict(job, steps=[step, step])), "unknown")
            self.assertEqual(repro.classify(dict(job, conclusion="success")), "unknown")

    def test_malformed_input_and_arbitrary_commands_never_execute(self):
        with patch("repro.subprocess.Popen") as spawn, patch("sys.stdin", io.StringIO("{")), \
                patch("sys.stdout", new_callable=io.StringIO) as out, patch("sys.stderr", io.StringIO()):
            self.assertEqual(repro.main(["classify"]), 2)
            self.assertEqual(out.getvalue(), "unknown\n")
            self.assertEqual(repro.main(["replay", "--", "another-command"]), 2)
            spawn.assert_not_called()


@patch("sys.stdout", new_callable=io.StringIO)
@patch("repro.time.monotonic", return_value=0)
@patch("repro.subprocess.Popen")
class ReplayTests(unittest.TestCase):
    def setUp(self):
        self.passed = (b"pagination-fixture: request\n" * 8 + b"test result: ok. 1 passed;", None)

    def test_three_runs_reserve_the_last_eight_requests(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.communicate.return_value = self.passed
        child.returncode = 0
        self.assertEqual(repro.replay(), 0)
        self.assertEqual(spawn.call_count, 3)
        self.assertIn("observed_requests=24", out.getvalue())
        self.assertIn("--exact", spawn.call_args[0][0])
        self.assertIn("pagination_fixture", spawn.call_args[0][0])

    def test_no_partial_attempt_when_remaining_budget_is_too_small(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.communicate.return_value = self.passed
        child.returncode = 0
        with patch("repro.MAX_REQUESTS", 15):
            self.assertEqual(repro.replay(), 2)
        self.assertEqual(spawn.call_count, 1)

    def test_same_hypothesis_stops_after_two_failures(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.returncode = 101
        child.communicate.return_value = (
            b"pagination-fixture: request\ntest result: FAILED. 0 passed; 1 failed;", None,
        )
        self.assertEqual(repro.replay(), 1)
        self.assertEqual(spawn.call_count, 2)

    def test_failure_before_any_request_is_inconclusive(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.returncode = 101
        child.communicate.return_value = (b"test result: FAILED. 0 passed; 1 failed;", None)
        self.assertEqual(repro.replay(), 2)
        self.assertEqual(spawn.call_count, 1)

    def test_missing_test_or_request_evidence_stops_immediately(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.returncode = 0
        for report in (b"test result: ok. 0 passed;", b"test result: ok. 1 passed;"):
            spawn.reset_mock()
            child.communicate.return_value = (report, None)
            self.assertEqual(repro.replay(), 2)
            self.assertEqual(spawn.call_count, 1)

    def test_deadline_blocks_next_attempt(self, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.returncode = 0
        child.communicate.return_value = self.passed
        clock.side_effect = [0, 0, 1, 59, 60]
        self.assertEqual(repro.replay(), 2)
        child.communicate.assert_called_once_with(timeout=59)
        self.assertEqual(spawn.call_count, 1)

    @patch("repro.os.killpg")
    def test_timeout_stops_the_whole_replay_group(self, kill, spawn, clock, out):
        child = spawn.return_value.__enter__.return_value
        child.communicate.side_effect = subprocess.TimeoutExpired("cargo", 60)
        self.assertEqual(repro.replay(), 2)
        self.assertTrue(spawn.call_args[1]["start_new_session"])
        kill.assert_called_once_with(child.pid, repro.signal.SIGKILL)
        self.assertEqual(spawn.call_count, 1)


if __name__ == "__main__":
    unittest.main()
