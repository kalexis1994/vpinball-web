use image::{AnimationDecoder, ImageDecoder, ImageReader, RgbaImage, codecs::gif::GifDecoder};
use std::{
    cell::Cell,
    collections::HashMap,
    io::Cursor,
    ops::Range,
    rc::{Rc, Weak},
};

#[derive(Default)]
pub struct Media {
    blob: Vec<u8>,
    entries: HashMap<String, Range<usize>>,
    decoded: HashMap<String, Weak<Clip>>,
    resident: Rc<Cell<usize>>,
    pub folder: String,
    pub loaded: usize,
    pub has_videos: bool,
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|component| !component.is_empty() && *component != ".")
        .collect::<Vec<_>>()
        .join("/")
        .to_ascii_lowercase()
}

impl Media {
    // Each record is u16 path length, u32 payload length (little endian),
    // UTF-8 path and uncompressed file. Index without copying media.
    pub fn parse(blob: Vec<u8>) -> Option<Self> {
        let mut entries = HashMap::new();
        let mut offset = 0;
        while offset < blob.len() {
            let header = blob.get(offset..offset + 6)?;
            let len = u16::from_le_bytes(header[..2].try_into().ok()?) as usize;
            let size = u32::from_le_bytes(header[2..].try_into().ok()?) as usize;
            if len > 1024 || size > 32 << 20 || entries.len() >= 16384 {
                return None;
            }
            offset += 6;
            let path = normalize(std::str::from_utf8(blob.get(offset..offset + len)?).ok()?);
            offset += len;
            if offset + size > blob.len() || path.split('/').any(|p| p == "..") {
                return None;
            }
            entries.insert(path, offset..offset + size);
            offset += size;
        }
        Some(Self {
            has_videos: entries.keys().any(|key| super::video::is_video(key)),
            blob,
            entries,
            ..Self::default()
        })
    }
    pub(super) fn has_folder(&self, path: &str) -> bool {
        let prefix = format!("{}/", normalize(path));
        self.entries.keys().any(|key| key.starts_with(&prefix))
    }
    fn key(&self, name: &str) -> String {
        if name.starts_with("flexdmd.resources.") {
            return name.to_owned();
        }
        let folder = normalize(&self.folder);
        // VPX scripts may pass an absolute Windows path. Keep the project
        // directory and any subdirectories, never the host filesystem prefix.
        let mut project = folder.as_str();
        while let Some((part, rest)) = project.split_once('/') {
            if part.ends_with(".flexdmd") || part.ends_with(".ultradmd") {
                break;
            }
            project = rest;
        }
        normalize(&format!("{project}/{name}"))
    }
    pub fn range(&self, name: &str) -> Option<Range<usize>> {
        self.entries.get(&self.key(name)).cloned()
    }
    pub fn bytes(&self, range: Range<usize>) -> Option<&[u8]> {
        self.blob.get(range)
    }
    pub fn data(&self, name: &str) -> Option<&[u8]> {
        if let Some(face) = name.strip_prefix("flexdmd.resources.") {
            return super::resources::builtin(face);
        }
        self.blob.get(self.entries.get(&self.key(name))?.clone())
    }
    pub fn clip(&mut self, name: &str) -> Option<Rc<Clip>> {
        let key = self.key(name);
        if let Some(clip) = self.decoded.get(&key).and_then(Weak::upgrade) {
            return Some(clip);
        }
        let bytes = self.data(name)?;
        let mut clip = Clip {
            frames: Vec::new(),
            duration: 0,
            resident: self.resident.clone(),
            size: 0,
        };
        if key.ends_with(".gif") {
            let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
            let (w, h) = decoder.dimensions();
            if w > 2048 || h > 2048 {
                return None;
            }
            for frame in decoder.into_frames() {
                let frame = frame.ok()?;
                let (num, den) = frame.delay().numer_denom_ms();
                clip.push(frame.into_buffer(), (num / den).max(10))?;
            }
        } else {
            let mut reader = ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(2048);
            limits.max_image_height = Some(2048);
            limits.max_alloc = Some(32 << 20);
            reader.limits(limits);
            clip.push(reader.decode().ok()?.into_rgba8(), 1)?;
        }
        clip.frames.first()?;
        self.loaded += 1;
        let clip = Rc::new(clip);
        self.decoded.insert(key, Rc::downgrade(&clip));
        Some(clip)
    }
}

pub struct Clip {
    frames: Vec<(u64, RgbaImage)>,
    duration: u64,
    resident: Rc<Cell<usize>>,
    size: usize,
}
impl Clip {
    pub fn duration_ms(&self) -> u64 {
        self.duration
    }
    fn push(&mut self, image: RgbaImage, delay: u32) -> Option<()> {
        let total = self.resident.get() + image.len();
        if total > 96 << 20 || self.frames.len() >= 4096 {
            return None;
        }
        self.resident.set(total);
        self.size += image.len();
        self.duration += delay as u64;
        self.frames.push((self.duration, image));
        Some(())
    }
    pub fn frame(&self, elapsed: u64) -> &RgbaImage {
        let time = elapsed % self.duration;
        &self.frames[self.frames.partition_point(|(end, _)| *end <= time)].1
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        self.resident.set(self.resident.get() - self.size);
    }
}
