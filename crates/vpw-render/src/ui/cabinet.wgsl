// Screen-printed cabinet art. Coordinates are relative to the central ball.
const board=vec3f(0.003,0.005,0.017);
const ivory=vec3f(1.,0.91,0.68);
const red=vec3f(1.,0.046,0.165);
const cyan=vec3f(0.067,0.72,0.94);

fn print_ink(i: i32) -> vec3f {
    switch i {
        case 0:{return red;}
        case 1:{return vec3f(1.,0.21,0.038);}
        case 2:{return vec3f(1.,0.67,0.055);}
        case 3:{return vec3f(0.07,0.76,0.37);}
        case 4:{return cyan;}
        default:{return vec3f(0.36,0.14,0.93);}
    }
}

fn coat(c:vec3f, ink:vec3f, distance:f32, aa:f32)->vec3f {
    return mix(c,ink,1.-smoothstep(-aa,aa,distance));
}

fn spectrum(c:vec3f,d:f32,width:f32,aa:f32)->vec3f{
    let u=(d/width+1.)*3.;
    let ink=print_ink(i32(clamp(floor(u),0.,5.)));
    let gap=(abs(fract(u)-0.5)-0.45)*width/3.;
    return coat(c,ink,max(abs(d)-width,gap),aa);
}

fn paper_texture(uv:vec2f,size:vec2f)->vec3f {
    let cell=fract(uv*size/5.)-0.5;
    let dots=1.-smoothstep(0.10,0.28,length(cell));
    return board+vec3f(0.013,0.017,0.031)*dots;
}

// A separate, shallow print for headers and the pause panel.
fn trim(uv:vec2f,size:vec2f)->vec3f {
    let p=vec2f(abs(uv.x-0.5)*size.x/size.y,uv.y);
    // Reserve a clear title area even on narrow portrait panels.
    let bend=min(2.45,size.x/size.y*0.46);
    let d=0.29-p.y+max(0.,bend-p.x)*0.86;
    let ink=spectrum(board,d,0.22,0.68/size.y);
    let fade=smoothstep(min(1.81,bend-0.55),bend,p.x);
    return mix(paper_texture(uv,size),ink,fade*0.85);
}

fn bumper(position:vec2f, accent:vec3f, aa:f32)->vec3f {
    let r=length(position);
    var c=coat(board,accent,r-0.96,aa);
    c=coat(c,board,r-0.87,aa);
    c=coat(c,ivory,r-0.77,aa);
    c=coat(c,accent,r-0.69,aa);
    let p=abs(position);
    let sparkle=min(p.x,p.y)+0.32*max(p.x,p.y)-0.176;
    return coat(c,board,sparkle,aa);
}

// A tapered flipper with a colored rubber, ivory bat and pivot hardware.
fn paddle(base:vec3f,p:vec2f,angle:f32,ink:vec3f,aa:f32)->vec3f {
    let axis=vec2f(cos(angle),sin(angle));
    let t=clamp(dot(p,axis)/0.244,0.,1.);
    let r=length(p-axis*t*0.244);
    let d=r-mix(0.053,0.028,t);
    var c=coat(base,board,d-0.009,aa);
    c=coat(c,ink,d,aa);
    c=coat(c,board,d+0.011,aa);
    c=coat(c,ivory,d+0.016,aa);
    c=coat(c,board,length(p)-0.022,aa);
    c=coat(c,ink,length(p)-0.014,aa);
    return c;
}

fn cabinet(uv:vec2f,size:vec2f,wide:bool,progress:f32)->vec3f{
    let scale=min(size.x*select(0.93,0.505,wide),size.y*1.06);
    let aa=0.75/scale;
    let p=(uv-vec2f(select(0.5,0.30,wide),0.624))*size/scale;
    var c=paper_texture(uv,size);
    // Return lane bends through 180 degrees around a pop bumper.
    let turn=p-vec2f(0.303,0.034);
    let lane=vec2f(dot(turn,vec2f(0.936,-0.352)),dot(turn,vec2f(0.352,0.936)));
    let d=length(vec2f(max(lane.x,0.),lane.y))-0.139;
    c=coat(c,board,abs(d)-0.071,aa);
    c=spectrum(c,d,0.059,aa);
    c=coat(c,ivory,abs(abs(d)-0.067)-0.0014,aa);
    let right=turn+vec2f(0.,0.012);
    if length(right)<0.061 {c=bumper(right/0.060,red,aa/0.060);}
    let left=p-vec2f(-0.331,-0.095);
    let ring=length(left);
    if ring<0.089 {c=bumper(left/0.089,cyan,aa/0.089);}
    c=coat(c,cyan,abs(ring-0.103)-0.002,aa);
    // Screen printed sparks and speed lines.
    let dash=vec2f(dot(p,vec2f(0.936,-0.352)),dot(p,vec2f(0.352,0.936)));
    let dash_id=floor(dash.y/0.016);
    let line=abs(fract(dash.y/0.016)-0.5)*0.016;
    if dash_id<= -6. && dash_id>= -8. && dash.x<0. && dash.x> -0.203-0.022*sin(dash_id*4.) && ring>0.118 {
        c=coat(c,ivory,line-0.0018,aa);
    }
    let flip=sin(3.14159*smoothstep(0.06,0.68,progress));
    let swing=select(0.38-0.48*flip,0.38,p.x>0.);
    let pivot=vec2f(0.294-abs(p.x),p.y-0.144);
    c=paddle(c,pivot,swing,select(red,cyan,p.x>0.),aa);
    let flight=smoothstep(0.,0.88,progress);
    let ball=p-vec2f(-0.145*(1.-flight),0.025*(1.-flight)-0.062*sin(flight*3.14159));
    let radius=length(ball);
    c=coat(c,board,radius-0.129,aa);
    c=coat(c,ivory,radius-0.118,aa);
    if radius<0.117 {c=coat(c,steel(ball/0.113),radius-0.113,aa);}
    let spark=abs(ball+vec2f(0.074,0.086));
    let gleam=min(spark.x,spark.y)+0.12*max(spark.x,spark.y)-0.007;
    c=coat(c,vec3f(1.),gleam,aa);
    if wide {
        let edge=(1.-uv.x)*size.x/size.y+uv.y*0.58;
        c=mix(c,spectrum(board,edge-0.096,0.055,0.75/size.y),1.-smoothstep(0.15,0.24,edge));
    }
    return c;
}
