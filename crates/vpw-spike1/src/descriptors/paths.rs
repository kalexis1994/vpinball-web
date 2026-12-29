//! The firmware namespace is independent of host paths and drive letters.
use super::storage::Contents;
use super::{Descriptor, Descriptors, File};
use crate::{Game, memory::AddressSpace};
use std::collections::BTreeMap;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
pub(super) enum Node {
    Written(Rc<RefCell<Contents>>),
    Directory,
    Device(String),
    Firmware(usize, u64),
}
pub(crate) struct Paths {
    usage: Rc<Cell<usize>>,
    cwd: String,
    executable: String,
    entries: BTreeMap<String, Node>,
}
impl Paths {
    pub fn new(game: Game) -> Self {
        let folder = format!("/games/{}", game.folder);
        let mut entries = BTreeMap::new();
        for path in ["/", "/data", "/tmp", "/games", "/dev", &folder] {
            entries.insert(path.to_owned(), Node::Directory);
        }
        for (slot, &(file, size, _)) in game.files.iter().enumerate() {
            entries.insert(format!("{folder}/{file}"), Node::Firmware(slot, size));
        }
        Self {
            cwd: "/".into(),
            executable: format!("{folder}/game"),
            entries,
            usage: Default::default(),
        }
    }
    fn absolute(&self, path: &str) -> Result<String, i32> {
        if path.is_empty() {
            return Err(-2);
        }
        let mut parts = Vec::new();
        let base = if path.starts_with('/') { "" } else { &self.cwd };
        for part in base.split('/').chain(path.split('/')) {
            match part {
                "." | "" => (),
                ".." => {
                    parts.pop();
                }
                _ => parts.push(part),
            }
        }
        let result = format!("/{}", parts.join("/"));
        if result.len() >= 4096 {
            return Err(-36);
        }
        Ok(result)
    }
    fn lookup(&self, path: &str) -> Result<Node, i32> {
        if path.starts_with("/dev/") {
            return Ok(Node::Device(path.to_owned()));
        }
        self.entries.get(path).cloned().ok_or(-2)
    }
    fn list(&self, path: &str) -> Vec<(String, u8)> {
        let mut entries = vec![(".".into(), 4), ("..".into(), 4)];
        let prefix = format!("{}/", path.trim_end_matches('/'));
        for (name, node) in &self.entries {
            if let Some(leaf) = name.strip_prefix(&prefix)
                && !leaf.is_empty()
                && !leaf.contains('/')
            {
                entries.push((
                    leaf.into(),
                    if matches!(node, Node::Directory) {
                        4
                    } else {
                        8
                    },
                ));
            }
        }
        entries
    }
}

fn stat(mem: &mut AddressSpace, buf: u32, node: &Node, inode: u32) -> Result<i32, i32> {
    let (mode, size): (u32, u64) = match node {
        Node::Directory => (0o40755, 4096),
        Node::Written(data) => (0o100755, data.borrow().len()),
        Node::Device(_) => (0o20666, 0),
        Node::Firmware(_, bytes) => (0o100755, *bytes),
    };
    // ARM EABI stat64 has a padded dev_t and both 32- and 64-bit inode fields.
    let mut bytes = [0; 104];
    for (at, value) in [
        (0, 1),
        (12, inode),
        (16, mode),
        (20, 1),
        (56, 4096),
        (96, inode),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[48..56].copy_from_slice(&size.to_le_bytes());
    bytes[64..72].copy_from_slice(&size.div_ceil(512).to_le_bytes());
    mem.copy_out(buf, &bytes)
}
impl Descriptors {
    pub fn map_file(
        &self,
        [_, length, _, _, fd, offset]: [u32; 6],
        mem: &mut AddressSpace,
    ) -> Result<u32, i32> {
        let descriptor = self
            .slots
            .get(fd as usize)
            .and_then(Option::as_ref)
            .ok_or(-9)?;
        let File::Node(Node::Firmware(slot, size)) = descriptor.open.file else {
            return Err(-19);
        };
        mem.files.map(slot, size, offset as u64 * 4096, length)
    }
    pub fn path_call(
        &mut self,
        nr: u32,
        [a, b, c, ..]: [u32; 6],
        mem: &mut AddressSpace,
    ) -> Result<i32, i32> {
        if nr == 183 {
            let cwd = format!("{}\0", self.paths.cwd);
            if cwd.len() > b as usize {
                return Err(-34);
            }
            mem.copy_out(a, cwd.as_bytes())?;
            return Ok(cwd.len() as i32);
        }
        if matches!(nr, 108 | 197 | 217) {
            let fd = self
                .slots
                .get(a as usize)
                .and_then(Option::as_ref)
                .ok_or(-9)?;
            if nr == 217 {
                let File::Directory(entries) = &fd.open.file else {
                    return Err(-20);
                };
                let mut used = 0u32;
                while let Some((name, kind)) = entries.get(fd.open.position.get() as usize) {
                    let next = fd.open.position.get() + 1;
                    let length = (20 + name.len()).next_multiple_of(8);
                    if length as u32 > c - used {
                        if used == 0 {
                            return Err(-22);
                        }
                        break;
                    }
                    let mut record = vec![0; length];
                    record[..8].copy_from_slice(&next.to_le_bytes());
                    record[8..16].copy_from_slice(&next.to_le_bytes());
                    record[16..18].copy_from_slice(&(length as u16).to_le_bytes());
                    record[18] = *kind;
                    record[19..19 + name.len()].copy_from_slice(name.as_bytes());
                    mem.copy_out(b.checked_add(used).ok_or(-14)?, &record)?;
                    fd.open.position.set(next);
                    used += length as u32;
                }
                return Ok(used as i32);
            }
            let node = match &fd.open.file {
                File::Node(node) => node,
                File::Directory(_) => &Node::Directory,
                _ => &Node::Device(String::new()),
            };
            return stat(mem, b, node, a + 1);
        }
        let at = matches!(nr, 322 | 327 | 334);
        let path = mem.path(if at { b } else { a })?;
        if at && a as i32 != -100 && !path.starts_with('/') {
            return Err(-9);
        }
        let arg = if at { c } else { b };
        let path = self.paths.absolute(&path)?;
        if nr == 85 {
            if path != "/proc/self/exe" {
                return Err(-22);
            }
            let exe = self.paths.executable.as_bytes();
            let count = exe.len().min(c as usize);
            mem.copy_out(b, &exe[..count])?;
            return Ok(count as i32);
        }
        if nr == 39 {
            if self.paths.entries.contains_key(&path) {
                return Err(-17);
            }
            if !writable(&path) {
                return Err(-30);
            }
            if self.paths.entries.len() >= 1024 {
                return Err(-28);
            }
            let parent = path.rsplit_once('/').unwrap().0;
            if !parent.is_empty() && !matches!(self.paths.lookup(parent)?, Node::Directory) {
                return Err(-20);
            }
            self.paths.entries.insert(path, Node::Directory);
            return Ok(0);
        }
        let creating = matches!(nr, 5 | 322) && arg & 0x40 != 0;
        let node = match self.paths.lookup(&path) {
            Ok(_) if creating && arg & 0x80 != 0 => return Err(-17),
            Ok(node) => node,
            Err(-2) if creating && arg & 0x4000 == 0 => {
                if !writable(&path) {
                    return Err(-30);
                }
                if self.paths.entries.len() >= 1024 {
                    return Err(-28);
                }
                let parent = path.rsplit_once('/').unwrap().0;
                if !matches!(self.paths.lookup(parent)?, Node::Directory) {
                    return Err(-20);
                }
                let node = Node::Written(Rc::new(RefCell::new(Contents::new(
                    self.paths.usage.clone(),
                ))));
                self.paths.entries.insert(path.clone(), node.clone());
                node
            }
            Err(e) => return Err(e),
        };
        match nr {
            10 | 38 if matches!(node, Node::Written(_)) => {
                if nr == 38 {
                    let to = self.paths.absolute(&mem.path(b)?)?;
                    if !writable(&to) {
                        return Err(-30);
                    }
                    if path == to {
                        return Ok(0);
                    }
                    if matches!(self.paths.lookup(&to), Ok(Node::Directory)) {
                        return Err(-21);
                    }
                    let parent = to.rsplit_once('/').unwrap().0;
                    if !matches!(self.paths.lookup(parent)?, Node::Directory) {
                        return Err(-20);
                    }
                    self.paths.entries.insert(to, node);
                }
                self.paths.entries.remove(&path);
                Ok(0)
            }
            10 | 38 => Err(-30),
            12 if matches!(node, Node::Directory) => {
                self.paths.cwd = path;
                Ok(0)
            }
            12 => Err(-20),
            33 | 334 => Ok(0),
            106 | 195 | 196 | 327 => stat(mem, arg, &node, 1),
            5 | 322 => {
                if arg & 0x4000 != 0 && !matches!(node, Node::Directory) {
                    return Err(-20);
                }
                if arg & 0x243 != 0 && matches!(node, Node::Directory) {
                    return Err(-21);
                }
                if arg & 0x203 != 0 && matches!(node, Node::Firmware(..)) {
                    return Err(-30);
                }
                if arg & 0x200 != 0
                    && let Node::Written(data) = &node
                {
                    data.borrow_mut().truncate()
                }
                let file = match path.as_str() {
                    _ if matches!(node, Node::Directory) => File::Directory(self.paths.list(&path)),
                    "/dev/console" | "/dev/tty" => File::Console,
                    _ => File::Node(node),
                };
                let fd = self.free(0)?;
                self.slots[fd] = Some(Descriptor::new(file, arg));
                Ok(fd as i32)
            }
            _ => Err(-38),
        }
    }
}

fn writable(path: &str) -> bool {
    path.starts_with("/data/") || path.starts_with("/tmp/")
}
