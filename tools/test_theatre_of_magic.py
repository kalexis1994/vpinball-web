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
        # The DLL reference only checks startup. On the Rust board seed 3
        # sends the second ball through the Vanish lock and its subway.
        for seed in ((1, 2) if reference else (1, 2, 3, 5)):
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
                    if seed in (2, 3, 5):
                        self.assertIn("mirrortrigger_hit", result["handlers"])
                        self.assertIn("mirrortrigger_unhit", result["handlers"])
                    if seed == 3:
                        self.assert_vanish_lock_released(result)

    def assert_vanish_lock_released(self, result):
        for event in ("vanishhole_hit", "sw84_hit", "sw84_unhit", "sw83_hit", "sw83_unhit"):
            self.assertIn(event, result["handlers"])
        # Top kickout is solenoid 21. A ball search alone could pulse it
        # without a ball ever reaching either of the subway switches.
        kickout_ms = result["first_pulses"][20]
        self.assertIsNotNone(kickout_ms)
        _, second_ms, third_ms = result["game_state"]["first_motion_ms"]
        self.assertLess(second_ms, kickout_ms)
        self.assertLess(kickout_ms, third_ms)


if __name__ == "__main__":
    unittest.main()
