//! LightSeq constants exposed by Visual Pinball's vpinball.idl.
const PATTERNS: &[&str] = &[
    "up",
    "down",
    "right",
    "left",
    "diagupright",
    "diagupleft",
    "diagdownright",
    "diagdownleft",
    "middleouthoriz",
    "middleinhoriz",
    "middleoutvert",
    "middleinvert",
    "stripe1horiz",
    "stripe2horiz",
    "stripe1vert",
    "stripe2vert",
    "hatch1horiz",
    "hatch2horiz",
    "hatch1vert",
    "hatch2vert",
    "circleout",
    "circlein",
    "clockright",
    "clockleft",
    "radarright",
    "radarleft",
    "wiperright",
    "wiperleft",
    "fanleftup",
    "fanleftdown",
    "fanrightup",
    "fanrightdown",
    "arcbottomleftup",
    "arcbottomleftdown",
    "arcbottomrightup",
    "arcbottomrightdown",
    "arctopleftup",
    "arctopleftdown",
    "arctoprightup",
    "arctoprightdown",
    "screwright",
    "screwleft",
];

pub fn constant(name: &str) -> Option<i32> {
    let sequence = name.strip_prefix("seq")?;
    Some(match sequence {
        "lastdynamic" => 85,
        "alloff" => 1000,
        "allon" => 1001,
        "blinking" => 1002,
        "random" => 1003,
        _ => {
            let (pattern, offset) = if let Some(pattern) = sequence.strip_suffix("on") {
                (pattern, 1)
            } else {
                (sequence.strip_suffix("off")?, 2)
            };
            let index = PATTERNS.iter().position(|&name| name == pattern)?;
            index as i32 * 2 + offset
        }
    })
}

#[test]
fn sequencer_ids_match_the_vp_type_library() {
    assert_eq!(constant("seqrandom"), Some(1003));
    assert_eq!(constant("seqcircleouton"), Some(41));
    assert_eq!(constant("seqscrewleftoff"), Some(84));
    assert_eq!(constant("sequence"), None);
}
