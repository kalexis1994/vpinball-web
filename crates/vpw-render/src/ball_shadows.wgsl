// VPX BallShadows.fxh. Project each sphere onto the finite light-to-surface
// segment. An emitter below the ball fades out its own shadow.
fn ball_visibility(light: vec4<f32>, world: vec3<f32>) -> f32 {
    if (light.w <= 0.0) { return 1.0; }
    let ray = world - light.xyz;
    let length_sq = max(dot(ray, ray), 0.000001);
    var visibility = 1.0;
    for (var i = 0u; i < 8u; i++) {
        let ball = frame.balls[i];
        if (ball.w <= 0.0) { break; }
        let delta = ball.xyz - light.xyz;
        let t = dot(delta, ray) / length_sq;
        if (t > 0.0 && t < 1.0) {
            let distance_to_ray = length(delta - t * ray);
            let penumbra = max(light.w * (1.0 - t), 0.0001);
            let fade = saturate(dot(delta.xy, delta.xy) / (ball.w * ball.w));
            let coverage = 1.0 - smoothstep(ball.w - penumbra, ball.w + penumbra, distance_to_ray);
            visibility *= 1.0 - 0.9 * fade * coverage;
        }
    }
    return visibility;
}
