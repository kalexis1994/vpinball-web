//! Convert a local Stern update without overwriting existing user data.
use std::{env, fs::File, io, path::PathBuf};
fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let usage = || io::Error::other("usage: spike1_import <update.spk> <set.zip>");
    let input = File::open(args.next().ok_or_else(usage)?)?;
    let path = PathBuf::from(args.next().ok_or_else(usage)?);
    if path
        .extension()
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("zip"))
    {
        return Err(usage());
    }
    let game = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(vpw_spike1::find)
        .ok_or_else(usage)?;
    let output = File::create_new(&path)?;
    if let Err(e) = vpw_spike1::update::write_rom(game, input, output) {
        std::fs::remove_file(&path)?;
        return Err(e);
    }
    println!("Verified {} firmware for PinMAME", game.set);
    Ok(())
}
