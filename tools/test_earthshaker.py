"""Optional VPX 10.9 regression for Earthshaker VPW 1.1."""

import os
from pathlib import Path
from types import SimpleNamespace
import unittest

import autoplay
import table_corpus as corpus


@unittest.skipUnless(os.getenv("VPW_EARTHSHAKER_TABLE") and os.getenv("VPW_ROMS"),
                     "Set VPW_EARTHSHAKER_TABLE and VPW_ROMS to use local files")
@unittest.skipIf(os.getenv("VPW_PINMAME_DLL"), "Game state requires the Rust System 11 board")
class EarthshakerTests(unittest.TestCase):
    def test_central_ramp_and_all_three_balls_finish_with_modern_contacts(self):
        table = Path(os.environ["VPW_EARTHSHAKER_TABLE"])
        roms = Path(os.environ["VPW_ROMS"])
        expected_rom = corpus.fingerprint(roms / "esha_la3.zip")
        args = SimpleNamespace(scripts=corpus.ROOT / "web/src/scripts", seconds=240,
                               roms=[roms], physics_profile="10.9", timeout=300)
        probe = corpus.build_probe(True)
        for seed in (1, 2, 6):
            with self.subTest(seed=seed):
                result = autoplay.session(probe, table, args, seed=seed)
                self.check_game(result, expected_rom)

    def check_game(self, result, expected_rom):
        self.assertEqual(result["status"], "completed",
                         result.get("error") or result.get("game_state"))
        self.assertEqual(result["physics_profile"], "10.9")
        self.assertEqual(result["loaded_set"], "esha_la3")
        self.assertEqual(result["rom_hashes"]["esha_la3"], expected_rom)
        self.assertFalse(result["errors"])
        # Serving all balls and reaching the ramp also happened in the
        # stalled session. Only the ROM can confirm that ball three ended.
        self.assertIn("ramptrigger1_hit", result["handlers"])
        self.assertIn("ramptrigger1_unhit", result["handlers"])
        state = result["game_state"]
        self.assertEqual(state["served"], [1, 2, 3])
        self.assertEqual(state["remaining"], 0)
        self.assertGreater(state["score"], 0)
        self.assertLess(state["first_motion_ms"][2], state["over_ms"])


if __name__ == "__main__":
    unittest.main()
