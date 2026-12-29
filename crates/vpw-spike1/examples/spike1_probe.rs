//! Audit a user-supplied ROM without keeping the asset image in RAM.
use std::{fs::File, io::BufReader, path::PathBuf};
use vpw_spike1::{Firmware, find};

fn main() -> Result<(), String> {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: spike1_probe <set.zip> [--verify] [--trace]")?;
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
    process.trace = std::env::args_os().any(|arg| arg == "--trace");
    println!("{}: guest entry {:#010x}", game.set, process.pc());
    let stop = process.run(1_200_000_000);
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
    if !matches!(stop, vpw_spike1::Stop::Exit(0)) {
        return Err("guest did not complete".into());
    }
    Ok(())
}
