// Visual Pinball's FBShader.fxh maps HDR scene values to SDR.
// The target already encodes linear output as sRGB. Only Filmic returns
// display-encoded values in the original, so undo its transfer function.
fn filmic(color: vec3<f32>) -> vec3<f32> {
    let x = max(min(color, vec3<f32>(1000.0)) - 0.004, vec3<f32>(0.0));
    let encoded = x * (6.2 * x + 0.5) / (x * (6.2 * x + 1.7) + 0.06);
    return select(encoded / 12.92, pow((encoded + 0.055) / 1.055, vec3<f32>(2.4)),
                  encoded > vec3<f32>(0.04045));
}

fn pbr_neutral(color: vec3<f32>) -> vec3<f32> {
    let x = min(color.r, min(color.g, color.b));
    let adjusted = color - select(0.04, x - 6.25 * x * x, x < 0.08);
    let peak = max(adjusted.r, max(adjusted.g, adjusted.b));
    if (peak < 0.76) {
        return adjusted;
    }
    let compressed = 1.0 - 0.0576 / (peak - 0.52);
    return mix(vec3<f32>(compressed), adjusted * (compressed / peak),
               1.0 / (1.0 + 0.15 * (peak - compressed)));
}

fn agx(color: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.54481475, 0.14041695, 0.08881042),
        vec3<f32>(0.37378740, 0.75413755, 0.17887176),
        vec3<f32>(0.08139786, 0.10544550, 0.73231782));
    let outset = mat3x3<f32>(
        vec3<f32>(1.96488741, -0.29931336, -0.16435274),
        vec3<f32>(-0.85598850, 1.32639796, -0.23818397),
        vec3<f32>(-0.10889892, -0.02708460, 1.40253671));
    // PrecompAgXTonemap for 18% middle gray, contrast 1.25 and white 16.29.
    let x = inset * max(color, vec3<f32>(0.0));
    let t = pow(x, vec3<f32>(1.25));
    let toe = t / (t + 0.53411156);
    let delta = x - 0.18;
    let shoulder = 0.18 + 1.025 * delta * (1.0 + delta / 324.415125) / (1.0 + 1.25 * delta);
    let mapped = select(toe, shoulder, x >= vec3<f32>(0.18));
    return outset * min(mapped, vec3<f32>(1.0));
}

fn map_scene(color: vec3<f32>, mapper: u32) -> vec3<f32> {
    switch mapper {
        case 1u: { return agx(color); }
        case 2u: { return filmic(color); }
        case 3u: { return pbr_neutral(color); }
        default: { return tone_map(color); }
    }
}
