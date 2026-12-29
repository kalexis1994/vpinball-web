use crate::{Game, Process};
use std::io::{self, Read, Seek};
use zip::ZipArchive;

// Nodes and game binaries fit this bound. Asset images require true seeking.
const MAX_INFLATED_MEMBER: u64 = 8 << 20;

/// Retain the archive as a seekable source. An inspection reads the directory
/// and local headers only. Even the full audit never buffers image.bin.
pub struct Firmware<R> {
    game: Game,
    archive: ZipArchive<R>,
    indices: Vec<usize>,
    decoded: Vec<Option<Vec<u8>>>,
}

impl<R: Read + Seek> Firmware<R> {
    pub fn open(game: Game, mut reader: R) -> Result<Self, String> {
        let length = reader
            .seek(io::SeekFrom::End(0))
            .map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(reader).map_err(|e| format!("SPIKE 1 ZIP: {e}"))?;
        if archive.len() > 512 {
            return Err("too many files in SPIKE 1 firmware".into());
        }
        let mut indices = Vec::new();
        let mut ranges = Vec::new();
        for &(name, size, crc) in game.files {
            let mut matches = archive.file_names().enumerate().filter(|(_, path)| {
                path.rsplit(['/', '\\'])
                    .next()
                    .is_some_and(|leaf| leaf.eq_ignore_ascii_case(name))
            });
            let (index, _) = matches
                .next()
                .ok_or_else(|| format!("{} requires {name}", game.set))?;
            if matches.next().is_some() {
                return Err(format!("ambiguous firmware file {name}"));
            }
            drop(matches);
            let file = archive
                .by_index(index)
                .map_err(|e| format!("{name}: {e}"))?;
            if file.size() != size || file.crc32() != crc {
                return Err(format!(
                    "{}: wrong revision or invalid directory entry for {name}",
                    game.set
                ));
            }
            let start = file
                .data_start()
                .ok_or_else(|| format!("missing data offset for {name}"))?;
            let end = start
                .checked_add(file.compressed_size())
                .filter(|&end| end <= length && end > start)
                .ok_or_else(|| format!("invalid ZIP range for {name}"))?;
            if ranges.iter().any(|&(a, b)| start < b && a < end) {
                return Err(format!("overlapping ZIP data for {name}"));
            }
            ranges.push((start, end));
            indices.push(index);
        }
        Ok(Self {
            game,
            archive,
            decoded: vec![None; indices.len()],
            indices,
        })
    }

    // Read to EOF to trigger the ZIP decoder's CRC check. Bound output by the
    // trusted manifest even if a compressed stream expands past its header.
    fn read_into(&mut self, slot: usize, output: &mut impl io::Write) -> Result<(), String> {
        let (name, size, _) = self.game.files[slot];
        let file = self
            .archive
            .by_index(self.indices[slot])
            .map_err(|e| format!("{name}: {e}"))?;
        let count =
            io::copy(&mut file.take(size + 1), output).map_err(|e| format!("{name}: {e}"))?;
        if count != size {
            return Err(format!(
                "invalid decoded length for {name}: {count}, expected {size}"
            ));
        }
        Ok(())
    }

    pub fn verify_all(&mut self) -> Result<(), String> {
        for slot in 0..self.indices.len() {
            self.read_into(slot, &mut io::sink())?;
        }
        Ok(())
    }

    /// Load the ARM executable independently of graphics, audio and node firmware.
    pub fn start(&mut self) -> Result<Process<'_>, String> {
        let mut process = self.load_process()?;
        process.memory.files.source = Some(Box::new(self));
        Ok(process)
    }

    /// Move the archive into the running machine without copying its asset image.
    pub fn into_process(mut self) -> Result<Process<'static>, String>
    where
        R: 'static,
    {
        let mut process = self.load_process()?;
        process.memory.files.source = Some(Box::new(self));
        Ok(process)
    }

    fn load_process<'a>(&mut self) -> Result<Process<'a>, String> {
        let slot = self
            .game
            .files
            .iter()
            .position(|entry| entry.0 == "game")
            .ok_or("no SPIKE 1 program in manifest")?;
        let mut bytes = Vec::new();
        self.read_into(slot, &mut bytes)?;
        let mut process = Process::load(self.game, &bytes)?;
        for (slot, &(name, size, _)) in self.game.files.iter().enumerate() {
            if size > MAX_INFLATED_MEMBER && self.archive.by_index_seek(self.indices[slot]).is_err()
            {
                return Err(format!(
                    "SPIKE 1 needs a stored ZIP entry for random access to {name}. Repack the ROM without compression."
                ));
            }
        }
        if let Some(slot) = self
            .game
            .files
            .iter()
            .position(|entry| entry.0 == "lcdinsert.bin")
        {
            let mut id = [0; 4];
            crate::memory::files::Source::read_at(self, slot, 8, &mut id)
                .map_err(|e| e.to_string())?;
            process.set_lcd_id(u32::from_le_bytes(id));
        }
        Ok(process)
    }
}

impl<R: Read + Seek> crate::memory::files::Source for &mut Firmware<R> {
    fn read_at(&mut self, slot: usize, offset: u64, out: &mut [u8]) -> io::Result<()> {
        (**self).read_at(slot, offset, out)
    }
}

impl<R: Read + Seek> crate::memory::files::Source for Firmware<R> {
    fn read_at(&mut self, slot: usize, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let index = self.indices[slot];
        if offset.saturating_add(out.len() as u64) > self.game.files[slot].1 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if let Ok(mut file) = self.archive.by_index_seek(index) {
            file.seek(io::SeekFrom::Start(offset))?;
            return file.read_exact(out);
        }
        if self.game.files[slot].1 > MAX_INFLATED_MEMBER {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if self.decoded[slot].is_none() {
            let mut bytes = Vec::new();
            self.read_into(slot, &mut bytes).map_err(io::Error::other)?;
            self.decoded[slot] = Some(bytes);
        }
        let data = self.decoded[slot].as_ref().unwrap();
        out.copy_from_slice(&data[offset as usize..offset as usize + out.len()]);
        Ok(())
    }
}
