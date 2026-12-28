// Depth is read from one sample on MSAA targets to avoid a full depth resolve.
// The inverse matrix also handles the cabinet's orthographic projection.
fn unproject(pixel: vec2<i32>, depth: f32) -> vec3<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) * post.texel.xy;
    let clip = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), depth, 1.0);
    let world = post.inverse_view_projection * clip;
    return world.xyz / max(world.w, 0.000001);
}

fn surface_tangent(p: vec2<i32>, step_px: vec2<i32>, center: vec3<f32>, bounds: vec2<i32>) -> vec3<f32> {
    let lo = max(p - step_px, vec2<i32>(0));
    let hi = min(p + step_px, bounds);
    let a = center - unproject(lo, textureLoad(scene_depth, lo, 0));
    let b = unproject(hi, textureLoad(scene_depth, hi, 0)) - center;
    // Follow the nearer side so a silhouette does not tilt the whole plane.
    return select(b, a, dot(a, a) < dot(b, b));
}

// VPX fs_pp_ssao uses eight samples, a 3..15 VPU radius and a 200 VPU
// falloff. A fixed pattern and a local tangent plane avoid temporal history
// and its extra render targets on mobile GPUs.
fn ambient_visibility(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(scene_depth));
    let bounds = size - vec2<i32>(1);
    let p = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), bounds);
    let depth = textureLoad(scene_depth, p, 0);
    if (depth >= 1.0) { return 1.0; }
    let center = unproject(p, depth);
    let dx = surface_tangent(p, vec2<i32>(1, 0), center, bounds);
    let dy = surface_tangent(p, vec2<i32>(0, 1), center, bounds);
    let normal = cross(dx, dy);
    let inv_len = inverseSqrt(max(dot(normal, normal), 0.000001));
    let pixel_width = max(0.1, length(unproject(p + vec2<i32>(1, 0), depth) - center));
    let offsets = array<vec2<f32>,8>(
        vec2<f32>(4,0), vec2<f32>(-4,0), vec2<f32>(0,4), vec2<f32>(0,-4),
        vec2<f32>(10,10), vec2<f32>(-10,-10), vec2<f32>(10,-10), vec2<f32>(-10,10)
    );
    var occlusion = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let offset = offsets[i] / min(4.0, pixel_width);
        let q = clamp(p + vec2<i32>(round(offset)), vec2<i32>(0), bounds);
        let z = textureLoad(scene_depth, q, 0);
        if (z < depth) {
            let delta = unproject(q, z) - center;
            let separation = abs(dot(delta, normal)) * inv_len;
            let distance = length(delta);
            let weight = smoothstep(0.5, max(1.0, 0.65 * distance), separation);
            occlusion += weight * (1.0 - smoothstep(0.5, 200.0, distance));
        }
    }
    return saturate(1.0 - occlusion * (0.5 / 8.0) * post.texel.z);
}
