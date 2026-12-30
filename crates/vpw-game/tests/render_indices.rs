//! Check every drawable item against the prior linear lookup on local bundles.
use std::{cell::RefCell, path::Path, rc::Rc};
use vpw_game::items::Items;
use vpw_math::Vec3;
use vpw_physics::engine::Engine;

#[test]
#[ignore = "requires local VPW_FRAME_TABLES separated by |"]
fn indexed_parts_match_file_order_and_the_linear_reference() {
    let paths = std::env::var("VPW_FRAME_TABLES").expect("set VPW_FRAME_TABLES");
    for path in paths.split('|') {
        let (vpx, scene, profile) =
            vpw_table::read_path_with_profile(Path::new(path), None).unwrap();
        let collision = vpw_table::physics::build_for_game(&vpx, &scene);
        let physics = Rc::new(RefCell::new(Engine::with_profile(
            collision.shapes,
            Vec3::ZERO,
            profile,
        )));
        let items = Items::new(&vpx, &collision.owners, physics);
        let mut count = 0;
        for index in 0..vpx.gameitems.len() {
            let reference = items.iter().find(|item| item.index == index);
            match (reference, items.by_index(index)) {
                (Some(old), Some(new)) => {
                    assert!(Rc::ptr_eq(old, new), "{path} item {index}");
                    count += 1;
                }
                (None, None) => {}
                _ => panic!("{path} item {index} resolved inconsistently"),
            }
        }
        assert!(count > 0);
        assert_eq!(count, items.len());
        for (shape, owner) in collision.owners.iter().enumerate() {
            let reference = owner.and_then(|index| items.by_index(index));
            assert_eq!(
                items.by_shape(shape).map(|item| item.index),
                reference.map(|item| item.index)
            );
        }
        for item in items.iter() {
            if let Some(trigger) = item.trigger {
                assert!(Rc::ptr_eq(item, items.by_trigger(trigger).unwrap()));
            }
        }
        assert!(items.by_shape(usize::MAX).is_none());
        assert!(items.by_trigger(usize::MAX).is_none());
        assert!(items.iter().map(|item| item.index).is_sorted());
        println!(
            "{path} matched {count} named items across {} slots",
            vpx.gameitems.len()
        );
    }
}
