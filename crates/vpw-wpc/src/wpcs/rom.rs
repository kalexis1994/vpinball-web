//! The WPCS bank decoder and socket mirroring in wmssnd.c and wmssnd.h.

const SOCKET_SIZE: usize = 0x80000;
const PAGE_SIZE: usize = 0x8000;

pub(super) struct SoundRom {
    region: Vec<u8>,
    page: usize,
}

impl SoundRom {
    pub(super) fn load(set: &str, images: &[(String, Vec<u8>)]) -> Result<Option<Self>, String> {
        // In physical order U18 (program), U15, U14. Empty sockets read as zero.
        let layout: &[(&str, usize)] = match set {
            "t2_l8" => &[
                ("t2_u18.l3", 0x20000),
                ("t2_u15.l3", 0x20000),
                ("t2_u14.l3", 0x20000),
            ],
            "taf_l7" => &[("tafu18l1.rom", 0x80000)],
            "tz_94h" => &[
                ("tzu18_l2.rom", 0x80000),
                ("tzu15_l2.rom", 0x80000),
                ("tzu14_l2.rom", 0x20000),
            ],
            _ => return Ok(None),
        };
        if !images
            .iter()
            .any(|(name, _)| layout.iter().any(|(chip, _)| name == chip))
        {
            return Ok(None);
        }
        let mut region = vec![0; 3 * SOCKET_SIZE];
        let (sockets, _) = region.as_chunks_mut::<SOCKET_SIZE>();
        for (socket, &(chip, size)) in sockets.iter_mut().zip(layout) {
            let (_, image) = images
                .iter()
                .find(|(name, _)| name == chip)
                .ok_or_else(|| format!("missing WPCS image {chip}"))?;
            if image.len() != size {
                return Err(format!("invalid size for WPCS image {chip}"));
            }
            for copy in socket.chunks_exact_mut(size) {
                copy.copy_from_slice(image);
            }
        }
        Ok(Some(Self { region, page: 0 }))
    }

    pub(super) fn select(&mut self, data: u8) {
        let socket = match !data & 0xe0 {
            0x80 => 0,
            0x40 => 1,
            0x20 => 2,
            _ => return,
        };
        self.page = socket * SOCKET_SIZE + usize::from(data & 15) * PAGE_SIZE;
    }

    pub(super) fn read(&self, address: u16) -> u8 {
        let offset = if address >= 0xc000 {
            SOCKET_SIZE - 0x4000 + usize::from(address - 0xc000)
        } else {
            self.page + usize::from(address - 0x4000)
        };
        self.region[offset]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_small_chips_and_keeps_vectors_fixed_when_switching_sockets() {
        let mut chips = [18, 15, 14].map(|chip| (format!("t2_u{chip}.l3"), vec![chip; 0x20000]));
        chips[0].1[0x1ffff] = 0x77;
        chips[2].1[0x18000] = 0x88;
        let mut rom = SoundRom::load("t2_l8", &chips).unwrap().unwrap();
        assert_eq!(rom.read(0x4000), 18);
        rom.select(0xaf);
        assert_eq!(rom.read(0xbfff), 15);
        rom.select(0xcf);
        assert_eq!(rom.read(0x4000), 0x88);
        rom.select(0);
        assert_eq!(rom.read(0x4000), 0x88);
        assert_eq!(rom.read(0xffff), 0x77);
    }

    #[test]
    fn rejects_partial_sets_and_wrong_chip_sizes() {
        assert!(SoundRom::load("t2_l8", &[]).unwrap().is_none());
        let chips = [("t2_u18.l3".to_owned(), vec![0; 0x20000])];
        assert!(
            SoundRom::load("t2_l8", &chips)
                .err()
                .unwrap()
                .contains("t2_u15")
        );
        let chips = [("tafu18l1.rom".to_owned(), vec![0; 0x20000])];
        assert!(SoundRom::load("taf_l7", &chips).is_err());
    }
}
