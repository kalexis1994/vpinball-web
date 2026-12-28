//! Tests for bumpers, gates, spinners and kickers.
//!
//! What sets these pieces apart from a wall is that they **react**: they kick
//! the ball, they open, they spin or they capture it. That is what gets
//! verified.

use vpw_math::{Vec2, Vec3};
use vpw_physics::ball::Ball;
use vpw_physics::collision::{CollisionEvent, Material};
use vpw_physics::constants::DEFAULT_BALL_SIZE;
use vpw_physics::engine::{Engine, Event, Shape};
use vpw_physics::parts::{Bumper, Gate, Kicker, KickerHit, PivotAxis, Spinner};
use vpw_physics::shapes::{HitCircle, HitPlane};

const R: f32 = DEFAULT_BALL_SIZE;

fn circle(radius: f32, elasticity: f32) -> HitCircle {
    HitCircle {
        center: Vec2::ZERO,
        radius,
        z_low: 0.0,
        z_high: 60.0,
        material: Material {
            elasticity,
            elasticity_falloff: 0.0,
            friction: 0.3,
            scatter: 0.0,
        },
    }
}

fn incoming_ball(vx: f32) -> Ball {
    let mut b = Ball::new(Vec3::new(70.0, 0.0, 25.0), R);
    b.vel = Vec3::new(vx, 0.0, 0.0);
    b
}

fn contact() -> CollisionEvent {
    CollisionEvent {
        hit_normal: Vec3::X,
        hit_distance: 0.0,
        ..CollisionEvent::default()
    }
}

// ---------------------------------------------------------------- bumper ---

#[test]
fn a_bumper_kicks_the_ball() {
    let mut bp = Bumper::new(circle(45.0, 0.5), 20.0, 1.0);
    let mut b = incoming_ball(-30.0);
    let before = b.vel.length();

    let fired = bp.collide(&mut b, &contact(), 0.0);

    assert!(fired, "at that velocity it should have fired");
    assert!(
        b.vel.length() > before,
        "it has to come out faster: {before:.1} -> {:.1}",
        b.vel.length()
    );
    assert!(b.vel.x > 0.0, "and the other way");
    assert!(bp.hit, "and report that it fired, for the animation");
}

#[test]
fn a_graze_does_not_fire_the_bumper() {
    // The threshold keeps the table from firing on its own with slow balls.
    let mut bp = Bumper::new(circle(45.0, 0.5), 20.0, 10.0);
    let mut b = incoming_ball(-2.0);
    let before = b.vel.length();

    let fired = bp.collide(&mut b, &contact(), 0.0);

    assert!(!fired);
    assert!(b.vel.length() < before, "it only bounces");
    assert!(!bp.hit);
}

#[test]
fn the_threshold_is_measured_against_the_incoming_velocity() {
    // The order matters: if it were measured after the bounce, the threshold
    // would be comparing against a velocity that has already changed sign and
    // magnitude.
    let mut strong = Bumper::new(circle(45.0, 0.9), 20.0, 25.0);
    let mut b = incoming_ball(-30.0);
    assert!(
        strong.collide(&mut b, &contact(), 0.0),
        "it came in at 30 with a threshold of 25: it has to fire"
    );

    let mut tight = Bumper::new(circle(45.0, 0.9), 20.0, 35.0);
    let mut b2 = incoming_ball(-30.0);
    assert!(
        !tight.collide(&mut b2, &contact(), 0.0),
        "it came in at 30 with a threshold of 35: it must not fire"
    );
}

#[test]
fn a_disabled_bumper_does_not_stop_the_ball() {
    let bp = Bumper::new(circle(45.0, 0.5), 20.0, 1.0);
    let mut disabled = bp.clone();
    disabled.enabled = false;
    let b = incoming_ball(-30.0);

    assert!(bp.hit_test(&b, 1.0).is_some(), "enabled it does hit");
    assert!(disabled.hit_test(&b, 1.0).is_none(), "disabled it does not");
}

// ------------------------------------------------------------------ gate ---

fn pivot_axis() -> PivotAxis {
    PivotAxis {
        center: Vec2::ZERO,
        length: 50.0,
        rotation_deg: 0.0,
        height: 40.0,
        z_low: 0.0,
        angle_min: 0.0,
        angle_max: std::f32::consts::FRAC_PI_2,
        damping: 0.985,
    }
}

fn gate(two_way: bool) -> Gate {
    Gate::new(pivot_axis(), 0.25, two_way)
}

/// A ball crossing the gate's axis, coming from +y towards -y.
fn crossing_ball(vy: f32) -> Ball {
    let mut b = Ball::new(Vec3::new(0.0, -vy.signum() * 30.0, 25.0), R);
    b.vel = Vec3::new(0.0, vy, 0.0);
    b
}

#[test]
fn the_gate_detects_the_ball_on_both_faces() {
    let g = gate(false);
    let from_one_side = g.hit_test(&crossing_ball(-40.0), 1.0);
    let from_the_other = g.hit_test(&crossing_ball(40.0), 1.0);

    assert!(
        from_one_side.is_some(),
        "it has to see it coming from one side"
    );
    assert!(from_the_other.is_some(), "and from the other one too");
    assert_ne!(
        from_one_side.unwrap().hit_flag,
        from_the_other.unwrap().hit_flag,
        "and tell which of the two faces it came in through"
    );
}

#[test]
fn the_ball_goes_through_the_gate_without_being_deflected() {
    // The gate does not stop it: it is a pass-through line. What stops the
    // ball on the wrong side is a separate rigid segment the table adds.
    let mut g = gate(false);
    let b = crossing_ball(-40.0);
    let before = b.vel;

    let c = g.hit_test(&b, 1.0).expect("it should have detected it");
    g.collide(&b, &c);

    assert_eq!(b.vel, before, "the ball carries on unchanged");
}

#[test]
fn a_ball_that_does_not_reach_the_axis_does_not_touch_it() {
    let g = gate(false);
    let mut far = Ball::new(Vec3::new(0.0, -400.0, 25.0), R);
    far.vel = Vec3::new(0.0, -1.0, 0.0); // moving away

    assert!(g.hit_test(&far, 1.0).is_none());
}

#[test]
fn a_ball_flying_over_the_top_does_not_touch_the_gate() {
    // The axis is finite in z. A ball on a ramp above does not move it.
    let g = gate(false);
    let mut high = crossing_ball(-40.0);
    high.pos.z = 300.0;

    assert!(g.hit_test(&high, 1.0).is_none());
}

#[test]
fn a_ball_opens_the_gate_by_pushing_it() {
    let mut g = gate(false);
    let b = crossing_ball(-40.0);
    let c = g.hit_test(&b, 1.0).expect("it should have detected it");

    g.collide(&b, &c);

    assert!(g.angle_speed.abs() > 0.0, "it should start to open");
}

#[test]
fn the_one_way_gate_barely_gives_way_from_behind() {
    // It is what keeps the ball from coming back the way it came. The original
    // leaves it a bounce of 1/50 so the door does not look completely rigid.
    let mut from_front = gate(false);
    let mut from_behind = gate(false);
    let b = incoming_ball(-30.0);

    let mut c = contact();
    c.hit_flag = true;
    from_front.collide(&b, &c);

    c.hit_flag = false;
    from_behind.collide(&b, &c);

    assert!(
        from_behind.angle_speed.abs() < from_front.angle_speed.abs() / 10.0,
        "from behind it has to barely give way: {} vs {}",
        from_behind.angle_speed,
        from_front.angle_speed
    );
}

#[test]
fn a_two_way_gate_gives_way_to_both_sides() {
    let mut a = gate(true);
    let mut b_gate = gate(true);
    let b = incoming_ball(-30.0);

    let mut c = contact();
    c.hit_flag = false;
    a.collide(&b, &c);
    c.hit_flag = true;
    b_gate.collide(&b, &c);

    assert!(a.angle_speed.abs() > 0.1, "from one side it does");
    assert!(b_gate.angle_speed.abs() > 0.1, "from the other one too");
    assert!(
        a.angle_speed * b_gate.angle_speed < 0.0,
        "and towards opposite sides: {} and {}",
        a.angle_speed,
        b_gate.angle_speed
    );
}

#[test]
fn hitting_the_gate_low_makes_it_spin_more() {
    // The angular velocity comes from the linear one divided by the height of
    // the axis. It is what happens with a real door: more leverage down low.
    let mut tall = Gate::new(
        PivotAxis {
            height: 200.0,
            ..pivot_axis()
        },
        0.25,
        false,
    );
    let mut short = Gate::new(
        PivotAxis {
            height: 20.0,
            ..pivot_axis()
        },
        0.25,
        false,
    );

    let b = incoming_ball(-30.0);
    let mut c = contact();
    c.hit_flag = true;
    tall.collide(&b, &c);
    short.collide(&b, &c);

    assert!(
        short.angle_speed > tall.angle_speed,
        "a lower axis spins more: {} vs {}",
        short.angle_speed,
        tall.angle_speed
    );
}

#[test]
fn the_gate_closes_on_its_own() {
    // Without the gravity term the door would stay open forever. It is the
    // difference between a door and a hole.
    let mut g = gate(false);
    g.angle = 1.0;
    g.angle_speed = 0.0001;

    let initial = g.angle_speed;
    g.update_velocities();

    assert!(
        g.angle_speed < initial,
        "gravity has to be braking it: {} -> {}",
        initial,
        g.angle_speed
    );
}

#[test]
fn the_gate_returns_to_rest_and_stays_still() {
    // Without the cutoff, a slow ball leaves it animating forever.
    let mut g = gate(false);
    g.angle = 0.005;
    g.angle_speed = 0.005;

    g.update_velocities();

    assert_eq!(g.angle, g.angle_min, "it has to settle");
    assert_eq!(g.angle_speed, 0.0, "and stay still");
}

#[test]
fn the_gate_swings_open_and_then_closes_on_its_own() {
    // The full cycle of a door: the ball pushes it, the door opens, it hits
    // the stop, and gravity brings it back to rest. It is what separates a
    // door from a hole in the table.
    //
    // The original clamps with the angle from the **previous** round and only
    // then integrates, so the door spends one step outside its range before it
    // gets stopped. That is not a bug: it is the original's ordering, and the
    // margin below allows for it.
    let mut g = gate(false);
    let b = crossing_ball(-60.0);
    let c = g.hit_test(&b, 1.0).expect("it should have detected it");
    g.collide(&b, &c);
    assert!(g.angle_speed.abs() > 0.0, "the ball has to open it");

    let mut max_opening: f32 = 0.0;
    for _ in 0..5_000 {
        g.update_velocities();
        g.update_displacements(0.1);
        max_opening = max_opening.max(g.angle.abs());

        let margin = g.angle_speed.abs() * 0.1;
        assert!(
            g.angle.abs() <= g.angle_max + margin + 1e-3,
            "it escaped from its range: {} (max {}, margin {margin})",
            g.angle,
            g.angle_max
        );
    }

    assert!(
        max_opening > 0.1,
        "it should really have opened, it got to {max_opening}"
    );
    assert_eq!(g.angle, g.angle_min, "and end up closed");
    assert_eq!(g.angle_speed, 0.0, "and still");
}

// --------------------------------------------------------------- spinner ---

fn spinner(limited: bool) -> Spinner {
    Spinner::new(
        PivotAxis {
            center: Vec2::ZERO,
            length: 80.0,
            rotation_deg: 0.0,
            height: 40.0,
            z_low: 0.0,
            angle_min: 0.0,
            angle_max: if limited { 1.0 } else { 0.0 },
            damping: 0.9879,
        },
        0.3,
    )
}

#[test]
fn a_ball_makes_the_spinner_spin() {
    let mut s = spinner(false);
    let b = crossing_ball(-40.0);
    let c = s.hit_test(&b, 1.0).expect("it should have detected it");

    let spun = s.collide(&b, &c);

    assert!(spun, "from the front it has to spin");
    assert!(s.angle_speed.abs() > 0.0);
}

#[test]
fn the_spinner_does_not_spin_if_it_is_hit_from_behind() {
    let mut s = spinner(false);
    let mut b = incoming_ball(0.0);
    b.vel = Vec3::new(-40.0, 0.0, 0.0); // against the normal

    assert!(!s.collide(&b, &contact()), "from behind it does not count");
    assert_eq!(s.angle_speed, 0.0);
}

#[test]
fn the_spinner_marks_the_face_the_other_way_round_from_the_gate() {
    // It is not a cosmetic detail: the sign of the spin comes from it.
    // Changing it makes the spinner turn the opposite way from the one the
    // ball went through.
    let g = gate(false);
    let s = spinner(false);
    let b = crossing_ball(-40.0);

    let cg = g.hit_test(&b, 1.0).expect("gate");
    let cs = s.hit_test(&b, 1.0).expect("spinner");

    assert_ne!(cg.hit_flag, cs.hit_flag);
}

#[test]
fn the_free_spinner_goes_all_the_way_around() {
    let mut s = spinner(false);
    s.angle_speed = 5.0;
    for _ in 0..2000 {
        s.update_displacements(0.1);
        assert!(
            (0.0..=std::f32::consts::TAU + 1e-3).contains(&s.angle),
            "the angle has to wrap: {}",
            s.angle
        );
    }
}

#[test]
fn the_limited_spinner_bounces_at_its_limits() {
    let mut s = spinner(true);
    s.angle_speed = 20.0;
    for _ in 0..500 {
        s.update_displacements(0.1);
        assert!(
            s.angle >= s.angle_min - 1e-3 && s.angle <= s.angle_max + 1e-3,
            "it went past the stops: {}",
            s.angle
        );
    }
}

#[test]
fn the_spinner_ends_up_hanging_downwards() {
    // Without the gravity term it would stop in any position, and a vane left
    // stopped horizontally looks wrong and on top of that blocks the way.
    let mut s = spinner(false);
    s.angle = 2.0;
    s.angle_speed = 3.0;
    for _ in 0..20_000 {
        s.update_velocities();
        s.update_displacements(0.1);
    }

    let vertical = s.angle.sin().abs();
    assert!(
        vertical < 0.1,
        "it should end up nearly vertical, it ended at {} rad (sin={})",
        s.angle,
        vertical
    );
    assert!(
        s.angle_speed.abs() < 0.1,
        "and nearly still: {}",
        s.angle_speed
    );
}

// ---------------------------------------------------------------- kicker ---

#[test]
fn a_kicker_captures_a_ball_that_falls_inside() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut b = Ball::new(Vec3::new(5.0, 5.0, 10.0), R); // nicely sunk in
    b.vel = Vec3::new(3.0, 0.0, -2.0);

    let grabbed = k.take_ball(&mut b, 0, Vec3::Z);

    assert_eq!(grabbed, KickerHit::Captured, "it should capture it");
    assert!(b.locked, "and the ball comes to a stop");
    assert_eq!(b.vel, Vec3::ZERO);
    assert_eq!(k.captured, Some(0));
    // Centered in the hole.
    assert!((b.pos.x - k.circle.center.x).abs() < 1e-4);
}

#[test]
fn a_ball_that_passes_over_the_top_is_not_captured() {
    // It is what keeps every ball that grazes a kicker from being captured: if
    // it comes in high, it runs straight past over the edge.
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut b = Ball::new(Vec3::new(0.0, 0.0, 200.0), R);
    b.vel = Vec3::new(50.0, 0.0, 0.0);

    assert_eq!(
        k.take_ball(&mut b, 0, Vec3::Z),
        KickerHit::Passed,
        "it passes over the top"
    );
    assert!(!b.locked);
}

#[test]
fn a_kicker_with_a_ball_inside_does_not_capture_another() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut a = Ball::new(Vec3::new(0.0, 0.0, 10.0), R);
    let mut b = Ball::new(Vec3::new(0.0, 0.0, 10.0), R);

    assert_eq!(k.take_ball(&mut a, 0, Vec3::Z), KickerHit::Captured);
    assert_eq!(
        k.take_ball(&mut b, 1, Vec3::Z),
        KickerHit::Passed,
        "it already has one inside"
    );
    assert!(!b.locked);
    // And it stops detecting hits while it is busy.
    assert!(k.hit_test(&b, 1.0).is_none());
}

#[test]
fn releasing_puts_the_ball_back_in_play() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut b = Ball::new(Vec3::new(0.0, 0.0, 10.0), R);
    k.take_ball(&mut b, 0, Vec3::Z);

    k.release(&mut b, Vec3::new(0.0, -100.0, 0.0));

    assert!(!b.locked, "it moves again");
    assert!(b.vel.y < 0.0, "with the velocity it was given");
    assert_eq!(k.captured, None, "and the kicker is free again");
}

// ---------------------------------------------- what the file switches on ---

/// A bumper the table marks as having no hit event is a round post.
///
/// The flag does not merely silence the script: `BumperHitCircle::Collide`
/// (`collideex.cpp:33`) puts it in the same condition as the threshold, so the
/// coil never fires either. Reading it as "report or not" leaves a decorative
/// bumper flinging the ball back out of a lane it was meant to roll down.
#[test]
fn a_bumper_with_no_hit_event_bounces_the_ball_but_does_not_kick_it() {
    let mut dead = Bumper::new(circle(45.0, 0.5), 20.0, 1.0);
    dead.hit_event = false;
    let mut b = incoming_ball(-30.0);
    let before = b.vel.length();

    let fired = dead.collide(&mut b, &contact(), 0.0);

    assert!(!fired, "the coil should not fire");
    assert!(
        b.vel.length() < before,
        "and it should come off no faster than it arrived: {before:.1} -> {:.1}",
        b.vel.length()
    );
}

/// `Gate.Open = True` has to do three things, and setting a flag is one.
///
/// `Gate::put_Open` (`gate.cpp:736`) also switches the leaf off and gives it an
/// angular speed so it swings. Without the speed the gate is drawn shut for as
/// long as the script holds it open, and without the leaf going quiet it still
/// stops the ball.
#[test]
fn opening_a_gate_switches_the_leaf_off_and_starts_it_swinging() {
    let mut g = gate(false);
    assert!(g.enabled, "it starts collidable");

    g.set_open(true);

    assert!(g.open);
    assert!(!g.enabled, "an open gate does not collide");
    assert!(g.angle_speed > 0.0, "and it swings up");
    assert!(g.forced_move, "under the script's control, not a ball's");

    // Left to itself it reaches the stop and stays there, because gravity is
    // switched off while it is held open.
    for _ in 0..2000 {
        g.update_velocities();
        g.update_displacements(1.0);
    }
    assert!(
        (g.angle - g.angle_max).abs() < 1e-3,
        "it should be standing at its open limit, it is at {}",
        g.angle
    );
}

/// And closing it puts the leaf back to what the **file** said.
///
/// Not to whatever a script last wrote through `Collidable`: `put_Collidable`
/// deliberately leaves `m_d.m_collidable` alone once the player is running, so
/// `Open = False` restores the file's value (`gate.cpp:753`).
#[test]
fn closing_a_gate_puts_the_leaf_back_to_what_the_file_declared() {
    let mut g = gate(false);
    g.collidable = false; // a file that ships the gate non-collidable
    g.enabled = false;

    g.set_open(true);
    // Let it get off the stop first: `put_Open(false)` only kicks the leaf
    // downwards `if (m_angle > m_angleMin)` (`gate.cpp:757`), so a gate opened
    // and closed in the same breath has nowhere to swing back from.
    for _ in 0..200 {
        g.update_velocities();
        g.update_displacements(1.0);
    }
    assert!(g.angle > g.angle_min, "it is off its stop");

    g.set_open(false);

    assert!(!g.open);
    assert!(
        !g.enabled,
        "the file said it does not collide, and it does not"
    );
    assert!(g.angle_speed < 0.0, "it swings back down");
}

/// `OpenAngle` and `CloseAngle` are clamped against the file's limits.
///
/// Against the file's and not against the live pair (`gate.cpp:150`, `:171`).
/// Clamping against the live pair would make the limits a ratchet: every write
/// would narrow what the next one is allowed to ask for, and a gate a table
/// works on a timer would close on itself.
#[test]
fn a_gates_angles_are_clamped_against_the_limits_the_file_declared() {
    let mut g = gate(false);
    let max = g.angle_max;

    g.set_open_angle(10.0); // far past the limit
    assert!(
        (g.angle_max - max).abs() < 1e-6,
        "clamped to the file's maximum"
    );

    g.set_open_angle(max * 0.5);
    assert!(
        (g.angle_max - max * 0.5).abs() < 1e-6,
        "and narrowed on request"
    );

    // The file's pair is untouched, so it can be widened again.
    g.set_open_angle(max);
    assert!((g.angle_max - max).abs() < 1e-6, "and widened again");
}

/// `Move` takes the gate out of the physics for as long as it runs.
#[test]
fn moving_a_gate_turns_its_collision_and_its_natural_swing_off() {
    let mut g = gate(false);

    let dir = g.move_toward(1, 90.0, 0.0);

    assert_eq!(dir, 1);
    assert!(!g.enabled, "a moved gate does not collide");
    assert!(g.open, "and gravity does not pull it back");
    assert!(g.angle_speed > 0.0);
}

#[test]
fn fall_through_ball_lands_on_the_subway_floor() {
    use vpw_physics::PhysicsProfile::{V10_8, V10_9};

    for profile in [V10_8, V10_9] {
        let mut hole = Kicker::new(circle(30.0, 0.3), 0.7, true).with_fall_through(true);
        let mut ball = Ball::new(Vec3::Z * R, R);
        assert_eq!(
            hole.take_ball(&mut ball, 0, Vec3::Z),
            KickerHit::FellThrough
        );
        let floor = |height| {
            Shape::Plane(HitPlane {
                normal: Vec3::Z,
                d: height,
                material: Material::default(),
            })
        };
        let mut engine =
            Engine::with_profile(vec![floor(0.0), floor(-70.0)], -Vec3::Z * 1.7, profile);
        engine.add_ball(ball);
        for _ in 0..300 {
            engine.step();
            assert!(engine.balls[0].pos.z < -R, "{profile:?}");
        }
        let resting_height = -70.0 + R;
        assert!((engine.balls[0].pos.z - resting_height).abs() < 0.1);
    }
}

/// A fall-through kicker is a hole, not a saucer.
///
/// `kicker.cpp:1148` reads `FATH` as `lockedInKicker = !fallThrough`, and
/// `:1177` drops the ball to `zlow - radius - 5`. Holding it instead parks the
/// ball in plain sight for ever, and the ROM waiting for its drain switch to
/// open never serves the next one.
#[test]
fn a_fall_through_kicker_drops_the_ball_below_the_playfield() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false).with_fall_through(true);
    let mut b = Ball::new(Vec3::new(5.0, 5.0, 10.0), R);
    b.vel = Vec3::new(3.0, 0.0, -2.0);

    let outcome = k.take_ball(&mut b, 0, Vec3::Z);

    assert_eq!(outcome, KickerHit::FellThrough);
    assert!(!b.locked, "it is not held");
    assert_eq!(k.captured, None, "and the hole is not holding anything");
    assert!(
        b.pos.z < k.circle.z_low,
        "it is under the playfield, it is at z {}",
        b.pos.z
    );
    assert_eq!(b.vel, Vec3::ZERO);
    // And it is out of the hole's volume, so it raises no `Unhit` later.
    assert!(!k.contains(&b));
}

/// A saucer is a switch: it closes when the ball arrives and opens when the
/// ball has gone.
///
/// `kicker.cpp:1189` is the only place in the whole original where something
/// that is not a trigger fires `Unhit`. A ROM whose saucer is wired
/// `swNN_Hit` / `swNN_UnHit` and never sees the second one keeps the switch
/// closed for ever and re-energises the eject coil at an empty hole.
#[test]
fn a_kicker_reports_the_ball_leaving_but_not_before_it_has_left() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut b = Ball::new(Vec3::new(0.0, 0.0, 10.0), R);
    assert_eq!(k.take_ball(&mut b, 0, Vec3::Z), KickerHit::Captured);

    assert!(
        !k.check_exit(0, &b),
        "sitting in the hole is not leaving it"
    );

    k.release(&mut b, Vec3::new(0.0, -100.0, 0.0));
    assert!(
        !k.check_exit(0, &b),
        "nor is the instant the coil fires: the ball is still in the hole"
    );

    b.pos.y = -200.0; // well clear of it
    assert!(k.check_exit(0, &b), "now it has gone");
    assert!(!k.check_exit(0, &b), "and it only says so once");
}

/// A kicker that does not take the ball steers it **down into** the hole
/// rather than throwing it back out.
///
/// `DoChangeBallVelocity` (`kicker.cpp:1042`) finds the nearest vertex of the
/// kicker's hit mesh and applies that vertex's normal with no elasticity at
/// all. The port used to reflect the ball off the **circle's** normal instead,
/// which points outwards in the plane and carries the material's elasticity —
/// a hole built out of that is a post. This test puts the two side by side,
/// because the difference between them is the whole bug.
///
/// It went unnoticed only because gravity was 1.82 times too weak: the ball
/// never arrived fast enough to escape even a flat disc. At the right
/// acceleration a saucer re-served the same shot for ever.
#[test]
fn a_ball_arriving_over_a_kicker_is_steered_into_it_and_not_thrown_back() {
    // A patch of bowl standing in for the mesh: one vertex on the near rim
    // whose normal tilts inwards and upwards, which is what `kickerHitMesh`
    // carries all the way round (`{ -0.736, -0.408, -0.071, 0.389, 0.298,
    // 0.872 }` and its 215 siblings — every position is met by a normal
    // pointing back towards the middle).
    let rim_normal = Vec3::new(-0.5, 0.0, 0.866).normalize();
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false)
        .with_hit_mesh(vec![(Vec3::new(25.0, 0.0, 0.0), rim_normal)]);

    // Arriving across the rim, heading for the middle, riding too high to be
    // taken on this pass.
    let approach = Vec3::new(-30.0, 0.0, 0.0);
    let mut b = Ball::new(Vec3::new(20.0, 0.0, 200.0), R);
    b.vel = approach;

    // The circle's own normal points outwards, against the ball: that is the
    // one the old path bounced off.
    let outwards = Vec3::X;
    assert_eq!(k.take_ball(&mut b, 0, outwards), KickerHit::Passed);

    assert!(
        b.vel.x < 0.0,
        "it should still be heading into the hole, not back out: {}",
        b.vel.x
    );
    assert!(
        b.vel.x > approach.x,
        "the rim takes speed out of it: {} -> {}",
        approach.x,
        b.vel.x
    );
    assert!(
        b.vel.z < 0.0,
        "and the bowl's normal carries it downwards, into the hole: {}",
        b.vel.z
    );

    // What a wall would have done to the very same ball, for contrast.
    let mut wall = Ball::new(Vec3::new(20.0, 0.0, 200.0), R);
    wall.vel = approach;
    wall.collide_3d_wall(outwards, &circle(30.0, 0.3).material, &contact(), 0.0);
    assert!(
        wall.vel.x > 0.0,
        "the old path threw it straight back out, which is what this is not: {}",
        wall.vel.x
    );
}

/// A legacy kicker has no bowl, and then nothing happens to the ball at all.
///
/// The original builds the mesh only for a modern kicker (`kicker.cpp:171`) and
/// falls out of `DoChangeBallVelocity` on `idx == ~0u`. It never needs it: a
/// legacy kicker grabs whatever touches it, so the case this exists for cannot
/// come up.
#[test]
fn a_kicker_with_no_bowl_leaves_the_ball_exactly_as_it_was() {
    let mut k = Kicker::new(circle(30.0, 0.3), 0.7, false);
    let mut b = Ball::new(Vec3::new(20.0, 0.0, 200.0), R);
    b.vel = Vec3::new(30.0, 0.0, 0.0);

    assert_eq!(k.take_ball(&mut b, 0, Vec3::X), KickerHit::Passed);

    assert_eq!(b.vel, Vec3::new(30.0, 0.0, 0.0));
}

/// A ball standing on a kicker is taken, even though it never crossed the rim.
///
/// This is `collide.cpp:277-287` — "ball inside and no hit set" — and it is not
/// a corner case. A table serves a ball by putting it down in a saucer, and a
/// ball that drifts a few units off the middle of a hole and rolls back never
/// crosses the rim inbound at all: the port's swept test throws away a receding
/// ball, so nothing fires and the hole quietly does nothing.
///
/// It stayed hidden while gravity was too weak. At 1/1.82 of its weight a ball
/// dropped on a saucer coasted far enough off-centre to leave the circle and
/// come back in, tripping the swept test on the way; at the right acceleration
/// it turns round inside the hole and the rim is never crossed.
#[test]
fn a_ball_standing_on_a_kicker_is_taken_without_ever_crossing_the_rim() {
    let mut kicker = Kicker::new(circle(30.0, 0.3), 0.7, true);
    kicker.circle.center = Vec2::ZERO;
    let mut engine = Engine::new(vec![Shape::Kicker(kicker)], Vec3::new(0.0, 0.0, -1.8));
    engine.report_hits(0, true);

    // Put down dead centre and at rest, which is what `CreateBall` does and
    // what a ball that has just stopped rolling looks like.
    let ball = engine.add_ball(Ball::new(Vec3::new(0.0, 0.0, 25.0), R));
    assert_eq!(ball, 0);

    engine.step();

    let held = matches!(engine.shapes().first(), Some(Shape::Kicker(k)) if k.captured == Some(0));
    assert!(held, "the hole should have taken it");
    assert!(engine.balls[0].locked, "and the ball is held");

    let events: Vec<_> = engine.take_events().collect();
    assert!(
        events.iter().any(|e| matches!(
            e,
            Event::Hit {
                shape: 0,
                ball: 0,
                ..
            }
        )),
        "and the table is told, or the ROM never sees its switch close: {events:?}"
    );
}

/// And it is told once, not once per millisecond.
///
/// The ball sits in the hole for as long as the table leaves it there, and a
/// switch that pulses a thousand times a second is not a switch.
#[test]
fn a_ball_sitting_in_a_kicker_reports_arriving_only_once() {
    let mut kicker = Kicker::new(circle(30.0, 0.3), 0.7, true);
    kicker.circle.center = Vec2::ZERO;
    let mut engine = Engine::new(vec![Shape::Kicker(kicker)], Vec3::new(0.0, 0.0, -1.8));
    engine.report_hits(0, true);
    engine.add_ball(Ball::new(Vec3::new(0.0, 0.0, 25.0), R));

    let mut hits = 0;
    for _ in 0..200 {
        engine.step();
        hits += engine
            .take_events()
            .filter(|e| matches!(e, Event::Hit { .. }))
            .count();
    }
    assert_eq!(hits, 1, "one arrival, however long it sits there");
}
