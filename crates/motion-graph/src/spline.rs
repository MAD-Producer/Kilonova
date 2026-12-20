use crate::{Error, ErrorCode, NodeOp, Result};
use image::ImageEncoder;

pub type Knot = [[f32; 2]; 3];
const STEPS: usize = 128;
const WIDTH: usize = 2048;

pub fn validate(id: &str, knots: &[Knot], aspect: f32) -> Result<()> {
    if !(2..=256).contains(&knots.len()) || !aspect.is_finite() || aspect <= 0.0 ||
        knots.iter().flatten().flatten().any(|v| !v.is_finite() || v.abs() > 16.0) {
        return Err(Error::invalid(ErrorCode::InvalidValue, Some(id), Some("knots"),
            "expected 2 to 256 path anchors with absolute handles within +/-16 and a positive aspect"));
    }
    Ok(())
}

fn sample(knots: &[Knot], closed: bool, uniform: bool, aspect: f32) -> Vec<[f64;2]> {
    let segments = knots.len() - usize::from(!closed);
    let at = |i: usize, t: f64| {
        let [a, _, b] = knots[i];
        let [d, c, _] = knots[(i+1)%knots.len()];
        let u = 1.0-t;
        [0,1].map(|k| u*u*u*a[k] as f64 + 3.0*u*u*t*b[k] as f64 +
            3.0*u*t*t*c[k] as f64 + t*t*t*d[k] as f64)
    };
    let mut lengths = vec![0.0];
    let mut last = at(0,0.0);
    let mut total = 0.0;
    for i in 0..segments {
        for step in 1..=STEPS {
            let p = at(i,step as f64/STEPS as f64);
            total += if uniform { ((p[0]-last[0])*aspect as f64).hypot(p[1]-last[1]) } else { 1.0 };
            lengths.push(total);
            last = p;
        }
    }
    let mut j = 1;
    (0..WIDTH).map(|k| {
        let distance = total * (k as f64 / (WIDTH-1) as f64);
        while j+1 < lengths.len() && lengths[j] < distance { j+=1; }
        let span = lengths[j]-lengths[j-1];
        let fraction = if span>0.0 {(distance-lengths[j-1])/span} else {0.0};
        at((j-1)/STEPS, (((j-1)%STEPS) as f64+fraction)/STEPS as f64)
    }).collect()
}

fn path_table(knots: &[Knot], closed: bool, uniform: bool, aspect: f32, dense:bool) -> Vec<[f64;2]> {
    let n=knots.len()-usize::from(!closed);
    let mut line=vec![[0.0;2];WIDTH];
    let mut lengths=vec![0.0];
    line[0]=knots[0][0].map(f64::from);
    let mut k=0;
    for i in 0..n {
        let [a,_,b]=knots[i];
        let [d,c,_]=knots[(i+1)%knots.len()];
        let straight=a==b && c==d;
        let steps=if dense {(256/n).min(64)} else if straight {1} else {(256/n).min(48)};
        for j in 1..=steps {
            let t=j as f64/steps as f64;
            let u=1.0-t;
            let p=[0,1].map(|axis|if straight {u*a[axis] as f64+t*d[axis] as f64} else {u*u*u*a[axis] as f64+3.0*u*u*t*b[axis] as f64+
                3.0*u*t*t*c[axis] as f64+t*t*t*d[axis] as f64});
            let delta=((p[0]-line[k][0])*aspect as f64).hypot(p[1]-line[k][1]);
            if delta<1e-10 {continue;}
            lengths.push(lengths[k]+if uniform {delta} else {1.0/steps as f64});
            k+=1;
            line[k]=p;
        }
    }
    for i in 0..=k {
        line[512+i][0]=lengths[i]/lengths[k].max(1e-10);
        if dense && k>0 {
            let a=line[if closed && i==0 {k-1} else {i.saturating_sub(1)}];
            let b=line[if closed && i==k {1} else {(i+1).min(k)}];
            let v=[b[0]-a[0],b[1]-a[1]];
            line[1025+i]=v.map(|x|x/v[0].hypot(v[1]).max(1e-10));
        }
    }
    line[1024][0]=k as f64/256.0;
    line[1024][1]=f64::from(closed);
    line
}

pub fn atlas(paths: &[&NodeOp], slot: usize, dense:&std::collections::BTreeSet<usize>) -> Result<(Vec<u8>,String)> {
    let mut pixels = Vec::with_capacity(paths.len()*WIDTH*8);
    let mut max_segments=1;
    for op in paths {
        let line=match op {
            NodeOp::InstanceSpline {knots,closed,uniform,aspect} |
            NodeOp::InstancePathField {knots,closed,uniform,aspect} => sample(knots,*closed,*uniform,*aspect),
            NodeOp::PathShape {knots,closed,uniform,aspect,..} => {
                let line=path_table(knots,*closed,*uniform,*aspect,dense.contains(&(pixels.len()/(WIDTH*4))));
                max_segments=max_segments.max((line[1024][0]*256.0) as usize);
                line
            }
            _=>unreachable!()
        };
        for axis in 0..2 {
            for p in &line {
                let bytes = (((p[axis]+16.0)*524287.0).round() as u32).to_le_bytes();
                pixels.extend_from_slice(&[bytes[0], bytes[1], bytes[2], 255]);
            }
        }
    }
    let mut png=Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels,WIDTH as u32,paths.len() as u32*2,image::ExtendedColorType::Rgba8)
        .map_err(|_|Error::invalid(ErrorCode::Publication,None,None,"path atlas encoding failed"))?;
    let mut shader=r#"
fn ng_axis(x:i32,y:i32)->f32{
    let bytes=round(textureLoad(resourceSLOT,vec2<i32>(x,y),0).rgb*255.0);
    return dot(bytes,vec3<f32>(1.0,256.0,65536.0))/524287.0-16.0;
}
 "#.replace("SLOT",&slot.to_string());
    if paths.iter().any(|op|matches!(op,NodeOp::PathShape { .. })) {
        shader.push_str(&include_str!("paint_path.wgsl").replace("PATH_LIMIT",&max_segments.to_string()));
    }
    if paths.iter().any(|op|matches!(op,NodeOp::InstancePathField { .. })) {
        shader.push_str(r#"
fn ng_path_weight(p:vec2<f32>,row:i32,radius:f32)->f32{
    var a=vec2<f32>(ng_axis(0,row),ng_axis(0,row+1))*fx.size.xy;
    var dist=1.0e30;
    for(var ng_segment=1;ng_segment<=48;ng_segment=ng_segment+1){
        let i=(ng_segment*2047+24)/48;
        let b=vec2<f32>(ng_axis(i,row),ng_axis(i,row+1))*fx.size.xy;
        let v=b-a;
        let delta=p-a-v*clamp(dot(p-a,v)/max(dot(v,v),1.0e-8),0.0,1.0);
        dist=min(dist,dot(delta,delta));
        a=b;
    }
    return 1.0-smoothstep(0.0,max(radius,0.00001),sqrt(dist));
}
"#);
    }
    shader.push_str(r#"
fn ng_spline_at(base:ng_instance,idx:f32,row:i32,offset:f32,follow:bool,cycle:bool)->ng_instance{
    var item=base;
    let phase=select(clamp(idx/max(1.0,base.count-1.0)+offset,0.0,1.0),fract(idx/base.count+fract(offset)),cycle);
    let x=phase*2047.0;
    let i=min(i32(floor(x)),2046);
    let a=vec2<f32>(ng_axis(i,row),ng_axis(i,row+1))*fx.size.xy;
    let b=vec2<f32>(ng_axis(i+1,row),ng_axis(i+1,row+1))*fx.size.xy;
    item.center=mix(a,b,x-f32(i));
    let delta=b-a;
    if follow && dot(delta,delta)>1.0e-10 {item.angle=atan2(delta.y,delta.x);}
    return item;
}
"#);
    Ok((png,shader))
}
