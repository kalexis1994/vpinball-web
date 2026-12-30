"""Launch and ROM audio regression for the UnclePaulie VR 2.1.4 Apollo 13 table."""
import os
from itertools import product
from pathlib import Path
from types import SimpleNamespace
import unittest

import autoplay
import table_corpus as corpus


@unittest.skipUnless(os.getenv("VPW_APOLLO13_TABLE"), "Set VPW_APOLLO13_TABLE to a local table")
class ApolloLaunchTests(unittest.TestCase):
    def test_shooter_lane_releases_all_three_numbered_balls(self):
        table = Path(os.environ["VPW_APOLLO13_TABLE"])
        embedded = table.suffix.lower() in (".vpb", ".vpw")
        roms = [] if embedded else [Path(os.environ["VPW_ROMS"])]
        probe = corpus.build_probe(True)
        args = SimpleNamespace(scripts=corpus.ROOT / "web/src/scripts", seconds=240,
                               roms=roms, physics_profile=None, timeout=300)
        # The table's own profile covers Ramp026. Forcing 10.9 also
        # reproduces the former Wall030 / Wall735 wedge on seeds 1 and 3.
        for profile, seed in product((None, "10.9"), (1, 2, 3)):
            with self.subTest(profile=profile, seed=seed):
                args.physics_profile = profile
                result = autoplay.session(probe, table, args, seed)
                self.assertEqual(result["status"], "completed",
                                 result.get("error") or result.get("game_state"))
                self.assertEqual(result["loaded_set"], "apollo13")
                if embedded:
                    self.assertIn("embedded_sha256", result["rom_requests"]["apollo13"])
                else:
                    self.assertEqual(result["rom_hashes"]["apollo13"], corpus.fingerprint(roms[0] / "apollo13.zip"))
                self.assertGreaterEqual(result["gameplay_board_activity"]["active"], 60)
                self.assertFalse(result["errors"])
                self.assertEqual(result["physics_profile"], profile or result["file_physics_profile"])
                release, launch = result["first_pulses"][:2]
                self.assertIsNotNone(release)
                self.assertIsNotNone(launch)
                self.assertLess(release, launch)
                self.assertLess(launch, result["first_upper_half"])
                for event in ("sw16_hit", "sw16_unhit", "trigger026_hit", "drain_hit"):
                    self.assertIn(event, result["handlers"])
                # Upper playfield travel alone also happened in the return loop.
                state = result["game_state"]
                self.assertEqual(state["served"], [1, 2, 3])
                self.assertGreater(state["score"], 0)
                self.assertEqual(state["remaining"], 0)
                self.assertLess(state["first_motion_ms"][-1], state["over_ms"])


if __name__ == "__main__":
    unittest.main()
