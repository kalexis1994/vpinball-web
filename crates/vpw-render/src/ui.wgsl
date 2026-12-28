struct Out {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) half_size: vec2f,
    @location(2) colour: vec4f,
    @location(3) uv: vec2f,
    @location(4) material: vec3f,
}

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

@vertex fn vertex(@builtin(vertex_index) index: u32,
    @location(0) bounds: vec4f, @location(1) colour: vec4f,
    @location(2) glyph: vec4f, @location(3) shape: vec4f, @location(4) geometry: vec4f) -> Out {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let xy = bounds.xy + corner * bounds.zw + vec2f((0.5-corner.y)*geometry.x,0.);
    var result: Out;
    result.position = vec4f(xy * vec2f(2.,-2.) + vec2f(-1.,1.), 0., 1.);
    result.local = (corner - 0.5) * shape.xy;
    result.half_size = shape.xy * 0.5;
    result.colour = colour;
    result.uv = glyph.xy + corner * glyph.zw;
    result.material = vec3f(shape.zw,geometry.y);
    return result;
}

// A printed horizon. All colors enter the sRGB target in linear light.
fn sky(uv: vec2f, size: vec2f, wide: bool) -> vec3f {
    let x = (uv.x - select(0.5,0.30,wide)) * size.x / size.y;
    let d = uv.y - 0.70;
    let base = vec3f(0.003,0.006,0.022);
    let glow = exp(-abs(d)*5.0) * (0.6 + 0.4*cos(x*1.7));
    var c = base + glow * vec3f(0.36,0.018,0.21) + glow*glow*glow*vec3f(0.56,0.21,0.16);
    let r = length(vec2f(x,d+0.025));
    let band = fract(uv.y*19.);
    let aa = 0.75/size.y;
    if size.y > 104. && (uv.y < 0.50 || band > 0.32) {
        let sun = mix(vec3f(1.,0.80,0.25),vec3f(1.,0.04,0.18),smoothstep(0.27,0.73,uv.y));
        c = mix(c, sun, 1.-smoothstep(0.25-aa,0.25+aa,r));
    }
    let cells = vec2f(x,d)*size.y/18.;
    let seed = fract(sin(dot(floor(cells),vec2f(67.3,114.7)))*1743.22);
    let star = max(0.,1.-length(fract(cells)-vec2f(seed,fract(seed*9.47)))*16.);
    if r > 0.31 && seed>0.69 { c += vec3f(star*0.82); }
    let ridge = abs(fract(x*2.7+0.17)-0.5)*0.27+abs(fract(x*5.2)-0.5)*0.18;
    let height = (0.025+ridge)*smoothstep(0.08,0.52,abs(x));
    if d > -height {
        let line=abs(fract((d+height)*24.)-0.5);
        c=base+vec3f(0.018,0.005,0.034)+vec3f(0.19,0.009,0.12)*smoothstep(0.39,0.49,line);
    }
    if d>0. {
        let perspective=0.34+d*3.7;
        let g=abs(fract(vec2f(x*5.0,2.7)/perspective)-0.5);
        let grid=1.-smoothstep(0.008,0.042,min(g.x,g.y));
        c=base+vec3f(0.008,0.015,0.038)+vec3f(0.02,0.27,0.33)*grid*(1.-d*2.5);
        c+=vec3f(0.91,0.47,0.32)*exp(-d*140.);
    }
    if wide { c *= 1.-0.86*smoothstep(0.45,0.92,uv.x); }
    return c;
}

fn chrome(t: f32) -> vec3f {
    let top = mix(vec3f(0.99,1.,1.),vec3f(0.08,0.35,0.62),smoothstep(0.25,0.4,t));
    let light = mix(top,vec3f(1.,0.99,0.78),smoothstep(0.4,0.49,t));
    let lower = mix(vec3f(0.028,0.003,0.08),vec3f(0.92,0.08,0.45),smoothstep(0.49,0.62,t));
    let reflected = mix(lower,vec3f(1.,0.94,0.76),smoothstep(0.60,0.73,t));
    return mix(light,reflected,smoothstep(0.485,0.509,t));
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
    var coverage = select(clamp(0.5-distance/max(fwidth(distance),0.001),0.,1.),glyph,radius<0.);
    var colour = input.colour.rgb;
    switch effect {
        case 1: {colour=chrome(uv.y);}
        case 2, 7: {colour=sky(uv,input.half_size*2.,effect==7);}
        case 3: {colour=colour*(1.15-uv.y*0.43)+vec3f(0.075,0.045,0.018)*(1.-uv.y);}
        case 4: {coverage = pow(max(0.,1.-sqrt(abs(unit.x))-sqrt(abs(unit.y))),1.5);}
        case 5: {coverage *= 1.-smoothstep(0.43,0.56,abs(unit.y)+unit.x*0.5);}
        case 6: {colour=texel.rgb;coverage*=texel.a;}
        default: {}
    }
    let opacity=input.colour.a*coverage;
    return vec4f(colour*opacity,opacity);
}
