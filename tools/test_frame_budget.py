"""Regression cases for frame pacing and comparison validity."""
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from frame_budget import compare, summarize, verify_replays


def capture():
    state = dict(romName="demo", romRunning=True, qualityTier=0, physicsProfile="10.8",
                 sceneWidth=1280, sceneHeight=720, msaa=4, transient=False)
    frames = [dict(now=t, ticks=10, presented=t != 20, step=3, physics=1, board=.5,
                   render=.5, sync=.25, movingY=None, gpu=None) for t in (0, 10, 20, 30, 40)]
    return dict(phase="attract", name="Example", revision="test", bundle="demo",
                browser="test", attempt=0, before=state, after=state.copy(),
                frames=frames, overflow=False)


class FrameBudgetTests(unittest.TestCase):
    def test_replays_require_live_rom_complete_ticks_and_matching_visuals(self):
        with TemporaryDirectory() as root:
            before, after = Path(root) / "a", Path(root) / "b"
            trace = "board running   true\n" + "".join(
                f"trace {tick} 2 abc def 123\n" for tick in range(17, 1001, 17)
            ) + "survived 1s of bad pinball\n"
            for directory in (before, after):
                directory.mkdir()
                (directory / "demo.trace").write_text(trace)
            self.assertEqual(verify_replays(after, before, ["demo"]), 58)
            for invalid in (trace.replace("true", "false"), trace.replace("trace 17 ", ""),
                            trace.replace("def 123", "def 456")):
                (after / "demo.trace").write_text(invalid)
                with self.assertRaises(ValueError):
                    verify_replays(after, before, ["demo"])

    def test_script_phases_are_already_in_step_time(self):
        data = capture()
        for frame in data["frames"]:
            frame.update(events=.1, tickTimers=.5, gameSync=.2, animation=.1, frameTimers=.1)
        baseline = summarize(data)
        for frame in data["frames"]:
            frame["tickTimers"] -= .25
            frame["step"] -= .25
        current = summarize(data)
        compare(current, baseline)
        self.assertAlmostEqual(current["scriptPhasesMs"], .75)
        self.assertAlmostEqual(current["scriptPhasesMsDelta"], -.25)
        self.assertEqual(current["cpuMsDelta"], -.25)
        self.assertEqual(current["tickTimersMsDelta"], -.25)

    def test_gaps_include_skipped_callbacks_and_gpu_is_sampled_separately(self):
        data = capture()
        data["frames"][1]["gpu"] = dict(total=2, scene=1, reflection=.5, post=.5)
        row = summarize(data)
        self.assertEqual(row["fps"], 75)
        self.assertEqual(row["p95Ms"], 20)
        self.assertEqual(row["ticksPerSecond"], 1000)
        self.assertEqual(row["otherStepMs"], 1.5)
        self.assertEqual(row["cpuMs"], 3.75)
        self.assertEqual(row["gpuMs"], 2)
        self.assertEqual(row["gpuSamples"], 1)

    def test_no_queries_are_reported_as_missing(self):
        row = summarize(capture())
        compare(row, row.copy())
        self.assertIsNone(row["gpuMsDelta"])
        self.assertEqual(row["meanMsDelta"], 0)

    def test_invalid_captures_and_incompatible_runs_are_rejected(self):
        for update in (dict(phase="launch"), dict(overflow=True)):
            with self.assertRaises(ValueError):
                summarize(capture() | update)
        data = capture()
        data["after"]["sceneWidth"] = 960
        with self.assertRaises(ValueError):
            summarize(data)
        row = summarize(capture())
        for key in ("bundle", "romName", "sceneWidth", "physicsProfile", "msaa"):
            with self.assertRaises(ValueError):
                compare(row, row | {key: "changed"})


if __name__ == "__main__":
    unittest.main()
