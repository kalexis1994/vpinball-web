//! Read-only file mappings retain the ROM slot after close(2). Each cache
//! miss reads at most one page, regardless of the requested mapping length.
use super::{LOW_LIMIT, PAGE, Page, STACK_SIZE, STACK_TOP};
use std::io;

pub(crate) trait Source {
    fn read_at(&mut self, slot: usize, offset: u64, out: &mut [u8]) -> io::Result<()>;
}
struct View {
    base: u32,
    length: u32,
    slot: usize,
    offset: u64,
}
const CACHE_PAGES: usize = 256;
#[derive(Default)]
pub(crate) struct Mappings<'a> {
    pub source: Option<Box<dyn Source + 'a>>,
    views: Vec<View>,
    cache: Vec<Option<(u32, Box<Page>)>>,
    pub reads: u64,
}
impl Mappings<'_> {
    pub fn unmap(&mut self, base: u32, end: u32) -> Result<u32, i32> {
        let Some(index) = self
            .views
            .iter()
            .position(|v| v.base == base && v.length.next_multiple_of(PAGE) == end - base)
        else {
            return Err(-22);
        };
        self.views.remove(index);
        self.cache.clear();
        if !self.views.is_empty() {
            self.cache.resize_with(CACHE_PAGES, || None);
        }
        Ok(0)
    }
    pub fn map(&mut self, slot: usize, size: u64, offset: u64, length: u32) -> Result<u32, i32> {
        if length == 0 || offset.saturating_add(u64::from(length)) > size {
            return Err(-22);
        }
        if self.source.is_none() {
            return Err(-5);
        }
        if self.views.len() >= 1024 {
            return Err(-12);
        }
        let rounded = length.checked_next_multiple_of(PAGE).ok_or(-12)?;
        let ceiling = self
            .views
            .iter()
            .filter(|v| v.base != LOW_LIMIT)
            .map(|v| v.base)
            .min()
            .unwrap_or(STACK_TOP - STACK_SIZE);
        let base = if let Some(first) = self.views.iter().find(|v| v.base == LOW_LIMIT) {
            let start = ceiling.checked_sub(rounded).ok_or(-12)?;
            if start < first.base + first.length {
                return Err(-12);
            }
            start
        } else {
            if rounded > ceiling - LOW_LIMIT {
                return Err(-12);
            }
            LOW_LIMIT
        };
        self.views.push(View {
            base,
            length,
            slot,
            offset,
        });
        self.cache.resize_with(CACHE_PAGES, || None);
        Ok(base)
    }
    pub fn page(&mut self, address: u32) -> Option<&Page> {
        let key = address / PAGE;
        let entry = self.cache.get_mut(key as usize % CACHE_PAGES)?;
        if entry.as_ref().is_none_or(|(tag, _)| *tag != key) {
            let start = key * PAGE;
            let view = self
                .views
                .iter()
                .find(|v| start.wrapping_sub(v.base) < v.length)?;
            let relative = start - view.base;
            let count = (view.length - relative).min(PAGE) as usize;
            let mut page = entry
                .take()
                .map_or_else(|| Box::new([0; PAGE as usize]), |(_, page)| page);
            self.source
                .as_mut()?
                .read_at(
                    view.slot,
                    view.offset + u64::from(relative),
                    &mut page[..count],
                )
                .ok()?;
            page[count..].fill(0);
            *entry = Some((key, page));
            self.reads += 1;
        }
        Some(&entry.as_ref()?.1)
    }
}
