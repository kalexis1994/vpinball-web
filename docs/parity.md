# Translation parity ledger

Regenerate with `python tools/parity.py` from the project root.
The scan checks selected C and C++ function names against all Rust text
under `crates/`, including comments, tests and examples. Renamed functions
can be missed and unrelated substrings can match. Review both implementations
and run behavioral tests before drawing conclusions about fidelity.

- vpinball `ccd2a43ac65f409d777fcd34e94ba3f7e902dec4`
- pinmame `a979b50bba88f04df97d0d314cb398347d61080a`

| | |
|---|---|
| function names scanned | 398 |
| textual matches | 220 (55%) |
| no textual match | 178 |

## PhysicsEngine.cpp — 6/37

Names without a textual match

- [ ] `PhysicsEngine::ResolvePhysicProfile` (PhysicsEngine.cpp:73)
- [ ] `PhysicsEngine::ReleaseVHO` (PhysicsEngine.cpp:96)
- [ ] `PhysicsEngine::AddStaticColliders` (PhysicsEngine.cpp:169)
- [ ] `PhysicsEngine::ReleaseStaticColliders` (PhysicsEngine.cpp:180)
- [ ] `PhysicsEngine::RegisterHitObject` (PhysicsEngine.cpp:191)
- [ ] `PhysicsEngine::UnregisterHitObject` (PhysicsEngine.cpp:201)
- [ ] `PhysicsEngine::FlushStaticQuadTree` (PhysicsEngine.cpp:211)
- [ ] `PhysicsEngine::AddCollider` (PhysicsEngine.cpp:220)
- [ ] `PhysicsEngine::RemoveCollider` (PhysicsEngine.cpp:234)
- [ ] `PhysicsEngine::CollectColliders` (PhysicsEngine.cpp:245)
- [ ] `PhysicsEngine::AddCabinetBoundingHitShapes` (PhysicsEngine.cpp:258)
- [ ] `PhysicsEngine::RecordContact` (PhysicsEngine.cpp:326)
- [ ] `PhysicsEngine::GetUIQuadTree` (PhysicsEngine.cpp:339)
- [ ] `PhysicsEngine::GetUIHitObjects` (PhysicsEngine.cpp:346)
- [ ] `PhysicsEngine::RayCast` (PhysicsEngine.cpp:348)
- [ ] `PhysicsEngine::ResetPerFrameStats` (PhysicsEngine.cpp:374)
- [ ] `PhysicsEngine::OnFinishFrame` (PhysicsEngine.cpp:395)
- [ ] `PhysicsEngine::StartPhysics` (PhysicsEngine.cpp:400)
- [ ] `PhysicsEngine::SkipTime` (PhysicsEngine.cpp:421)
- [ ] `PhysicsEngine::GetPerfInfo` (PhysicsEngine.cpp:914)
- [ ] `PhysicsEngine::OnBallWallHit` (PhysicsEngine.cpp:955)
- [ ] `PhysicsEngine::GetCabinetAcceleration` (PhysicsEngine.cpp:961)
- [ ] `PhysicsEngine::GetFrameAcceleration` (PhysicsEngine.cpp:963)
- [ ] `PhysicsEngine::GetBallControl` (PhysicsEngine.cpp:970)
- [ ] `PhysicsEngine::GetPlungerHandler` (PhysicsEngine.cpp:972)
- [ ] `PhysicsEngine::GetLaunchBallAction` (PhysicsEngine.cpp:974)
- [ ] `PhysicsEngine::PlayBallBallRumble` (PhysicsEngine.cpp:976)
- [ ] `PhysicsEngine::PlaySlingshotRumble` (PhysicsEngine.cpp:982)
- [ ] `PhysicsEngine::PlayFlipperContactRumble` (PhysicsEngine.cpp:988)
- [ ] `PhysicsEngine::PlayPlungerRumble` (PhysicsEngine.cpp:994)
- [ ] `PhysicsEngine::PlayPlungerLaunchRumble` (PhysicsEngine.cpp:1000)

## bumper.cpp — 6/8

Names without a textual match

- [ ] `Bumper::UpdateSkirt` (bumper.cpp:378)
- [ ] `Bumper::PlayHit` (bumper.cpp:1033)

## collide.cpp — 18/20

Names without a textual match

- [ ] `MoverObject::SetPhysics` (collide.cpp:20)
- [ ] `HitObject::SetPhysics` (collide.cpp:26)

## collideex.cpp — 30/42

Names without a textual match

- [ ] `HitGate::GetLaminaShape` (collideex.cpp:131)
- [ ] `SwingLamina::IsInsideZone` (collideex.cpp:232)
- [ ] `SwingLamina::UpdateZone` (collideex.cpp:243)
- [ ] `SwingLamina::EvalContact` (collideex.cpp:265)
- [ ] `SwingLamina::SolveContact` (collideex.cpp:283)
- [ ] `SwingLamina::SweepsBall` (collideex.cpp:417)
- [ ] `SwingLamina::HitTestContact` (collideex.cpp:450)
- [ ] `GateMoverObject::ClampAppliedAngle` (collideex.cpp:511)
- [ ] `GateMoverObject::UpdateZoneExtents` (collideex.cpp:521)
- [ ] `GateMoverObject::IsInCrossingRegion` (collideex.cpp:523)
- [ ] `GateMoverObject::PushDirection` (collideex.cpp:532)
- [ ] `GateMoverObject::TrackAxisCrossings` (collideex.cpp:545)

## core.c — 13/82

Names without a textual match

- [ ] `OnStateChange` (core.c:73)
- [ ] `vp_getSolMask64` (core.c:74)
- [ ] `vp_getDip` (core.c:75)
- [ ] `vp_setDIP` (core.c:76)
- [ ] `saturatedByte` (core.c:117)
- [ ] `drawChar` (core.c:127)
- [ ] `core_initDisplaySize` (core.c:128)
- [ ] `TRAFO_AA` (core.c:260)
- [ ] `core_dmd_has_16_shades` (core.c:1006)
- [ ] `core_dmd_render_internal` (core.c:1012)
- [ ] `core_dmd_send_libpinmame` (core.c:1066)
- [ ] `core_dmd_send_vpm` (core.c:1088)
- [ ] `core_dmd_send_dmddevice` (core.c:1192)
- [ ] `core_dmd_capture_frame` (core.c:1224)
- [ ] `core_dmd_video_update` (core.c:1341)
- [ ] `core_seg_send_dmddevice` (core.c:1674)
- [ ] `core_seg_render_dmd` (core.c:1686)
- [ ] `core_display_video_update` (core.c:1737)
- [ ] `updateDisplay` (core.c:1751)
- [ ] `core_textOut` (core.c:2045)
- [ ] `core_setLamp` (core.c:2242)
- [ ] `core_setLampBlank` (core.c:2249)
- [ ] `core_setSw` (core.c:2288)
- [ ] `core_updInvSw` (core.c:2310)
- [ ] `core_setHostSw` (core.c:2354)
- [ ] `swlog_readEvent` (core.c:2373)
- [ ] `swlog_readNext` (core.c:2382)
- [ ] `swlog_tick` (core.c:2390)
- [ ] `swlog_start` (core.c:2418)
- [ ] `swlog_stop` (core.c:2458)
- [ ] `core_inputlog_open` (core.c:2472)
- [ ] `core_inputlog_close` (core.c:2495)
- [ ] `core_getPulsedSol` (core.c:2574)
- [ ] `core_getFlipSolBits` (core.c:2589)
- [ ] `core_getAllSol` (core.c:2600)
- [ ] `core_getAllSolHigh` (core.c:2648)
- [ ] `core_getAllPhysicSols` (core.c:2661)
- [ ] `core_getDip` (core.c:2727)
- [ ] `core_publish_pwm_outputs` (core.c:2813)
- [ ] `core_findSize` (core.c:3099)
- [ ] `core_nvram` (core.c:3169)
- [ ] `core_update_pwm_output_nop` (core.c:3228)
- [ ] `core_update_pwm_output_pulse` (core.c:3233)
- [ ] `core_update_pwm_output_custom` (core.c:3239)
- [ ] `core_update_pwm_output_sol_2_state` (core.c:3250)
- [ ] `cube` (core.c:3283)
- [ ] `core_update_pwm_output_led` (core.c:3418)
- [ ] `core_set_pwm_output_bulb` (core.c:3681)
- [ ] `core_set_pwm_output_led_vfd` (core.c:3697)
- [ ] `core_set_pwm_output_driver_value` (core.c:3714)
- [ ] `core_is_pwm_output_driver_value` (core.c:3721)
- [ ] `core_set_pwm_output_types` (core.c:3726)
- [ ] `core_get_pwm_output_type` (core.c:3732)
- [ ] `core_replace_lost_pwm_flips` (core.c:3744)
- [ ] `core_integrate_pwm_outputs` (core.c:3786)
- [ ] `core_dmd_publish` (core.c:3787)
- [ ] `core_sync_pwm_binary_outputs` (core.c:3788)
- [ ] `core_want_pwm_outputs` (core.c:3801)
- [ ] `core_update_pwm_outputs` (core.c:3812)
- [ ] `core_pwm_output_is_on` (core.c:3848)
- [ ] `core_get_pwm_output` (core.c:3857)
- [ ] `core_flip_pwm_output` (core.c:3922)
- [ ] `core_write_pwm_output` (core.c:3932)
- [ ] `core_write_pwm_output_8b` (core.c:3945)
- [ ] `core_write_masked_pwm_output_8b` (core.c:3958)
- [ ] `core_write_pwm_output_lamp_matrix` (core.c:3972)
- [ ] `core_sound_throttle_adj` (core.c:4608)
- [ ] `core_get_dmd_data` (core.c:4656)
- [ ] `machine_add_timer` (core.c:4673)

## flipper.cpp — 9/11

Names without a textual match

- [ ] `Flipper::UpdatePhysicsSettings` (flipper.cpp:212)
- [ ] `Flipper::GetVertices` (flipper.cpp:301)

## gate.cpp — 9/13

Names without a textual match

- [ ] `Gate::SetGateType` (gate.cpp:34)
- [ ] `Gate::GetOpenAngle` (gate.cpp:149)
- [ ] `Gate::GetCloseAngle` (gate.cpp:174)
- [ ] `Gate::AddBracketColliders` (gate.cpp:321)

## hitball.cpp — 15/17

Names without a textual match

- [ ] `HitBall::GetOldPosition` (hitball.cpp:38)
- [ ] `HitBall::ApplyRotationalFriction` (hitball.cpp:445)

## hitflipper.cpp — 11/24

Names without a textual match

- [ ] `FlipperMoverObject::UpdateInertia` (hitflipper.cpp:86)
- [ ] `FlipperMoverObject::ComputeInertiaShape` (hitflipper.cpp:108)
- [ ] `HitFlipper::UpdatePhysicsFromFlipper` (hitflipper.cpp:175)
- [ ] `ClampDegrees` (hitflipper.cpp:187)
- [ ] `FlipperMoverObject::SetStartAngle` (hitflipper.cpp:299)
- [ ] `FlipperMoverObject::SetEndAngle` (hitflipper.cpp:311)
- [ ] `FlipperMoverObject::GetReturnRatio` (hitflipper.cpp:323)
- [ ] `FlipperMoverObject::GetStrength` (hitflipper.cpp:328)
- [ ] `FlipperMoverObject::SetMass` (hitflipper.cpp:341)
- [ ] `FlipperMoverObject::SetSolenoidState` (hitflipper.cpp:488)
- [ ] `FlipperMoverObject::GetStrokeRatio` (hitflipper.cpp:497)
- [ ] `FlipperMoverObject::GetHitTime` (hitflipper.cpp:530)
- [ ] `HitFlipper::HitTestFlipperEnd` (hitflipper.cpp:595)

## hitplunger.cpp — 8/11

Names without a textual match

- [ ] `PlungerMoverObject::SetObjects` (hitplunger.cpp:94)
- [ ] `HitPlunger::PlayContactRumble` (hitplunger.cpp:746)
- [ ] `HitPlunger::OnBallWallHit` (hitplunger.cpp:762)

## hittarget.cpp — 9/12

Names without a textual match

- [ ] `HitTarget::SetMeshType` (hittarget.cpp:40)
- [ ] `HitTarget::TransformVertices` (hittarget.cpp:431)
- [ ] `HitTarget::GetEditorWireframe` (hittarget.cpp:452)

## kicker.cpp — 18/19

Names without a textual match

- [ ] `Kicker::ForgetBall` (kicker.cpp:617)

## quadtree.cpp — 8/17

Names without a textual match

- [ ] `HitQuadtree::Finalize` (quadtree.cpp:185)
- [ ] `HitQuadtree::AllocFourNodes` (quadtree.cpp:201)
- [ ] `HitQuadtree::InitSseArrays` (quadtree.cpp:219)
- [ ] `HitQuadtreeNode::CreateNextLevel` (quadtree.cpp:266)
- [ ] `HitQuadtreeNode::HitTestXRay` (quadtree.cpp:672)
- [ ] `HitQuadtreeNode::DumpTree` (quadtree.cpp:715)
- [ ] `HitQuadtree::HitTestXRay` (quadtree.cpp:741)
- [ ] `EmbreeBoundsFuncBalls` (quadtree.cpp:746)
- [ ] `EmbreeCollideBalls` (quadtree.cpp:764)

## ramp.cpp — 13/21

Names without a textual match

- [ ] `Ramp::AssignHeightToControlPoint` (ramp.cpp:169)
- [ ] `Ramp::AddJoint` (ramp.cpp:655)
- [ ] `Ramp::AddJoint2D` (ramp.cpp:660)
- [ ] `Ramp::AddWallLineSeg` (ramp.cpp:668)
- [ ] `Ramp::AddWallQuad` (ramp.cpp:700)
- [ ] `Ramp::IsHabitrail` (ramp.cpp:950)
- [ ] `Ramp::PrepareHabitrail` (ramp.cpp:1138)
- [ ] `Ramp::GenerateVertexBuffer` (ramp.cpp:2225)

## rubber.cpp — 14/17

Names without a textual match

- [ ] `Rubber::GetEditorWireframe` (rubber.cpp:113)
- [ ] `Rubber::GetEditorOutline` (rubber.cpp:334)
- [ ] `Rubber::GetCentralCurve` (rubber.cpp:349)

## s11.c — 2/6

Names without a textual match

- [ ] `s11_irqline` (s11.c:101)
- [ ] `s11_piaMainIrq` (s11.c:121)
- [ ] `s11_sw2m` (s11.c:821)
- [ ] `s11_m2sw` (s11.c:824)

## spinner.cpp — 6/11

Names without a textual match

- [ ] `Spinner::GetAngleMax` (spinner.cpp:32)
- [ ] `Spinner::SetAngleMax` (spinner.cpp:34)
- [ ] `Spinner::GetAngleMin` (spinner.cpp:59)
- [ ] `Spinner::SetAngleMin` (spinner.cpp:61)
- [ ] `Spinner::UpdatePlate` (spinner.cpp:411)

## surface.cpp — 11/12

Names without a textual match

- [ ] `Surface::PlaySlingshotHit` (surface.cpp:1509)

## trigger.cpp — 14/18

Names without a textual match

- [ ] `Trigger::SetupMeshData` (trigger.cpp:35)
- [ ] `Trigger::GetWireOutline` (trigger.cpp:51)
- [ ] `Trigger::InitShape` (trigger.cpp:72)
- [ ] `Trigger::UpdateMesh` (trigger.cpp:251)
