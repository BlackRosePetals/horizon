import csv
import io
import unittest
from unittest.mock import patch

from tools import perf_bench, tnt_chain_bench as bench


class ChainTests(unittest.TestCase):
    def test_large_cube_tiles_without_overlap_or_oversized_fills(self):
        for side in (3, 10, 99, 100):
            boxes = list(bench.slabs(side))
            bottom = 200 - side // 2
            for x, y, z, right, top, back in boxes:
                self.assertEqual((x, z, right, back), (-(side // 2),) * 2 + ((side - 1) // 2,) * 2)
                self.assertEqual(y, bottom)
                self.assertLessEqual(side * side * (top - y + 1), 32768)
                bottom = top + 1
            self.assertEqual(bottom, 200 + (side + 1) // 2)

    def setUp(self):
        self.stream = io.StringIO()
        self.report = {}

    def simulate(self, samples):
        def control(line, timeout):
            if line == "status":
                seconds, frames, ticks, count = next(samples)
                clock.return_value = seconds
                return {"screen": "playing", "frames": frames, "ticks": ticks,
                        "server": {"entities": {"minecraft:tnt": count}}}

        with patch.object(bench.time, "monotonic", return_value=0) as clock, patch.object(bench.time, "sleep"):
            bench.measure(control, 10, 60, self.stream, self.report)

    def test_stall_in_first_blast_counts_and_recovery_is_separate(self):
        self.simulate(iter([(0, 0, 0, 0), (3, 900, 60, 0), (6, 1800, 120, 1),
                            (10, 1801, 125, 72), (11, 1810, 130, 0), (13, 2410, 170, 0)]))
        self.assertEqual(self.report["baseline_fps"], 300)
        self.assertEqual(self.report["chain_fps"], 2)
        self.assertEqual(self.report["min_interval_fps"], 0.25)
        self.assertEqual(self.report["peak_active"], 72)
        self.assertEqual(self.report["recovery_fps"], 300)

    def test_single_fuse_is_not_a_chain(self):
        with self.assertRaisesRegex(RuntimeError, "no secondary"):
            self.simulate(iter([(0, 0, 0, 0), (3, 600, 60, 0), (4, 800, 80, 1),
                                (7, 1400, 140, 0), (9, 1800, 180, 0)]))

    def test_timeout_preserves_measurements_without_claiming_completion(self):
        with self.assertRaises(TimeoutError):
            self.simulate(iter([(0, 0, 0, 0), (3, 600, 60, 0), (63, 650, 80, 200)]))
        rows = list(csv.DictReader(io.StringIO(self.stream.getvalue())))
        self.assertEqual(rows[-1]["active_tnt"], "200")
        self.assertNotIn("chain_fps", self.report)


class ReportTests(unittest.TestCase):
    def trial(self, fps=100):
        return dict(complete=True, side=10, seed=42, offscreen=True, client_sha256="abc",
                    app={"name": "horizon-client", "version": "test"}, render_distance=12,
                    renderer={"size": [1280, 720], "gpu": "test", "backend": "Vulkan"},
                    baseline_fps=120, chain_fps=fps, min_interval_fps=5, recovery_fps=120,
                    first_secondary_s=4, last_active_s=6, quiet_s=6.2, peak_active=887)

    def test_v1_trial_summaries_and_histograms(self):
        runs = [self.trial(90), self.trial(110)]
        for i, run in enumerate(runs):
            run["frames"] = perf_bench.frames("tnt_trial", i, [5, 10, 1000])
        result = bench.aggregate(runs)
        self.assertEqual((result["format"], result["version"], result["kind"]),
                         ("horizon-benchmark-report", 1, "game"))
        self.assertEqual(result["conditions"]["scenario"], "tnt_chain:10x10x10")
        self.assertEqual(result["conditions"]["repeats"], 2)
        self.assertEqual(result["hardware"]["gpu"]["backend"], "vulkan")
        self.assertEqual(result["metrics"]["tnt.chain_fps"],
                         dict(n=2, mean=100, min=90, max=110, stdev=14.142, ci95=127.06))
        self.assertEqual(result["metrics"]["fps.tnt_trial.low_1pct_fps"]["mean"], 1)
        self.assertEqual([e["repeat"] for e in result["frames"]], [0, 1])
        histogram = result["frames"][0]["histogram"]
        self.assertEqual((len(histogram), sum(histogram), histogram[-1]), (24, 3, 1))

    def test_counter_only_data_has_no_invented_frame_percentiles(self):
        result = bench.aggregate([self.trial()])
        self.assertEqual(result["frames"], [])
        self.assertNotIn("fps.tnt_trial.low_1pct_fps", result["metrics"])
        self.assertIsNone(result["metrics"]["tnt.chain_fps"]["ci95"])

    def test_rejects_failed_or_incomparable_repeats(self):
        for change in (dict(complete=False), dict(side=20), dict(offscreen=False),
                       dict(renderer={"size": [640, 480]}), dict(client_sha256="different")):
            with self.subTest(change=change), self.assertRaises(ValueError):
                bench.aggregate([self.trial(), dict(self.trial(), **change)])


class SprintTests(unittest.TestCase):
    def simulate(self, ticks=400, remaining=0):
        times = iter([142, 142 + ticks])
        counts = iter([10648, remaining])

        def control(line, **kwargs):
            if line in ("command tick freeze", "setblock 0 200 11 redstone_block"):
                return {}
            if line == "command time query gametime":
                return {"chat": [f"The game time is {next(times)} tick(s)"]}
            if line == "blocks -11 189 -11 10 210 10":
                return {"counts": {"minecraft:tnt": next(counts)}}
            if line == "command tick sprint 400":
                return {"chat": ["The game is sprinting"]}
            if line == "chat-log 10":
                return {"chat": ["[Server: Sprint completed with 40 ticks per second, or 24.75 ms per tick]"]}
            if line == "status":
                return {"server": {"entities": {}}}
            raise ValueError(line)

        report = dict(mode="tick-sprint", side=22, seed=42, offscreen=True, client_sha256="abc",
                      app={"name": "horizon-client", "version": "test"}, render_distance=12,
                      renderer={"size": [1280, 720]}, complete=True)
        with patch.object(bench.time, "sleep"):
            bench.sprint(control, 22, 60, report)
        return report

    def test_sprint_uses_server_time_and_distinct_scenario(self):
        result = bench.aggregate([self.simulate()])
        self.assertEqual(result["conditions"]["scenario"], "tnt_chain:22x22x22:tick-sprint-400")
        self.assertEqual(result["metrics"]["tnt.sprint_mspt"]["mean"], 24.75)
        self.assertEqual(result["metrics"]["tnt.sprint_ms"]["mean"], 9900)
        self.assertEqual(result["frames"], [])
        self.assertNotIn("tnt.chain_fps", result["metrics"])

    def test_old_chat_lines_do_not_hide_the_final_game_time(self):
        reply = {"chat": ["The game time is 142 tick(s)", "The game time is 542 tick(s)"]}
        self.assertEqual(bench.game_time(lambda line: reply), 542)

    def test_short_sprint_fails(self):
        with self.assertRaisesRegex(RuntimeError, "saw 399"):
            self.simulate(ticks=399)

    def test_igniting_only_one_block_fails(self):
        with self.assertRaisesRegex(RuntimeError, "no secondary"):
            self.simulate(remaining=10647)
