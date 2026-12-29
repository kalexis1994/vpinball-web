//! File identities from PinMAME src/wpc/spike1.c (a979b50).
//! Each manifest describes a complete, standalone set.

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Game {
    pub set: &'static str,
    pub folder: &'static str,
    pub lamps: usize,
    // Filename, uncompressed bytes, CRC32.
    pub(crate) files: &'static [(&'static str, u64, u32)],
}

pub fn find(set: &str) -> Option<Game> {
    GAMES
        .iter()
        .copied()
        .find(|game| game.set.eq_ignore_ascii_case(set))
}

impl Game {
    /// PinMAME documents identical switch, coil and LED tables for these
    /// revisions. Use the parent only when the requested archive is absent.
    pub fn compatible_parent(self) -> Option<&'static str> {
        match self.set {
            "pabst_101" => Some("pabst_102"),
            "primus_103" => Some("primus_104"),
            _ => None,
        }
    }
}

/// Keep other SPIKE revisions away from the legacy ROM detector. It expands
/// the entire archive, which can exceed the browser's memory budget.
pub fn is_spike_set(set: &str) -> bool {
    let Some((prefix, revision)) = set.split_once('_') else {
        return false;
    };
    !revision.is_empty()
        && revision.as_bytes()[0].is_ascii_digit()
        && [
            "avscp", "gbust", "got", "heavym20", "kiss15", "pabst", "primus", "smancp", "supreme",
            "tfcp", "wnbjm", "wwe",
        ]
        .iter()
        .any(|family| prefix.eq_ignore_ascii_case(family))
}

const GAMES: &[Game] = &[
    Game {
        set: "wnbjm_155",
        folder: "WN",
        lamps: 76,
        files: &[
            ("game", 4265388, 0x67df_0775),
            ("image.bin", 276128836, 0x9c10_415b),
            ("coil4node-LPC1112_101-0_28_0.hex", 33927, 0x29d4_8577),
            ("coil4node-LPC1112_201-0_28_0.hex", 33927, 0x19aa_c926),
            ("coil4node-LPC1313-0_28_0.hex", 49722, 0xe019_995b),
            ("lcdnode-LPC1113_302-0_28_0.hex", 46212, 0xd139_cac7),
            ("pinnode-LPC1112_101-0_28_0.hex", 32540, 0x83ca_12dc),
            ("pinnode-LPC1112_201-0_28_0.hex", 32614, 0xcee9_2fdc),
            ("pinnode-LPC1313-0_28_0.hex", 51289, 0x18c1_7d1d),
            ("ws2812node-LPC1313-0_28_0.hex", 21904, 0x921d_c0f7),
        ],
    },
    Game {
        set: "pabst_102",
        folder: "can_crusher",
        lamps: 76,
        files: &[
            ("game", 3264289, 0x585a_5aa6),
            ("image.bin", 1577810560, 0x8f78_9f02),
            ("coil4node-LPC1112_101-0_65_0.hex", 34692, 0x9c38_3348),
            ("coil4node-LPC1112_201-0_65_0.hex", 34692, 0x7163_c0ca),
            ("coil4node-LPC1313-0_65_0.hex", 60661, 0x1272_e04c),
            ("lcdnode-LPC1113_302-0_65_0.hex", 46228, 0xcd35_475a),
            ("node4-LPC1124_303-0_65_0.hex", 40460, 0x21ee_aef9),
            ("pinnode-LPC1112_101-0_65_0.hex", 34692, 0x26eb_d38b),
            ("pinnode-LPC1112_201-0_65_0.hex", 34692, 0xd448_0ab6),
            ("pinnode-LPC1313-0_65_0.hex", 63545, 0x8a61_f24d),
            ("ws2812node-LPC1313-0_65_0.hex", 31808, 0x766a_fd83),
        ],
    },
    Game {
        set: "pabst_101",
        folder: "can_crusher",
        lamps: 76,
        files: &[
            ("game", 4268769, 0x0a11_4c42),
            ("image.bin", 965726916, 0x424b_b457),
            ("coil4node-LPC1112_101-0_28_0.hex", 33927, 0x29d4_8577),
            ("coil4node-LPC1112_201-0_28_0.hex", 33927, 0x19aa_c926),
            ("coil4node-LPC1313-0_28_0.hex", 49722, 0xe019_995b),
            ("lcdnode-LPC1113_302-0_28_0.hex", 46212, 0xd139_cac7),
            ("pinnode-LPC1112_101-0_28_0.hex", 32540, 0x83ca_12dc),
            ("pinnode-LPC1112_201-0_28_0.hex", 32614, 0xcee9_2fdc),
            ("pinnode-LPC1313-0_28_0.hex", 51289, 0x18c1_7d1d),
            ("ws2812node-LPC1313-0_28_0.hex", 21904, 0x921d_c0f7),
        ],
    },
    Game {
        set: "primus_104",
        folder: "primus",
        lamps: 76,
        files: &[
            ("game", 3266105, 0x1b2c_923f),
            ("image.bin", 1374700569, 0x9624_fe73),
            ("coil4node-LPC1112_101-0_65_0.hex", 34692, 0x5cf2_6603),
            ("coil4node-LPC1112_201-0_65_0.hex", 34692, 0x01df_5e4e),
            ("coil4node-LPC1313-0_65_0.hex", 60661, 0xb3cd_d9dd),
            ("lcdnode-LPC1113_302-0_65_0.hex", 46228, 0x942b_fb68),
            ("node4-LPC1124_303-0_65_0.hex", 40460, 0xc2b6_5552),
            ("pinnode-LPC1112_101-0_65_0.hex", 34692, 0x7a6e_95cb),
            ("pinnode-LPC1112_201-0_65_0.hex", 34692, 0x2750_e06e),
            ("pinnode-LPC1313-0_65_0.hex", 63545, 0xe2a0_e340),
            ("ws2812node-LPC1313-0_65_0.hex", 31808, 0xbd35_e05d),
        ],
    },
    Game {
        set: "primus_103",
        folder: "primus",
        lamps: 76,
        files: &[
            ("game", 4273962, 0x0171_78e5),
            ("image.bin", 705098004, 0xcb49_9566),
            ("coil4node-LPC1112_101-0_28_0.hex", 33927, 0x29d4_8577),
            ("coil4node-LPC1112_201-0_28_0.hex", 33927, 0x19aa_c926),
            ("coil4node-LPC1313-0_28_0.hex", 49722, 0xe019_995b),
            ("lcdnode-LPC1113_302-0_28_0.hex", 46212, 0xd139_cac7),
            ("pinnode-LPC1112_101-0_28_0.hex", 32540, 0x83ca_12dc),
            ("pinnode-LPC1112_201-0_28_0.hex", 32614, 0xcee9_2fdc),
            ("pinnode-LPC1313-0_28_0.hex", 51289, 0x18c1_7d1d),
            ("ws2812node-LPC1313-0_28_0.hex", 21904, 0x921d_c0f7),
        ],
    },
    Game {
        set: "gbust_117h",
        folder: "ghostbusters_le",
        lamps: 165,
        files: &[
            ("game", 7090458, 0x0b69_58ba),
            ("image.bin", 1177406356, 0x2679_6bf5),
            ("accbridgenode-LPC1313-0_52_0.hex", 21118, 0xc4a9_9441),
            ("coil4node-LPC1112_101-0_52_0.hex", 34115, 0x9826_4c96),
            ("coil4node-LPC1112_201-0_52_0.hex", 34115, 0x41a3_3f10),
            ("coil4node-LPC1313-0_52_0.hex", 57118, 0x42b6_41b3),
            ("lcdinsert.bin", 19046432, 0xe778_42db),
            ("lcdnode-LPC1113_302-0_52_0.hex", 46842, 0x118b_e40f),
            ("netbridge-LPC1313-0_52_0.hex", 62780, 0x2932_3686),
            ("node4-LPC1124_303-0_52_0.hex", 26068, 0x1321_7fb3),
            ("nodebusanalyzer-LPC1313-0_52_0.hex", 21613, 0x69c0_666c),
            ("pinnode-LPC1112_101-0_52_0.hex", 32712, 0x9f0f_6f3f),
            ("pinnode-LPC1112_201-0_52_0.hex", 32773, 0xa2bc_8685),
            ("pinnode-LPC1313-0_52_0.hex", 59982, 0xac00_f191),
            ("ws2812node-LPC1313-0_52_0.hex", 34422, 0xd000_8f92),
        ],
    },
];
