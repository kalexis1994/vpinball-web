"""Cold-start SPIKE 1 session regressions for the two Ghostbusters LE scripts."""

import os
from pathlib import Path
from types import SimpleNamespace
import unittest

import autoplay
import table_corpus as corpus


class GhostbustersSessions(unittest.TestCase):
    def check_game(self, result):
        self.assertEqual(result["status"], "completed",
                         result.get("error") or result.get("errors") or result.get("game_state"))
        self.assertEqual(result["loaded_set"], "gbust_117h")
        self.assertFalse(result["errors"])
        self.assertIn("drain_hit", result["handlers"])
        bus = result["spike1_bus"]
        self.assertEqual(bus["rejected"], 0)
        self.assertEqual(set(bus["versions"]), {"1", "4", "8", "9", "10", "12", "24"})
        self.assertTrue(all(version == [0, 52, 0] for version in bus["versions"].values()))
        state = result["game_state"]
        self.assertEqual(state["balls_per_game"], 3)
        self.assertEqual(state["served"], [1, 2, 3])
        self.assertEqual(state["remaining"], 0)
        self.assertGreater(state["score"], 0)
        self.assertFalse(state["inconsistent"])
        # Ball saves can fire the eject coil several times on the same ball.
        previous = state["started_ms"]
        for crossing in state["first_motion_ms"]:
            self.assertTrue(any(previous <= pulse < crossing for pulse in result["spike1_trough_ms"]))
            previous = crossing
        self.assertLess(previous, state["over_ms"])
        self.assertGreaterEqual(result["gameplay_board_activity"]["varying"], 60)
        self.assertTrue(all(peak > 0 for peak in result["gameplay_board_activity"]["peak"]))
        self.assertEqual(result["mixed_full_scale_frames"], 0)

    def play_table(self, variable):
        table = os.getenv(variable)
        if not table:
            self.skipTest(f"Set {variable} to the local VPX")
        args = SimpleNamespace(scripts=corpus.ROOT / "web/src/scripts", seconds=240,
                               roms=[Path(os.environ["VPW_ROMS"])], physics_profile="10.9",
                               timeout=420)
        probe = corpus.build_probe(False)
        for seed in (1, 3):
            with self.subTest(seed=seed):
                self.check_game(autoplay.session(probe, Path(table), args, seed))

    def test_vpw(self):
        self.play_table("VPW_GHOSTBUSTERS_VPW")

    def test_cakelancelot(self):
        self.play_table("VPW_GHOSTBUSTERS_MOD")


if __name__ == "__main__":
    unittest.main()
