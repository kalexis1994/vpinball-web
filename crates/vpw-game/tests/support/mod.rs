pub struct FixtureRoms;

impl vpw_game::controller::RomSource for FixtureRoms {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        vpw_fixtures::f14_rom(set)
    }
}
