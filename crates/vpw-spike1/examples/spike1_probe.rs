//! Audit a user-supplied ROM without keeping the asset image in RAM.
use std::{fs::File, io::BufReader, path::PathBuf};
use vpw_spike1::{Firmware, find};

fn main() -> Result<(), String> {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: spike1_probe <set.zip> [--verify] [--trace] [--single-step]")?;
    let game = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(find)
        .ok_or("unknown SPIKE 1 set name")?;
    let mut firmware = Firmware::open(
        game,
        BufReader::new(File::open(&path).map_err(|e| e.to_string())?),
    )?;
    if std::env::args_os().any(|arg| arg == "--verify") {
        firmware.verify_all()?;
        println!("{}: all manifest files verified", game.set);
    }
    let mut process = firmware.start()?;
    process.set_fast_arm(!std::env::args_os().any(|arg| arg == "--single-step"));
    process.trace = std::env::args_os().any(|arg| arg == "--trace");
    println!("{}: guest entry {:#010x}", game.set, process.pc());
    let seconds = std::env::var("VPW_PROBE_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(10);
    let mut stop = vpw_spike1::Stop::Budget;
    for second in 1..=seconds {
        stop = process.run(400_000_000);
        println!(
            "{second}s: {} frames, {} DMD, {} instructions",
            process.bus_stats().received,
            process.dmd_frames(),
            process.instructions()
        );
        if stop != vpw_spike1::Stop::Budget {
            break;
        }
    }
    println!(
        "Nodes {:?} {:?}",
        process.node_addresses(),
        process.bus_stats()
    );
    let audio: Vec<_> = process.drain_audio().collect();
    println!(
        "{} stereo frames at {} Hz, {} nonzero",
        audio.len(),
        process.sample_rate_hz(),
        audio.iter().filter(|&&frame| frame != [0; 2]).count()
    );
    if let vpw_spike1::Stop::UnsupportedDevice { fd, .. } = stop {
        println!("Device {:?}", process.device_path(fd));
    }
    println!(
        "{} DMD frames, {} lit dots",
        process.dmd_frames(),
        process.dmd().iter().filter(|&&p| p != 0).count()
    );
    println!(
        "{} threads, {} file page reads",
        process.threads_created(),
        process.file_page_reads()
    );
    println!(
        "{stop:?} after {} instructions and {} system calls",
        process.instructions(),
        process.syscalls()
    );
    // The game normally keeps running. Require positive evidence of a boot
    // instead of treating every time budget stop as a successful probe.
    let stats = process.bus_stats();
    if stop != vpw_spike1::Stop::Budget
        || process.node_addresses().is_empty()
        || !process.node_addresses().iter().all(|node| {
            stats
                .versions
                .get(node)
                .is_some_and(|version| *version != [0; 3])
        })
        || stats.commands.get(&0x11).copied().unwrap_or_default() == 0
        || stats.rejected != 0
        || process.dmd_frames() == 0
    {
        return Err("SPIKE 1 boot and node scan did not complete".into());
    }
    Ok(())
}
