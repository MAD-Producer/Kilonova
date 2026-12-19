fn ng_ramp_segment(x:f32,lo:f32,hi:f32,mode:u32)->f32{
    if hi<=lo || mode==2u {return select(0.0,1.0,x>=hi);}
    let t=clamp((x-lo)/(hi-lo),0.0,1.0);
    return select(t,t*t*(3.0-2.0*t),mode==1u);
}
fn ng_ramp(value:f32,a:vec4<f32>,b:vec4<f32>,c:vec4<f32>,d:vec4<f32>,u:f32,v:f32,mode:u32)->vec4<f32>{
    let x=clamp(value,0.0,1.0);
    let left=clamp(u,0.0,1.0);
    let right=clamp(v,left,1.0);
    let ab=mix(a,b,ng_ramp_segment(x,0.0,left,mode));
    let abc=mix(ab,c,ng_ramp_segment(x,left,right,mode));
    return mix(abc,d,ng_ramp_segment(x,right,1.0,mode));
}
