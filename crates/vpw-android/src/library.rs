//! App-private bundles. Only the system picker sees external URIs.
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};
use vpw_package::Package;

pub struct Library {
    root: PathBuf,
    pending: Option<String>,
}

fn open(path: &Path) -> io::Result<Package<File>> {
    let package = Package::open(File::open(path)?)?;
    if package.bundle_index().is_none() {
        return Err(io::Error::other(
            "Select a VPB bundle with embedded firmware",
        ));
    }
    Ok(package)
}

fn firmware(package: &Package<File>) -> Value {
    let manifest = package.manifest();
    match manifest.rom_set.as_deref() {
        Some(set) => {
            json!({"status":"required","name":set,"zip":format!("{set}.zip"),"embedded":manifest.rom_index().is_some()})
        }
        None => json!({"status":"none"}),
    }
}

impl Library {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(root.join("tables"))?;
        Ok(Self {
            root,
            pending: None,
        })
    }

    pub fn path(&self, name: &str) -> io::Result<PathBuf> {
        if !name.to_ascii_lowercase().ends_with(".vpb")
            || name.contains(['/', '\\', ':', '\0'])
            || name.len() > 240
        {
            return Err(io::Error::other("Choose a .vpb file with a valid name"));
        }
        Ok(self.root.join("tables").join(name))
    }

    pub fn review(&mut self, name: &str) -> io::Result<Value> {
        self.pending = None;
        let destination = self.path(name)?;
        let path = self.root.join("incoming.tmp");
        let package = open(&path)?;
        if package.manifest().rom_set.is_some() && package.manifest().rom_index().is_none() {
            return Err(io::Error::other("This bundle needs an embedded ROM"));
        }
        self.pending = Some(name.to_owned());
        Ok(
            json!({"tables":[{"name":name,"size":path.metadata()?.len(),"origin":"Android","replaces":destination.exists(),"rom":firmware(&package)}]}),
        )
    }

    pub fn finish(&mut self, apply: bool) -> io::Result<()> {
        let Some(name) = self.pending.take() else {
            return Ok(());
        };
        let pending = self.root.join("incoming.tmp");
        if apply {
            // Validate all streams before replacing a previously working copy.
            open(&pending)?.verify()?;
            fs::rename(pending, self.path(&name)?)
        } else {
            fs::remove_file(pending)
        }
    }

    pub fn catalog(&self, mut thumbnail: impl FnMut(&str, &[u8])) -> io::Result<Value> {
        let mut tables = vec![];
        let mut usage = 0u64;
        for entry in fs::read_dir(self.root.join("tables"))? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().into_owned();
            let Ok(mut package) = open(&entry.path()) else {
                continue;
            };
            let card = vpw_table::launcher::read_package(&mut package);
            let image = card.as_ref().and_then(|c| c.photo.as_deref());
            if let Some(photo) = image {
                thumbnail(&id, photo);
            }
            let size = entry.metadata()?.len();
            usage += size;
            tables.push(
                json!({"id":id,"fileName":id,"fileSize":size,"rom":firmware(&package),
                "thumbMime":image.map(|_|"image/jpeg"),"machine":card.map(|c| c.machine)}),
            );
        }
        tables.sort_by_cached_key(|t| t["id"].as_str().unwrap_or_default().to_lowercase());
        Ok(json!({"tables":tables,"usage":usage,"bundlesOnly":true}))
    }

    pub fn export_plan(&self, name: &str) -> io::Result<Value> {
        let bundle = open(&self.path(name)?)?;
        let files: Vec<_> = bundle
            .manifest()
            .files
            .iter()
            .map(|f| (&f.name, f.original_size))
            .collect();
        Ok(json!(["review",{"filename":name,"files":files}]))
    }
}

pub fn table_hash(path: &Path) -> io::Result<String> {
    let package = open(path)?;
    let hash = &package.manifest().files[0].sha256;
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::Error::other("Invalid table identity"));
    }
    Ok(hash.clone())
}

pub fn backglass(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut bundle = open(path)?;
    let index = bundle
        .manifest()
        .files
        .iter()
        .position(|file| file.name.to_ascii_lowercase().ends_with(".directb2s"));
    index.map(|i| bundle.read_entry(i)).transpose()
}
