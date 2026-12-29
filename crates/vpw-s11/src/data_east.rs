//! Data East sound layouts from degames.c and desound.h.

use vpw_de2s::De2s;

pub fn load_sound(set: &str, images: &[(String, Vec<u8>)]) -> Result<Option<Box<De2s>>, String> {
    let sockets = match set.split('_').next() {
        Some("jupk") => [
            ("jpu7.dat", 0x10000),
            ("jpu17.dat", 0x80000),
            ("jpu21.dat", 0x40000),
        ],
        _ => return Ok(None),
    };
    if !images
        .iter()
        .any(|(name, _)| sockets.iter().any(|(chip, _)| name == chip))
    {
        return Ok(None);
    }
    let mut chips = [&[][..]; 3];
    for (slot, (chip, size)) in chips.iter_mut().zip(sockets) {
        let (_, image) = images
            .iter()
            .find(|(name, _)| name == chip)
            .ok_or_else(|| format!("missing DE2S image {chip}"))?;
        if image.len() != size {
            return Err(format!("invalid size for DE2S image {chip}"));
        }
        *slot = image;
    }
    let [u7, u17, u21] = chips;
    Ok(Some(Box::new(De2s::new(u7, [u17, u21, &[], &[]]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_only_is_optional_but_partial_sound_sets_are_rejected() {
        assert!(load_sound("jupk_600", &[]).unwrap().is_none());
        let mut chips = vec![("jpu7.dat".to_owned(), vec![0; 0x10000])];
        assert!(
            load_sound("jupk_600", &chips)
                .err()
                .unwrap()
                .contains("jpu17")
        );
        chips.push(("jpu17.dat".to_owned(), vec![0; 0x80000]));
        chips.push(("jpu21.dat".to_owned(), vec![0; 0x10000]));
        assert!(
            load_sound("jupk_600", &chips)
                .err()
                .unwrap()
                .contains("jpu21")
        );
    }
}
