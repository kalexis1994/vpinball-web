//! Inspect the VPX artwork without executing scripts or loading a GPU.
use serde_json::json;
use vpin::vpx::gameitem::GameItemEnum;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args_os().skip(1) {
        let path = std::path::Path::new(&path);
        let table = vpw_table::ParsedTable::from_path(path)?;
        let (vpx, _, _) = table.into_scene(None);
        let info = &vpx.info;
        let images: Vec<_> = vpx
            .images
            .iter()
            .map(|i| json!([i.name, i.width, i.height]))
            .collect();
        let objects: Vec<_> = vpx
            .gameitems
            .iter()
            .filter_map(|item| match item {
                GameItemEnum::Primitive(p) if !p.image.is_empty() => Some(json!([p.name, p.image])),
                GameItemEnum::Flasher(f) if !f.image_a.is_empty() => {
                    Some(json!([f.name, f.image_a]))
                }
                _ => None,
            })
            .collect();
        println!(
            "{}",
            json!({"file":path.file_name().unwrap().to_string_lossy(),"name":info.table_name,"author":info.author_name,"version":info.table_version,"release":info.release_date,"field":vpx.gamedata.image,"desktop":vpx.gamedata.backglass_image_full_desktop,"images":images,"objects":objects})
        );
    }
    Ok(())
}
