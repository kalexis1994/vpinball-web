use vpin::vpx::VPX;
use vpw_physics::PhysicsProfile;
use vpw_physics::constants::{DEFAULT_TABLE_GRAVITY, GRAVITYCONST};
use vpw_table::geometry::table_physics;

#[test]
fn engine_uses_the_stored_acceleration_and_difficulty_adjusted_slope() {
    let mut table = VPX::default();
    table.gamedata.angle_tilt_min = 4.0;
    table.gamedata.angle_tilt_max = 8.0;
    table.gamedata.global_difficulty = 0.25;
    table.gamedata.gravity = 1.8265976;
    let mut settings = table_physics(&table);
    settings.profile = PhysicsProfile::V10_9;
    let engine = settings.create_engine(Vec::new());

    let slope = 5.0_f32.to_radians();
    assert_eq!(engine.physics_profile(), PhysicsProfile::V10_9);
    assert_eq!(engine.slope_rad, slope);
    assert!((engine.gravity.y - table.gamedata.gravity * slope.sin()).abs() < 1e-6);
    assert!((engine.gravity.z + table.gamedata.gravity * slope.cos()).abs() < 1e-6);
}

#[test]
fn missing_acceleration_uses_the_editor_multiplier_converted_to_table_units() {
    let mut table = VPX::default();
    table.gamedata.gravity = 0.0;
    let engine = table_physics(&table).create_engine(Vec::new());
    let expected = DEFAULT_TABLE_GRAVITY * GRAVITYCONST;
    assert!((engine.gravity.length() - expected).abs() < 1e-6);
}
