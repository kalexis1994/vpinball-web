//! Sample active guest PCs for a coin/start workload without tracing every instruction.
use std::{collections::BTreeMap, fs::File, io::BufReader, path::PathBuf};
use vpw_spike1::{Firmware, Stop, find};
fn main() -> Result<(), String> {
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: spike1_profile <set.zip>")?,
    );
    let game = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(find)
        .ok_or("unknown set")?;
    let mut guest = Firmware::open(
        game,
        BufReader::new(File::open(path).map_err(|e| e.to_string())?),
    )?
    .into_process()?;
    let mut hits = BTreeMap::new();
    for ms in 0..22000 {
        match ms {
            10000 | 10600 | 11200 | 11800 => {
                guest.set_switch(81, true);
            }
            10120 | 10720 | 11320 | 11920 => {
                guest.set_switch(81, false);
            }
            14000 => {
                guest.set_switch(78, true);
            }
            14350 => {
                guest.set_switch(78, false);
            }
            _ => {}
        }
        let mut remaining = 400000;
        while remaining > 0 {
            let before = guest.instructions();
            let cycles = if ms >= 14500 {
                remaining.min(2017)
            } else {
                remaining
            };
            let stop = guest.run(cycles);
            if stop != Stop::Budget {
                return Err(format!("{stop:?}"));
            }
            if ms >= 14500 && guest.instructions() - before == u64::from(cycles) {
                *hits.entry(guest.pc()).or_insert(0u32) += 1;
            }
            remaining -= cycles;
        }
        if ms % 1000 == 999 {
            eprintln!("{} {}", ms + 1, guest.instructions());
        }
    }
    for (pc, n) in hits {
        println!("{pc} {n}");
    }
    Ok(())
}
