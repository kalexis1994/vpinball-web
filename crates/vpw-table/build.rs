//! Compile the offline edition catalog in deterministic order. Reject mistakes
//! here so adding a file cannot make the player fail during a table import.
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path};

fn main() {
    let root = Path::new("../../data/tables");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut entries = BTreeMap::new();
    for folder in fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
    {
        for path in fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|s| s == "json"))
        {
            let mut entry: Value = serde_json::from_slice(&fs::read(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let hash = validate_edition(&entry, &path);
            // Local verification hints must not override script or ROM selection.
            let fields = entry.as_object_mut().unwrap();
            for key in ["notes", "firmware", "schema"] {
                fields.remove(key);
            }
            assert!(
                entries.insert(hash, entry).is_none(),
                "Duplicate edition in {path:?}"
            );
        }
    }
    for entry in entries.values() {
        if let Some(donor) = entry.get("donor") {
            let source = entries
                .get(donor.as_str().unwrap())
                .expect("Missing donor edition");
            assert!(
                source.get("donor").is_none()
                    && source["machine"]["name"] == entry["machine"]["name"],
                "Invalid donor {donor}"
            );
        }
    }
    let output = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("editions.json");
    fs::write(
        output,
        serde_json::to_vec(&entries.into_values().collect::<Vec<_>>()).unwrap(),
    )
    .unwrap();
}

fn check_fields(object: &Value, allowed: &[&str], path: &Path) {
    let Some(fields) = object.as_object() else {
        panic!("Expected an object in {path:?}");
    };
    for key in fields.keys() {
        assert!(
            allowed.contains(&key.as_str()),
            "Unknown field {key} in {path:?}"
        );
    }
}

fn validate_edition(entry: &Value, path: &Path) -> String {
    let hash = entry["sha256"].as_str().unwrap_or_default().to_owned();
    check_fields(
        entry,
        &[
            "schema",
            "sha256",
            "size",
            "machine",
            "edition",
            "references",
            "donor",
            "panels",
            "artwork",
            "firmware",
            "notes",
        ],
        path,
    );
    assert!(
        hash.len() == 64
            && hash
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "Invalid VPX digest in {path:?}"
    );
    assert!(
        entry["schema"] == 1
            && entry["size"].as_u64().is_some_and(|s| s > 0)
            && entry["machine"]["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty() && name.len() <= 160)
            && entry["edition"]["label"]
                .as_str()
                .is_some_and(|label| !label.is_empty())
            && entry["references"].is_object(),
        "Invalid edition in {path:?}"
    );
    let panels = entry["panels"].as_object().expect("Missing panels");
    assert!(
        entry["artwork"]
            == if panels.is_empty() {
                "automatic"
            } else {
                "mapped"
            },
        "Inconsistent art status in {path:?}"
    );

    for (panel, script) in panels {
        validate_mapping(panel, script, path);
    }
    hash
}

fn validate_mapping(panel: &str, script: &Value, path: &Path) {
    check_fields(
        script,
        &["source", "crop", "clockwise", "flipX", "flipY", "fit"],
        path,
    );
    check_fields(&script["source"], &["kind", "name"], path);
    assert!(
        script
            .get("fit")
            .is_none_or(|fit| matches!(fit.as_str(), Some("contain" | "cover" | "stretch")))
            && ["flipX", "flipY"]
                .iter()
                .all(|key| script.get(key).is_none_or(Value::is_boolean)),
        "Invalid transform for {panel} in {path:?}"
    );
    assert!(
        matches!(
            panel,
            "cabinetLeft"
                | "cabinetRight"
                | "cabinetFront"
                | "backboxLeft"
                | "backboxRight"
                | "speakerPanel"
                | "backglass"
        ),
        "Unknown surface {panel} in {path:?}"
    );
    assert!(
        script["source"]["kind"] == "vpx"
            && script["source"]["name"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            || (panel == "backglass" && script["source"]["kind"] == "directb2s"),
        "Invalid source for {panel} in {path:?}"
    );
    if let Some(rect) = script.get("crop") {
        let [x, y, w, h]: [f64; 4] =
            serde_json::from_value(rect.clone()).expect("Expected four crop coordinates");
        assert!(
            x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. + 1e-12 && y + h <= 1. + 1e-12,
            "Invalid crop for {panel} in {path:?}"
        );
    }
    assert!(
        script
            .get("clockwise")
            .is_none_or(|r| matches!(r.as_u64(), Some(0 | 90 | 180 | 270))),
        "Invalid rotation in {path:?}"
    );
}
