"""Regression cases for frame pacing and comparison validity."""
import unittest
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from compare_shaders import measure
from frame_budget import compare, summarize, verify_replays
from frame_charts import series
from shader_trials import summarize_trials


def capture():
    state = dict(romName="demo", romRunning=True, qualityTier=0, physicsProfile="10.8",
                 sceneWidth=1280, sceneHeight=720, msaa=4, transient=False)
    frames = [dict(now=t, ticks=10, presented=t != 20, step=3, physics=1, board=.5,
                   render=.5, sync=.25, movingY=None, gpu=None) for t in (0, 10, 20, 30, 40)]
    return dict(phase="attract", name="Example", revision="test", bundle="demo",
                browser="test", attempt=0, before=state, after=state.copy(),
                frames=frames, overflow=False)


class FrameBudgetTests(unittest.TestCase):
    def test_shader_deltas_pair_rounds_before_taking_the_median(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "scene.csv"
            content = ("round,variant,sceneMs,wallMs,samples\n"
                       "0,baseline,1,4,16\n0,trial,2,4,16\n"
                       "1,trial,3,4,16\n1,baseline,2,4,16\n"
                       "2,baseline,3,4,16\n2,trial,1,4,16\n")
            path.write_text(content)
            before, after = summarize_trials(path, "baseline")
            self.assertEqual(before["sceneMs"], after["sceneMs"])
            self.assertEqual(after["pairedDeltaMs"], 1)
            self.assertEqual(after["fasterRounds"], 1)
            for corrupted in (content + "2,trial,1,4,16\n", content + "3,trial,1,4,16\n",
                              content.replace("1,trial,3", "1,trial,nan")):
                path.write_text(corrupted)
                with self.assertRaises(ValueError):
                    list(summarize_trials(path, "baseline"))

    def test_shader_comparison_rejects_stale_references(self):
        with TemporaryDirectory() as root, patch("compare_shaders.subprocess.run") as run:
            directory = Path(root)
            references = directory / "authored" / "reference"
            references.mkdir(parents=True)
            for position in (0, 12, 38):
                (references / f"sample.{position}.png").touch()

            def render_without_images(command, **kwargs):
                kwargs["stdout"].write(b"offscreen MSAA 4x\nadapter: mock\n-> 1.0 ms/frame\n")
                return run.return_value

            run.return_value.returncode = 0
            run.side_effect = render_without_images
            with self.assertRaisesRegex(RuntimeError, "Invalid renderbench run"):
                measure(directory, Path("sample.vpb"), 300, "authored", 2)

    def test_gpu_charts_only_average_completed_queries(self):
        data = capture()
        with TemporaryDirectory() as root:
            path = Path(root) / "sample.json"
            path.write_text(json.dumps(data))
            self.assertNotIn("scene", series(path))
            for index in (1, 3):
                data["frames"][index]["gpu"] = dict(total=index + 2, scene=index, reflection=.5, post=.5)
            path.write_text(json.dumps(data))
            samples = series(path)
            self.assertEqual(samples["scene"], [(0, 2.)])
            self.assertEqual(samples["total"], [(0, 4.)])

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
