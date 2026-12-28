"""Optional real-table regression for the NZ-TT 1.1 Theatre of Magic VPX."""
import os
from pathlib import Path
from types import SimpleNamespace
import unittest

import autoplay
import table_corpus as corpus


@unittest.skipUnless(os.getenv("VPW_TOM_TABLE") and os.getenv("VPW_ROMS"),
                     "Set VPW_TOM_TABLE and VPW_ROMS to use local files")
class TheatreOfMagicTests(unittest.TestCase):
    def test_arcade_rom_serves_and_launches_through_the_table_script(self):
        table = Path(os.environ["VPW_TOM_TABLE"])
        roms = Path(os.environ["VPW_ROMS"])
        parent = roms / "tom_13.zip"
        self.assertTrue(table.is_file(), table)
        self.assertTrue(parent.is_file(), parent)
        probe = corpus.build_probe(True)
        reference = bool(os.getenv("VPW_PINMAME_DLL"))
        args = SimpleNamespace(scripts=corpus.ROOT / "web/src/scripts", seconds=60 if reference else 240,
                               roms=[roms], physics_profile=None, timeout=300)
        # Keep both original cold starts. With local physics on older VPX
        # items, seeds 2 and 5 traverse the mirror, while seed 1 bypasses it.
        for seed in ((1, 2) if reference else (1, 2, 5)):
            with self.subTest(seed=seed):
                result = autoplay.session(probe, table, args, seed)
                self.assertIn(result["status"], ("completed", "unverified"),
                              result.get("error") or result.get("errors") or result.get("serve"))
                self.assertEqual(result["loaded_set"], "tom_13")
                self.assertEqual(result["rom_hashes"]["tom_13"], corpus.fingerprint(parent))
                self.assertFalse(result["errors"])
                serve = result["serve"]
                self.assertEqual((serve["coil"], serve["switch"]), (1, 15))
                self.assertIsNotNone(serve["release_ms"])
                self.assertIsNotNone(serve["shooter_ms"])
                self.assertIsNotNone(serve["upper_ms"])
                self.assertLess(serve["release_ms"], serve["shooter_ms"])
                self.assertLess(serve["shooter_ms"], serve["upper_ms"])
                self.assertIn("switches_hit", result["handlers"])
                self.assertIn("switches_unhit", result["handlers"])
                if not reference:
                    self.assertEqual(result["status"], "completed", result["game_state"])
                    state = result["game_state"]
                    self.assertEqual(state["served"], [1, 2, 3])
                    self.assertEqual(state["remaining"], 0)
                    self.assertGreater(state["score"], 0)
                    self.assertLess(state["started_ms"], state["over_ms"])
                    self.assertLessEqual(state["over_ms"], result["ticks"])
                    self.assertGreater(result["rom_audio"]["nonzero_after_start"], 0)
                    if seed in (2, 5):
                        self.assertIn("mirrortrigger_hit", result["handlers"])
                        self.assertIn("mirrortrigger_unhit", result["handlers"])


if __name__ == "__main__":
    unittest.main()
