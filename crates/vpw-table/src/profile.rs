//! VPX stores PHPR in GameStg/GameData. vpin 0.27 skips that field.
//! Read just the BIFF headers from a borrowed buffer until vpin exposes it.
use crate::geometry::{self, Scene};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use vpin::vpx::VPX;
use vpw_physics::PhysicsProfile;

pub fn read_for_play(bytes: &[u8]) -> io::Result<(VPX, Scene)> {
    let vpx = vpin::vpx::from_bytes(bytes)?;
    let mut scene = geometry::extract(&vpx);
    scene.physics.profile = physics_profile(bytes);
    Ok((vpx, scene))
}

/// VPX loads pre-profile tables and unknown identifiers with the 10.8 rules.
pub fn physics_profile(bytes: &[u8]) -> PhysicsProfile {
    let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return PhysicsProfile::default();
    };
    let Ok(stream) = file.open_stream("/GameStg/GameData") else {
        return PhysicsProfile::default();
    };
    read_records(stream).unwrap_or_default()
}

fn read_records(mut stream: impl Read + Seek) -> io::Result<PhysicsProfile> {
    let mut header = [0; 8];
    loop {
        stream.read_exact(&mut header)?;
        let size = u32::from_le_bytes(header[..4].try_into().unwrap());
        // Record length includes the four-byte tag, excluding the size itself.
        let Some(payload) = size.checked_sub(4) else {
            return Ok(PhysicsProfile::default());
        };
        match &header[4..] {
            b"PHPR" => {
                let mut value = [0; 4];
                if payload == 4 {
                    stream.read_exact(&mut value)?;
                }
                return Ok(if i32::from_le_bytes(value) == 1 {
                    PhysicsProfile::V10_9
                } else {
                    PhysicsProfile::V10_8
                });
            }
            b"ENDB" => return Ok(PhysicsProfile::default()),
            // The script stores its own length outside the usual BIFF record.
            b"CODE" if payload == 0 => {
                let mut length = [0; 4];
                stream.read_exact(&mut length)?;
                stream.seek(SeekFrom::Current(i64::from(u32::from_le_bytes(length))))?;
            }
            _ => {
                stream.seek(SeekFrom::Current(i64::from(payload)))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn record(value: i32) -> Vec<u8> {
        [8u32.to_le_bytes(), *b"PHPR", value.to_le_bytes()].concat()
    }

    #[test]
    fn skips_embedded_tags_and_rejects_bad_records() {
        let mut data = [16u32.to_le_bytes(), *b"NAME"].concat();
        data.extend(record(1));
        data.extend([4u32.to_le_bytes(), *b"CODE", 12u32.to_le_bytes()].concat());
        data.extend(record(1));
        data.extend(record(0));
        assert_eq!(
            read_records(Cursor::new(data)).unwrap(),
            PhysicsProfile::V10_8
        );
        for bytes in [
            record(-1),
            record(2),
            record(1)[..10].to_vec(),
            b"\x03\0\0\0PHPR".to_vec(),
            b"\x04\0\0\0PHPR".to_vec(),
        ] {
            assert_eq!(
                read_records(Cursor::new(bytes)).unwrap_or_default(),
                PhysicsProfile::V10_8
            );
        }
    }

    #[test]
    fn reads_the_table_profile_from_a_real_compound_stream() {
        let bytes = vpin::vpx::to_bytes(&VPX::default()).unwrap();
        assert_eq!(
            read_for_play(&bytes).unwrap().1.physics.profile,
            PhysicsProfile::V10_8
        );
        for (id, expected) in [
            (0, PhysicsProfile::V10_8),
            (1, PhysicsProfile::V10_9),
            (2, PhysicsProfile::V10_8),
        ] {
            let mut file = cfb::CompoundFile::open(Cursor::new(bytes.clone())).unwrap();
            let mut data = Vec::new();
            file.open_stream("GameStg/GameData")
                .unwrap()
                .read_to_end(&mut data)
                .unwrap();
            {
                let mut stream = file.create_stream("GameStg/GameData").unwrap();
                stream.write_all(&record(id)).unwrap();
                stream.write_all(&data).unwrap();
            }
            let (vpx, scene) = read_for_play(&file.into_inner().into_inner()).unwrap();
            assert_eq!(scene.physics.profile, expected);
            assert_eq!(vpx.gamedata.gravity, VPX::default().gamedata.gravity);
        }
    }
}
