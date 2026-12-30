use std::env;
use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vpw_package::{Package, pack};

const USAGE: &str = "Usage:
  vpw-package pack TABLE.vpx OUTPUT.{vpb|vpw} [--rom SET | --rom-zip SET.zip] [--asset FILE]...
  vpw-package list PACKAGE.{vpb|vpw}
  vpw-package append PACKAGE.vpw OUTPUT.vpw ASSET...
  vpw-package verify PACKAGE.{vpb|vpw}
  vpw-package unpack PACKAGE.{vpb|vpw} NEW_DIRECTORY";

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let operation = args.next().ok_or(USAGE)?;
    if operation == "--help" || operation == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    let source = args.next().ok_or(USAGE)?;
    if operation == "append" {
        let destination = args.next().ok_or(USAGE)?;
        let assets: Vec<_> = args.map(PathBuf::from).collect();
        if assets.is_empty() {
            return Err(USAGE.into());
        }
        vpw_package::append_assets(Path::new(&source), &assets, Path::new(&destination))?;
        return Ok(());
    }
    if operation == "pack" {
        let destination = args.next().ok_or(USAGE)?;
        let mut assets = Vec::new();
        let mut rom = None;
        while let Some(flag) = args.next() {
            let value = args.next().ok_or(USAGE)?;
            if flag == "--rom" && rom.is_none() {
                rom = Some(value.into_string().map_err(|_| "invalid ROM identifier")?);
            } else if flag == "--rom-zip" && rom.is_none() {
                let path = PathBuf::from(value);
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                {
                    return Err("expected a .zip ROM file".into());
                }
                rom = Some(
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or("invalid ROM file name")?
                        .to_owned(),
                );
                assets.push(path);
            } else if flag == "--asset" {
                assets.push(PathBuf::from(value));
            } else {
                return Err(USAGE.into());
            }
        }
        let destination = Path::new(&destination);
        if destination
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vpb"))
        {
            vpw_package::pack_bundle(Path::new(&source), &assets, rom, destination)?;
        } else {
            pack(Path::new(&source), &assets, rom, destination)?;
        }
        return Ok(());
    }

    let destination = args.next();
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    let mut package = Package::open(File::open(source)?)?;
    match (operation.to_str(), destination) {
        (Some("list"), None) => {
            let json = match package.bundle_index() {
                Some(index) => serde_json::to_string_pretty(index)?,
                None => serde_json::to_string_pretty(package.manifest())?,
            };
            println!("{json}");
        }
        (Some("verify"), None) => package.verify()?,
        (Some("unpack"), Some(path)) => package.unpack(Path::new(&path))?,
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vpw-package: {error}");
            ExitCode::FAILURE
        }
    }
}
