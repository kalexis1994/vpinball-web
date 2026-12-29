//! Stream plain files from a Stern SPKS update to a stored PinMAME ZIP.
//! Only the named game is copied. System upgrades and installer scripts are never run.
use crate::Game;
use std::io::{self, Read, Seek, SeekFrom, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn header(input: &mut impl Read, tag: &[u8; 4]) -> io::Result<u32> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes)?;
    if &bytes[..4] != tag {
        return Err(io::Error::other(format!(
            "expected {:?} record",
            String::from_utf8_lossy(tag)
        )));
    }
    Ok(u32::from_le_bytes(bytes[4..].try_into().unwrap()))
}

fn number(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed index record"),
    )
}

fn text(bytes: &[u8]) -> io::Result<&str> {
    let end = bytes
        .iter()
        .position(|b| *b == 0)
        .ok_or_else(|| io::Error::other("unterminated SPK name"))?;
    std::str::from_utf8(&bytes[..end]).map_err(io::Error::other)
}

fn index(input: &mut (impl Read + Seek), game: Game) -> io::Result<Vec<(u64, u64)>> {
    let length = input.seek(SeekFrom::End(0))?;
    // SEND points past the optional installer. Never decompress or run it.
    input.seek(SeekFrom::End(-12))?;
    if header(input, b"SEND")? != 4 {
        return Err(io::Error::other("missing SPK trailer"));
    }
    let mut offset = [0; 4];
    input.read_exact(&mut offset)?;
    let start = u64::from(u32::from_le_bytes(offset));
    input.seek(SeekFrom::Start(start))?;
    if start + u64::from(header(input, b"SPKS")?) + 24 != length {
        return Err(io::Error::other("invalid update length"));
    }
    let mut count = [0; 4];
    input.read_exact(&mut count)?;
    for _ in 0..u32::from_le_bytes(count).min(32) {
        let size = header(input, b"SPK0")?;
        let end = input
            .stream_position()?
            .checked_add(u64::from(size))
            .filter(|&pos| pos <= length - 12)
            .ok_or_else(|| io::Error::other("invalid SPK section length"))?;
        let index_size = header(input, b"SIDX")? as usize;
        if !(56..=1024 * 1024).contains(&index_size) || u64::from(size) < index_size as u64 + 16 {
            return Err(io::Error::other("invalid SPK index size"));
        }
        let mut directory = vec![0; index_size];
        input.read_exact(&mut directory)?;
        if text(&directory[..32])? != game.folder {
            input.seek(SeekFrom::Start(end))?;
            continue;
        }
        let files = number(&directory, 40) as usize;
        let data_size = u64::from(number(&directory, 44));
        if files > 512
            || header(input, b"SDAT")? != 0
            || input.stream_position()? + data_size != end
        {
            return Err(io::Error::other("invalid game data bounds"));
        }
        let base = input.stream_position()?;
        let mut records = &directory[48..];
        let len = header(&mut records, b"STRS")? as usize;
        let (names, mut records) = records
            .split_at_checked(len)
            .ok_or_else(|| io::Error::other("truncated names"))?;
        let mut members = std::collections::HashMap::new();
        for _ in 0..files {
            if header(&mut records, b"FINF")? != 60 || records.len() < 60 {
                return Err(io::Error::other("invalid file record"));
            }
            let (record, remaining) = records.split_at(60);
            records = remaining;
            let name = text(
                names
                    .get(number(record, 0) as usize..)
                    .ok_or_else(|| io::Error::other("bad name offset"))?,
            )?;
            let size = u64::from(number(record, 4));
            let offset = u64::from(number(record, 8));
            if size != u64::from(number(record, 12))
                || offset + size > data_size
                || members.insert(name, (base + offset, size)).is_some()
            {
                return Err(io::Error::other(format!(
                    "unsupported or duplicate SPK entry {name}"
                )));
            }
        }
        if header(&mut records, b"FEND")? != 0 || !records.is_empty() {
            return Err(io::Error::other("invalid game index ending"));
        }
        return game
            .files
            .iter()
            .map(|&(name, expected, _)| {
                members
                    .get(format!("{}/{name}", game.folder).as_str())
                    .copied()
                    .filter(|&(_, size)| size == expected)
                    .ok_or_else(|| {
                        io::Error::other(format!(
                            "missing or incorrect {} revision of {name}",
                            game.set
                        ))
                    })
            })
            .collect();
    }
    Err(io::Error::other("game folder not found in SPK update"))
}

/// The caller owns the destination and should only publish it after success.
pub fn write_rom(
    game: Game,
    mut input: impl Read + Seek,
    output: impl Write + Seek,
) -> io::Result<()> {
    let entries = index(&mut input, game)?;
    let mut writer = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut buffer = vec![0; 128 * 1024];
    for (&(name, _, expected_crc), (offset, mut remaining)) in game.files.iter().zip(entries) {
        input.seek(SeekFrom::Start(offset))?;
        writer.start_file(name, options)?;
        let mut checksum = flate2::Crc::new();
        while remaining > 0 {
            let length = remaining.min(buffer.len() as u64) as usize;
            let slice = &mut buffer[..length];
            input.read_exact(slice)?;
            checksum.update(slice);
            writer.write_all(slice)?;
            remaining -= length as u64;
        }
        if checksum.sum() != expected_crc {
            return Err(io::Error::other(format!(
                "incorrect {name} CRC for {}",
                game.set
            )));
        }
    }
    writer.finish()?.flush()
}
