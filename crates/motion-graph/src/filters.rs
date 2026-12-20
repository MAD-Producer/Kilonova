use super::*;

pub(super) fn check(node: &Node, key: &'static str, value: &str, choices: &[&str]) -> Result<()> {
    if !choices.contains(&value) {
        return Err(Error::invalid(
            ErrorCode::InvalidValue,
            Some(&node.id),
            Some(key),
            "unsupported filter setting",
        ));
    }
    Ok(())
}

pub(super) fn emit(b: &mut Builder, node: &Node, mode: &str) {
    let image = b.input(&node.id, "image").image.unwrap();
    let sample = image.sample("(q/fx.size.xy)", SampleCoordinates::Uv);
    let name = format!("ng_filter_{}", b.values);
    let (ports, taps, body): (&[(&str, &str)], u64, String) = match mode {
        "dilate" | "erode" => (
            &[("radius", "f32")],
            225,
            r#"
    let r=clamp(floor(radius+0.5),0.0,7.0);
    var best=FETCH(p);
    for(var y=-7;y<=7;y=y+1){
        for(var x=-7;x<=7;x=x+1){
            let d=vec2<f32>(f32(x),f32(y));
            if (x!=0 || y!=0) && dot(d,d)<=r*r {
                let c=FETCH(p+d);
                if c.a OP best.a {best=c;}
            }
        }
    }
    return best;"#
                .replace("OP", if mode == "dilate" { ">" } else { "<" }),
        ),
        "gaussian" => (
            &[("radius", "f32")],
            169,
            r#"
    if radius<=0.0 {return FETCH(p);}
    var total=vec4<f32>(0.0);
    var weight=0.0;
    let scale=min(radius,12.0)/12.0;
    for(var y=-6;y<=6;y=y+1){
        for(var x=-6;x<=6;x=x+1){
            let d=vec2<f32>(f32(x),f32(y));
            let outer=abs(d)*2.0;
            let inner=max(outer-vec2<f32>(1.0),vec2<f32>(0.0));
            let a=exp(-inner*inner/32.0);
            let b=select(vec2<f32>(0.0),exp(-outer*outer/32.0),outer>vec2<f32>(0.0));
            let pair=a+b;
            let w=pair.x*pair.y;
            let delta=sign(d)*(inner+b/pair);
            let c=ng_to_straight(FETCH(p+delta*scale));
            total+=vec4<f32>(c.rgb*c.a,c.a)*w;
            weight+=w;
        }
    }
    return ng_from_straight(vec4<f32>(total.rgb/max(total.a,0.000001),total.a/weight));"#
                .into(),
        ),
        "directional" | "radial" => {
            let (port, dir) = if mode == "directional" {
                (
                    ("angle", "f32"),
                    "let a=radians(angle);let axis=vec2<f32>(cos(a),sin(a));",
                )
            } else {
                (
                    ("center", "vec2<f32>"),
                    "let d=p-center*fx.size.xy;let axis=d/max(length(d),max(radius,0.00001));",
                )
            };
            (
                &[("radius", "f32"), port],
                33,
                r#"
    if radius<=0.0 {return FETCH(p);}
    DIR
    var total=vec4<f32>(0.0);
    for(var i=-16;i<=16;i=i+1){
        let c=ng_to_straight(FETCH(p+axis*(f32(i)*radius/16.0)));
        total+=vec4<f32>(c.rgb*c.a,c.a);
    }
    return ng_from_straight(vec4<f32>(total.rgb/max(total.a,0.000001),total.a/33.0));"#
                    .replace("DIR", dir),
            )
        }
        "sobel" => (
            &[("step_px", "f32")],
            9,
            r#"
    var gx=vec2<f32>(0.0);
    var gy=vec2<f32>(0.0);
    for(var y=-1;y<=1;y=y+1){
        for(var x=-1;x<=1;x=x+1){
            let d=vec2<f32>(f32(x),f32(y));
            let c=ng_to_straight(FETCH(p+d*step_px));
            let v=vec2<f32>(dot(c.rgb,vec3<f32>(0.2126,0.7152,0.0722))*c.a,c.a);
            gx+=v*d.x*(2.0-abs(d.y));
            gy+=v*d.y*(2.0-abs(d.x));
        }
    }
    let edge=sqrt(gx*gx+gy*gy)*0.25;
    return vec4<f32>(vec3<f32>(min(1.0,max(edge.x,edge.y))),1.0);"#
                .into(),
        ),
        "sharpen" => (
            &[("step_px", "f32")],
            5,
            r#"
    let dx=vec2<f32>(step_px,0.0);
    let dy=dx.yx;
    let c=ng_to_straight(FETCH(p));
    var rgb=c.rgb;
    for(var i=0;i<4;i=i+1){
        let n=ng_to_straight(FETCH(p+select(dx,dy,i>1)*select(-1.0,1.0,i%2==0)));
        rgb+=(c.rgb-n.rgb)*n.a;
    }
    return ng_from_straight(vec4<f32>(rgb,c.a));"#
                .into(),
        ),
        _ => (
            &[
                ("step_px", "f32"),
                ("top", "vec3<f32>"),
                ("middle", "vec3<f32>"),
                ("bottom", "vec3<f32>"),
                ("divisor", "f32"),
                ("bias", "f32"),
            ],
            9,
            r#"
    let kernel=mat3x3<f32>(top,middle,bottom);
    var total=vec4<f32>(0.0);
    for(var y=0;y<3;y=y+1){
        for(var x=0;x<3;x=x+1){
            let d=vec2<f32>(f32(x-1),f32(y-1));
            let c=ng_to_straight(FETCH(p+d*step_px));
            total+=vec4<f32>(c.rgb*c.a,c.a)*kernel[y][x];
        }
    }
    let sum=dot(top+middle+bottom,vec3<f32>(1.0));
    let norm=select(divisor,select(sum,1.0,abs(sum)<0.000001),abs(divisor)<0.000001);
    let a=select(clamp(total.a/norm,0.0,1.0),1.0,abs(sum)<0.000001);
    return ng_from_straight(vec4<f32>(total.rgb/norm/max(a,0.000001)+vec3<f32>(bias),a));"#
                .into(),
        ),
    };
    let mut args = "p".to_string();
    let mut sig = "p:vec2<f32>".to_string();
    for (key, ty) in ports {
        sig.push_str(&format!(",{key}:{ty}"));
        args.push_str(&format!(",{}", b.input(&node.id, key).expr));
    }
    let body = body.replace("FETCH", &format!("{name}_read"));
    b.filter_helpers.push_str(&format!("\nfn {name}_read(q:vec2<f32>)->vec4<f32>{{return {sample};}}\nfn {name}({sig})->vec4<f32>{{{body}\n}}\n"));
    b.samples += taps
        * if matches!(image, ImageHandle::Resource { .. }) {
            4
        } else {
            1
        };
    b.put(
        node,
        "color",
        ValueType::Color,
        format!("{name}({args})"),
        None,
        false,
    );
}
