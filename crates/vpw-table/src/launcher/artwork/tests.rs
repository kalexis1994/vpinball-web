use super::*;
use serde_json::json;

#[test]
fn crop_before_quarter_turn_and_explicit_flip_preserve_asymmetric_marks() {
    let pixels = RgbaImage::from_fn(100, 100, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
    let mut mapping: Mapping = serde_json::from_value(json!({"source":{"kind":"vpx","name":"Cab"},
        "crop":[0.03,0.18,0.22,0.80],"clockwise":270}))
    .unwrap();
    let rotated = mapping.resolve(Surface::Backglass, &pixels).unwrap();
    assert_eq!(rotated.dimensions(), (80, 22));
    assert_eq!(rotated.get_pixel(0, 0).0, [24, 18, 0, 255]);
    mapping.flip_x = true;
    assert_eq!(
        mapping
            .resolve(Surface::Backglass, &pixels)
            .unwrap()
            .get_pixel(0, 0)
            .0,
        [24, 97, 0, 255]
    );
    mapping.crop = Some([0.3, 0., 0.8, 1.]);
    assert!(mapping.resolve(Surface::Backglass, &pixels).is_none());
}

#[test]
fn normalized_profiles_match_integer_crop_order_for_all_reviewed_right_sides() {
    let pixels = RgbaImage::from_fn(287, 319, |x, y| image::Rgba([x as u8, y as u8, 1, 255]));
    let catalog: Vec<serde_json::Value> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/editions.json"))).unwrap();
    let mut checked = 0;
    for entry in catalog {
        let right = &entry["panels"]["cabinetRight"];
        if right.is_null() {
            continue;
        }
        let mapping: Mapping = serde_json::from_value(right.clone()).unwrap();
        // Only the legacy integer percentage mappings have this reference.
        let Some(rect) = mapping.crop else { continue };
        if mapping.flip_x
            || mapping.flip_y
            || !matches!(mapping.clockwise, 0 | 270)
            || rect
                .iter()
                .any(|v| (100. * v - (100. * v).round()).abs() > 1e-9)
        {
            continue;
        }
        let [x, y, w, h] = rect.map(|v| (100. * v).round() as u32);
        let crop = imageops::crop_imm(
            &pixels,
            x * 287 / 100,
            y * 319 / 100,
            w * 287 / 100,
            h * 319 / 100,
        )
        .to_image();
        let expected = if mapping.clockwise == 270 {
            imageops::rotate270(&crop)
        } else {
            crop
        };
        assert_eq!(
            mapping.resolve(Surface::Backglass, &pixels).unwrap(),
            expected
        );
        checked += 1;
    }
    assert!(checked >= 20);
}

#[test]
fn contain_pads_while_cover_trims_and_stretch_preserves_the_edges() {
    let pixels = RgbaImage::from_fn(192, 192, |_, y| image::Rgba([y as u8, 0, 0, 255]));
    let mut mapping: Mapping = serde_json::from_value(json!({
        "source": {"kind": "vpx", "name": "Front"}
    }))
    .unwrap();
    let front = |m: &Mapping| m.resolve(Surface::CabinetFront, &pixels).unwrap();
    let padded = front(&mapping);
    assert_eq!(padded.get_pixel(95, 0).0, [30, 35, 54, 255]);
    assert_eq!(padded.get_pixel(96, 0).0, [0, 0, 0, 255]);
    mapping.fit = Fit::Cover;
    assert_eq!(front(&mapping).get_pixel(0, 0).0[0], 48);
    mapping.fit = Fit::Stretch;
    assert_eq!(front(&mapping).get_pixel(0, 0).0[0], 0);
}

#[test]
fn missing_opposite_side_does_not_invent_a_mirrored_print() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    RgbaImage::new(32, 16)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let key = "panel-cabinetLeft.png".to_owned();
    let art = Artwork {
        panels: BTreeMap::from([
            (Surface::CabinetLeft, Mapping::embedded(key.clone())),
            (
                Surface::CabinetRight,
                Mapping::embedded("panel-missing.png".into()),
            ),
        ]),
        assets: BTreeMap::from([(key, bytes.into_inner())]),
    };
    let prints = art.resolve(&[]);
    assert_eq!(
        prints.keys().copied().collect::<Vec<_>>(),
        [Surface::CabinetLeft]
    );
}

#[test]
fn legacy_profiles_never_read_unresolved_donors() {
    let mapping = json!({"source":"localDonor","name":"Cab"});
    assert!(legacy(&json!({"cabinetSide":mapping})).panels.is_empty());
    let art = legacy(&json!({"cabinetSide":{"source":"vpx","name":"Cab"}}));
    assert_eq!(art.panels.len(), 2);
    assert!(art.resolve(&[]).is_empty());
}
