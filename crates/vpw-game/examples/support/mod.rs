//! Shared native table and firmware inputs for the standalone probes.
use std::path::Path;
use std::rc::Rc;
use vpw_game::controller::{NoRoms, RomDir, RomSource};

struct PackageFirmware(vpw_table::EmbeddedRom);

impl RomSource for PackageFirmware {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        self.0.read(set)
    }
}

pub fn read_table(
    path: &str,
    external: Option<&str>,
) -> (vpin::vpx::VPX, vpw_table::Scene, Rc<dyn RomSource>) {
    let mut table =
        vpw_table::ParsedTable::from_path(Path::new(path)).expect("could not load the table");
    let source: Rc<dyn RomSource> = match (table.embedded_rom.take(), external) {
        (Some(rom), _) => Rc::new(PackageFirmware(rom)),
        (None, Some(dir)) => Rc::new(RomDir(dir.into())),
        _ => Rc::new(NoRoms),
    };
    let (vpx, scene, _) = table.into_scene(None);
    (vpx, scene, source)
}
