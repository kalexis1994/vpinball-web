//! Restore VPX 10.9 parent space inheritance before building primitive colliders.
//! vpin 0.27 reads GRUP on primitives, but skips it on PartGroup itself.
use std::collections::HashMap;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use vpin::vpx::{
    VPX,
    gameitem::{GameItemEnum, partgroup::SpaceReference},
};

pub(super) fn resolve_group_spaces(table: &mut VPX, bytes: &[u8]) {
    let mut groups = HashMap::new();
    for (index, item) in table.gameitems.iter().enumerate() {
        if let GameItemEnum::PartGroup(group) = item {
            groups.insert(
                group.name.to_ascii_lowercase(),
                (index, group.space_reference.clone()),
            );
        }
    }
    if groups.is_empty() {
        return;
    }
    let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return;
    };
    let mut parents = HashMap::new();
    for (index, space) in groups.values() {
        if *space == SpaceReference::Inherit
            && let Ok(stream) = file.open_stream(format!("/GameStg/GameItem{index}"))
            && let Ok(Some(name)) = read_parent(stream)
        {
            parents.insert(*index, name.to_ascii_lowercase());
        }
    }
    for &index in parents.keys() {
        let mut current = index;
        // A malformed parent cycle must not block table loading.
        for _ in 0..parents.len() {
            let Some((parent, space)) = parents.get(&current).and_then(|name| groups.get(name))
            else {
                break;
            };
            if *space != SpaceReference::Inherit {
                if let GameItemEnum::PartGroup(group) = &mut table.gameitems[index] {
                    group.space_reference = space.clone();
                }
                break;
            }
            current = *parent;
        }
    }
}

fn read_parent(mut stream: impl Read + Seek) -> io::Result<Option<String>> {
    stream.seek(SeekFrom::Start(4))?;
    while let Some((tag, size)) = super::read_field_header(&mut stream)? {
        if &tag == b"GRUP" && (4..=65540).contains(&size) {
            let mut length = [0; 4];
            stream.read_exact(&mut length)?;
            let length = u32::from_le_bytes(length);
            if length > size - 4 {
                return Ok(None);
            }
            let mut bytes = vec![0; length as usize];
            stream.read_exact(&mut bytes)?;
            return Ok(Some(bytes.into_iter().map(char::from).collect()));
        }
        stream.seek(SeekFrom::Current(size.into()))?;
    }
    Ok(None)
}
