//! Unmodified UDMD descriptors and bitmap pages from FlexDMD.
//! See assets/flexdmd for the upstream license and provenance.
pub fn builtin(name: &str) -> Option<&'static [u8]> {
    macro_rules! faces {
        ($($face:literal),+) => {
            match name {
                $(concat!($face, ".fnt") => Some(include_bytes!(concat!("../../assets/flexdmd/", $face, ".fnt"))),
                  concat!($face, ".png") => Some(include_bytes!(concat!("../../assets/flexdmd/", $face, ".png"))),)+
                _ => None,
            }
        }
    }
    faces!(
        "udmd-f4by5",
        "udmd-f5by7",
        "udmd-f6by12",
        "udmd-f7by5",
        "udmd-f7by13",
        "udmd-f12by24",
        "udmd-f14by26"
    )
}
