import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import autoplay
import table_corpus as corpus


class CorpusTests(unittest.TestCase):
    def test_bundle_discovery_includes_loose_files_and_archive_members(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "example.VPB"
            bundle.write_bytes(b"standalone")
            archive = root / "collection.zip"
            with ZipFile(archive, "w") as entries:
                entries.writestr("nested/edition.vpb", b"nested")
            received = []
            for path in corpus.candidates([root]):
                corpus.scan(path, root / "scratch", lambda file, _: received.append(file.read_bytes()))
            self.assertCountEqual(received, [b"standalone", b"nested"])

    def test_profile_override_preserves_the_scenario_and_checks_the_engine(self):
        from types import SimpleNamespace

        args = SimpleNamespace(scripts="scripts", seconds=12, roms=["roms"],
                               timeout=120, physics_profile="10.9")
        with patch.object(corpus.subprocess, "run") as run:
            run.return_value = SimpleNamespace(
                stdout=json.dumps({"status": "passed", "physics_profile": "10.8"}),
                stderr="", returncode=0)
            result = corpus.run_probe("probe", "table.vpx", args, {"scenario": "circus_rotor"})
            self.assertEqual(result["status"], "failed")
            self.assertEqual(run.call_args.args[0][-3:], ["--physics-profile", "10.9", "--circus-rotor"])
            args.physics_profile = None
            result = corpus.run_probe("probe", "table.vpx", args, {})
            self.assertEqual(result["status"], "passed")
            self.assertNotIn("--physics-profile", run.call_args.args[0])

    def test_autoplay_rejects_a_mismatched_seed_and_an_interrupted_process(self):
        from types import SimpleNamespace

        args = SimpleNamespace(scripts="scripts", seconds=240, roms=["roms"],
                               timeout=120, physics_profile="10.9")
        with patch.object(autoplay.subprocess, "run") as run:
            run.return_value = SimpleNamespace(
                stdout=json.dumps({"status": "completed", "physics_profile": "10.9", "seed": 4}),
                stderr="", returncode=0)
            self.assertEqual(autoplay.session("probe", "table.vpx", args, 3)["status"], "failed")
            run.return_value.returncode = 1
            self.assertEqual(autoplay.session("probe", "table.vpx", args, 4)["status"], "failed")
            run.side_effect = autoplay.subprocess.TimeoutExpired("probe", 120)
            self.assertEqual(autoplay.session("probe", "table.vpx", args, 4)["error"],
                             "wall-clock timeout")

    def test_autoplay_runs_unique_tables_and_preserves_incomplete_results(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with ZipFile(root / "tables.zip", "w") as archive:
                archive.writestr("table.vpx", b"VPX")
                archive.writestr("copy.vpx", b"VPX")
            report = root / "games.jsonl"

            def play(_, path, args, seed):
                self.assertEqual(path.read_bytes(), b"VPX")
                return {"status": "completed" if seed == 3 else "timeout", "ticks": 1000}

            with patch("sys.argv", ["autoplay", str(root), "--roms", str(root),
                                    "--runs", "2", "--seed", "3", "--workers", "2",
                                    "--report", str(report)]), \
                    patch.object(corpus, "build_probe"), patch.object(autoplay, "session", play):
                self.assertEqual(autoplay.main(), 1)
            rows = [json.loads(line) for line in report.read_text(encoding="utf-8").splitlines()]
            self.assertEqual([(r["seed"], r["status"]) for r in rows],
                             [(3, "completed"), (4, "timeout")])

    def test_optional_strict_mode_keeps_unverified_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            table = Path(tmp) / "game.vpx"
            table.write_bytes(b"table")
            report = Path(tmp) / "session.jsonl"
            argv = ["autoplay", str(table), "--roms", tmp, "--report", str(report)]
            for strict, expected in [(False, 0), (True, 1)]:
                result = {"status": "unverified", "ticks": 1000, "game_state": {
                    "started_ms": 50, "score": 100, "current_ball": 1,
                    "balls_per_game": 3, "remaining": 2, "extra_balls": None,
                }}
                with patch("sys.argv", argv + (["--require-completed"] if strict else [])), \
                        patch.object(autoplay.time, "monotonic", return_value=1.0), \
                        patch.object(corpus, "build_probe"), \
                        patch.object(autoplay, "session", return_value=result):
                    self.assertEqual(autoplay.main(), expected)
                row = json.loads(report.read_text(encoding="utf-8"))
                self.assertEqual(row["game_state"]["remaining"], 2)
                self.assertEqual(row["status"], "unverified")

    def test_directed_shot_requires_events_and_switch_together(self):
        handlers = ["leftslingshot_slingshot", "leftslingshot_timer"]
        check = {"handlers": [], "outputs": [],
                 "directed": {"LeftSlingshot": {"handlers": handlers, "switch": 44}}}
        shots = [{"handlers": handlers, "closed": []}, {"handlers": [], "closed": [44]}]
        row = {"completed_part_handlers": handlers, "directed": {"LeftSlingshot": shots}}
        self.assertTrue(corpus.unmet_expectations(check, row))
        shots[0]["closed"].append(44)
        self.assertEqual(corpus.unmet_expectations(check, row), [])
        shots[0]["handlers"] = handlers[:1]
        self.assertTrue(corpus.unmet_expectations(check, row))

    def test_nested_paths_zip_alias_and_corruption(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tables = root / "tables"
            tables.mkdir()
            (tables / "a.VPX").write_bytes(b"table A")
            with ZipFile(root / "pack.zip", "w") as archive:
                archive.writestr("subfolder/copy.vpx", b"table A")
                archive.writestr("another/table.vpx", b"table B")
                archive.writestr("manual.txt", b"other file")
            (root / "broken.zip").write_bytes(b"unreadable")
            report = root / "report.json"
            with patch("sys.argv", ["test", str(root), "--report", str(report)]), \
                    patch.object(corpus, "build_probe"), \
                    patch.object(corpus, "run_probe", side_effect=lambda *_: {"status": "passed"}) as probe:
                self.assertNotEqual(corpus.main(), 0)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(probe.call_count, 2)
            self.assertEqual(data["counts"], {"passed": 2, "incomplete": 0, "failed": 1})
            self.assertEqual(sorted(len(r["sources"]) for r in data["tables"]), [1, 1, 2])

    def test_activity_after_a_fallback_ball_cannot_mask_a_missed_start(self):
        contract = {"set": "t2_l8", "handlers": [], "outputs": ["firmware_live"], "start_switch": 13}
        row = {"loaded_set": "t2_l8", "completed_part_handlers": [], "firmware_live": True,
               "switch_bits": "0000000000001000", "fallback_ball": True, "start_switches": [12]}
        self.assertEqual(corpus.unmet_expectations(contract, row), ["Start did not close switch 13"])
        row["start_switches"].append(13)
        self.assertEqual(corpus.unmet_expectations(contract, row), [])

    def test_baseline_detects_silent_functional_regressions(self):
        previous = {"status": "passed", "completed_part_handlers": ["left_hit", "right_hit"],
                    "audio_peak": 0.8, "firmware_live": True, "rom_hashes": {"game": "123"}}
        current = {"status": "passed", "completed_part_handlers": ["left_hit"], "audio_peak": 0}
        self.assertEqual(set(corpus.regressions(previous, current)),
                         {"right_hit", "audio_peak", "firmware_live", "ROM inputs changed"})


if __name__ == "__main__":
    unittest.main()
