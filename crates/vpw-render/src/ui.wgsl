struct Out {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) half_size: vec2f,
    @location(2) colour: vec4f,
    @location(3) uv: vec2f,
    @location(4) material: vec4f,
    @location(5) @interpolate(flat) border: vec4f,
}

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

@vertex fn vertex(@builtin(vertex_index) index: u32,
    @location(0) bounds: vec4f, @location(1) colour: vec4f,
    @location(2) glyph_or_border: vec4f, @location(3) shape: vec4f, @location(4) geometry: vec4f) -> Out {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    var xy = bounds.xy + corner * bounds.zw + vec2f((0.5-corner.y)*geometry.x,0.);
    var result: Out;
    result.local = (corner - 0.5) * shape.xy;
    if geometry.w > 0. {
        // Leave room for partial coverage outside a fractional pixel boundary.
        let padding = corner * 2. - 1.;
        xy += padding * bounds.zw / max(shape.xy, vec2f(0.001));
        result.local += padding;
        result.border = glyph_or_border;
    } else {
        result.uv = glyph_or_border.xy + corner * glyph_or_border.zw;
    }
    result.position = vec4f(xy * vec2f(2.,-2.) + vec2f(-1.,1.), 0., 1.);
    result.half_size = shape.xy * 0.5;
    result.colour = colour;
    result.material = vec4f(shape.zw,geometry.yz);
    return result;
}


fn chrome(t: f32) -> vec3f {
    let top = mix(vec3f(0.99,1.,1.),vec3f(0.08,0.35,0.62),smoothstep(0.25,0.4,t));
    let light = mix(top,vec3f(1.,0.99,0.78),smoothstep(0.4,0.49,t));
    let lower = mix(vec3f(0.028,0.003,0.08),vec3f(0.92,0.08,0.45),smoothstep(0.49,0.62,t));
    let reflected = mix(lower,vec3f(1.,0.94,0.76),smoothstep(0.60,0.73,t));
    return mix(light,reflected,smoothstep(0.485,0.509,t));
}

// Cabinet side art. Keep motifs on the right so the title always sits on ink.
fn cover(uv: vec2f, size: vec2f, ink: vec3f, style: i32) -> vec3f {
    let p=(uv-vec2f(0.825,0.5))*size;
    let scale=max(48.,min(size.y,size.x*0.45));
    let v=p/scale;
    let base=vec3f(0.004,0.006,0.026);
    let light=vec3f(1.,0.61,0.27);
    var c=base+ink*(0.08+0.56*uv.x*uv.x);
    let angle=v.x*0.49+v.y*0.88;

    if style==8 {
        let radius=length(vec2f(v.x*0.80,angle));
        let rings=1.-smoothstep(0.13,0.18,abs(fract(radius*10.)-0.5));
        c=mix(c,base,0.64);
        c+=ink*(rings*0.92+0.28)*smoothstep(0.15,0.4,radius);
        c+=light*(1.-smoothstep(0.005,0.016,abs(radius-0.55)));
    } else if style==9 {
        let edge=max(abs(v.x+v.y*0.19)*0.86-v.y*0.5,v.y);
        let layer=fract(edge*7.);
        c=mix(base,ink,0.78*(1.-smoothstep(0.02,0.9,layer)));
        c+=mix(ink,light,0.7)*(1.-smoothstep(0.03,0.1,abs(layer-0.16)));
    } else {
        let distance=length(vec2f(max(0.,v.x*0.88-v.y*0.49),angle));
        c=spectrum(base+ink*0.17,distance-0.34,0.19,0.72/scale);
    }
    let dot_grid=1.-smoothstep(0.10,0.29,length(fract(p/5.)-0.5));
    c*=1.-0.23*dot_grid;
    let fade=smoothstep(0.39,0.83,uv.x);
    return mix(base+ink*(0.04+0.09*uv.y),c,fade*fade);
}

// Airbrushed steel with two reflected light strips and a dark horizon.
fn steel(p: vec2f) -> vec3f {
    let z=sqrt(max(0.,1.-dot(p,p)));
    let r=reflect(vec3f(0.,0.,-1.),vec3f(p,z));
    let sky=mix(vec3f(0.025,0.065,0.15),vec3f(0.85,0.96,1.),smoothstep(-1.,0.06,r.y));
    let floor_color=mix(vec3f(0.01,0.008,0.028),vec3f(0.46,0.16,0.32),smoothstep(0.09,0.93,r.y));
    let shine=pow(max(0.,dot(r,normalize(vec3f(-0.62,-0.69,0.35)))),16.);
    let strip=(1.-smoothstep(0.025,0.12,abs(r.x+r.y*0.21-0.60)))*smoothstep(-0.45,0.54,r.z);
    let rim=pow(1.-z,3.);
    return mix(sky,floor_color,smoothstep(0.025,0.1,r.y))*(0.44+0.56*z)
        + vec3f(shine*1.8+strip*0.6+rim*0.88);
}

@fragment fn fragment(input: Out) -> @location(0) vec4f {
    let texel = textureSample(atlas, filtering, input.uv);
    let glyph = texel.r;
    let radius = input.material.x;
    let effect = i32(input.material.y);
    let corner = input.material.z;
    let q = abs(input.local) - input.half_size;
    let rounded = length(max(q+radius, vec2f(0.))) + min(max(q.x,q.y)+radius,0.) - radius;
    let distance = max(rounded,(q.x+q.y+corner)*0.7071);
    let unit = input.local / input.half_size;
    let uv = unit*0.5+0.5;
    let pixel = max(fwidth(distance), 0.001);
    var coverage = select(clamp(0.5-distance/pixel,0.,1.),glyph,radius<0.);
    var colour = input.colour.rgb;
    switch effect {
        case 1: {colour=chrome(uv.y);}
        case 2, 7: {colour=cabinet(uv,input.half_size*2.,effect==7,clamp(input.material.w,0.,1.));}
        case 12: {colour=trim(uv,input.half_size*2.);}
        case 3: {colour=colour*(1.15-uv.y*0.43)+vec3f(0.075,0.045,0.018)*(1.-uv.y);}
        case 4: {coverage = pow(max(0.,1.-sqrt(abs(unit.x))-sqrt(abs(unit.y))),1.5);}
        case 5: {coverage *= 1.-smoothstep(0.43,0.56,abs(unit.y)+unit.x*0.5);}
        case 6: {colour=texel.rgb;coverage*=texel.a;}
        case 8, 9, 10: {colour=cover(uv,input.half_size*2.,colour,effect);}
        case 11: {colour=steel(unit);}
        default: {}
    }
    if input.border.w > 0. {
        // Offset the signed distance, keeping the same normal width at 45 degrees.
        // The two areas share a pixel without blending the face over the stroke.
        let face = clamp(0.5 - (distance + input.border.w) / pixel, 0., 1.);
        let stroke = coverage - face;
        return vec4f(colour * face + input.border.rgb * stroke, coverage) * input.colour.a;
    }
    let opacity=input.colour.a*coverage;
    return vec4f(colour*opacity,opacity);
}
