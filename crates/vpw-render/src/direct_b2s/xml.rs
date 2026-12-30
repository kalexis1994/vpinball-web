//! Read the subset used by mechanical DirectB2S files. Pictures have
//! independent encoded and decoded limits before any GPU allocation.
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, RgbaImage};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{collections::HashMap, io::Cursor};

#[derive(Default)]
pub(super) struct Document {
    pub background: RgbaImage,
    pub scores: Vec<Fields>,
    pub images: HashMap<String, RgbaImage>,
    pub bulbs: Vec<(Fields, RgbaImage)>,
    pub animations: Vec<(Fields, Vec<Fields>)>,
}

#[derive(Default)]
pub(super) struct Fields(HashMap<String, String>);
impl Fields {
    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }
    pub fn number(&self, key: &str) -> u16 {
        self.get(key).parse().unwrap_or(0)
    }
    fn read(tag: &BytesStart<'_>) -> Option<Self> {
        let mut values = HashMap::new();
        for item in tag.attributes().take(96) {
            let attr = item.ok()?;
            if attr.value.len() <= 512 {
                values.insert(
                    std::str::from_utf8(attr.key.as_ref()).ok()?.to_owned(),
                    std::str::from_utf8(&attr.value).ok()?.to_owned(),
                );
            }
        }
        Some(Self(values))
    }
}

fn picture(tag: &BytesStart<'_>, key: &str, budget: &mut u64) -> Option<RgbaImage> {
    let value = tag.try_get_attribute(key).ok()??.value;
    let bytes = decode_picture(&value)?;
    let format = image::guess_format(&bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp
    ) {
        return None;
    }
    let reader = || ImageReader::with_format(Cursor::new(&bytes), format);
    let (w, h) = reader().into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    *budget = budget.checked_sub(u64::from(w) * u64::from(h))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 << 20);
    let mut decoder = reader();
    decoder.limits(limits);
    Some(decoder.decode().ok()?.into_rgba8())
}

// DirectB2S Designer escapes the CR/LF at each base64 line break.
fn decode_picture(mut value: &[u8]) -> Option<Vec<u8>> {
    let mut clean = Vec::with_capacity(value.len());
    while let Some((&byte, rest)) = value.split_first() {
        value = rest;
        if byte == b'&' {
            let end = value.iter().take(8).position(|&b| b == b';')?;
            if !matches!(
                &value[..end],
                b"#xA" | b"#xD" | b"#10" | b"#13" | b"#x9" | b"#9"
            ) {
                return None;
            }
            value = &value[end + 1..];
        } else if !byte.is_ascii_whitespace() {
            clean.push(byte);
        }
    }
    STANDARD.decode(clean).ok()
}

#[test]
fn handles_designer_line_breaks_without_resolving_arbitrary_entities() {
    assert_eq!(decode_picture(b"QU&#xD;&#xA;JD").unwrap(), b"ABC");
    assert!(decode_picture(b"QU&unknown;JD").is_none());
}

pub(super) fn parse(bytes: &[u8]) -> Option<Document> {
    if bytes.len() > 64 << 20 {
        return None;
    }
    let mut reader = Reader::from_reader(bytes);
    let mut doc = Document::default();
    let mut budget = 24_000_000;
    let mut path = Vec::new();
    let mut root = false;
    for _ in 0..50_000 {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                let name = tag.name();
                let key = name.as_ref();
                if path.is_empty() {
                    if root || key != b"DirectB2SData" {
                        return None;
                    }
                    root = true;
                }
                let parent = path.last().map(Vec::as_slice).unwrap_or_default();
                match (parent, key) {
                    (b"Images", b"BackglassImage") => {
                        doc.background = picture(tag, "Value", &mut budget)?
                    }
                    (b"Scores", b"Score") if doc.scores.len() < 32 => {
                        let fields = Fields::read(tag)?;
                        if fields.get("Parent") != "DMD" && fields.get("ReelType").ends_with('0') {
                            doc.scores.push(fields);
                        }
                    }
                    (b"Images", b"Image")
                        if path.iter().any(|p| p == b"Reels") && doc.images.len() < 256 =>
                    {
                        let fields = Fields::read(tag)?;
                        if let Some(image) = picture(tag, "Image", &mut budget) {
                            doc.images.insert(fields.get("Name").to_owned(), image);
                        }
                    }
                    (b"Illumination", b"Bulb") if doc.bulbs.len() < 512 => {
                        let fields = Fields::read(tag)?;
                        if fields.get("Parent") != "DMD"
                            && fields.get("Visible") != "0"
                            && let Some(image) = picture(tag, "Image", &mut budget)
                        {
                            doc.bulbs.push((fields, image));
                        }
                    }
                    (b"Animations", b"Animation") => {
                        doc.animations.push((Fields::read(tag)?, Vec::new()))
                    }
                    (b"Animation", b"AnimationStep") => {
                        doc.animations.last_mut()?.1.push(Fields::read(tag)?)
                    }
                    _ => {}
                }
                if matches!(event, Event::Start(_)) {
                    if path.len() >= 32 || key.len() > 128 {
                        return None;
                    }
                    path.push(key.to_vec());
                }
            }
            Event::End(_) => {
                path.pop()?;
            }
            Event::DocType(_) => return None,
            Event::Eof => {
                return (root && path.is_empty() && doc.background.width() > 0).then_some(doc);
            }
            _ => {}
        }
    }
    None
}

#[test]
fn rejects_incomplete_documents_and_external_entities() {
    for bytes in [
        "<DirectB2SData>",
        "<DirectB2SData/>",
        "<!DOCTYPE X><DirectB2SData/>",
    ] {
        assert!(parse(bytes.as_bytes()).is_none());
    }
}
