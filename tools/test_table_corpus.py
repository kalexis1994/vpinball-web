import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import table_corpus as corpus


class CorpusTests(unittest.TestCase):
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
