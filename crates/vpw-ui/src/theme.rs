//! Screen-print inks, dark enamel and lettering shared by every cabinet screen.
pub type Ink = [u8; 4];
pub const NIGHT: Ink = [10, 14, 31, 255];
pub const PANEL: Ink = [22, 25, 51, 255];
pub const KEY: Ink = [39, 42, 73, 255];
pub const LINE: Ink = [74, 79, 115, 255];
pub const PAPER: Ink = [255, 245, 216, 255];
pub const MUTED: Ink = [179, 186, 215, 255];
pub const CHERRY: Ink = [255, 68, 134, 255];
pub const TANGERINE: Ink = [255, 121, 66, 255];
pub const SUN: Ink = [255, 212, 80, 255];
pub const MINT: Ink = [101, 232, 166, 255];
pub const ICE: Ink = [93, 223, 255, 255];
pub const VIOLET: Ink = [158, 122, 250, 255];
pub const SPECTRUM: [Ink; 6] = [VIOLET, ICE, MINT, SUN, TANGERINE, CHERRY];
pub const CUT: f32 = 9.0;
pub const BODY: f32 = 16.0;
pub const SMALL: f32 = 12.0;
