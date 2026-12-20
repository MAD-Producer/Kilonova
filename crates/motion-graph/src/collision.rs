use super::*;

fn dependencies(prefix: &[&str], body: &str) -> String {
    let split = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    let mut needed: BTreeSet<_> = body.split(split).collect();
    let mut declarations = Vec::new();
    for &block in prefix.iter().rev() {
        if block.lines().filter_map(|line| line.strip_prefix("    let "))
            .filter_map(|decl| decl.split(split).next()).any(|name| needed.contains(name)) {
            declarations.push(block);
            needed.extend(block.split(split));
        }
    }
    declarations.reverse();
    declarations.join("\n")
}

pub(super) fn kernel(
    name: &str,
    prefix: &[&str],
    setup: &str,
    item: &str,
    limit: &str,
    contact: Option<[String; 4]>,
    bounds: bool,
    history: Option<(&str, [String; 4])>,
) -> Result<String> {
    let base = dependencies(prefix, &format!("{setup} {item} {limit}"));
    let params = dependencies(prefix, &contact.as_ref().map(|v| v.join(" ")).unwrap_or_default());
    let controls = dependencies(prefix, &history.as_ref().map(|(_,v)|v.join(" ")).unwrap_or_default());
    if [&base, &params, &controls, setup].into_iter().any(|code| {
        code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|s| matches!(s, "p" | "dpdx" | "dpdy" | "fwidth") || (s.starts_with("ng_acc") && !s.contains("_goal")))
    }) {
        return Err(Error::invalid(ErrorCode::TypeMismatch, Some(name), None,
            "实例历史与碰撞需要独立于像素的布局和参数，请将像素计算接到绘制或材质分支"));
    }
    let pose = format!(r#"
{base}
    if f32(ng_index_source)>={limit} {{return ng_instance();}}
{setup}
    return {item};
"#);
    let body = if let Some((mode, [samples, interval, decay, strength])) = history {
        let replay = pose.replace("fx.clock", "ng_clock");
        let mut code = format!(r#"
fn ng_replay(ng_index_source:u32,lag:f32)->ng_instance{{
    let ng_clock=vec4<f32>(fx.clock.x-lag/max(fx.clock.z,0.01),fx.clock.y-lag,fx.clock.zw);
{replay}
}}
"#);
        let settings = format!(r#"
{controls}
    let steps=u32(clamp(round({samples}),1.0,7.0));
    let stride_frames=clamp(round({interval}),1.0,24.0);
    let retention=clamp({decay},0.0,1.0);
    let blend_amount=clamp({strength},0.0,1.0);
"#);
        if mode == "trail" {
            code.push_str(&format!(r#"
{}
fn ng_instance_eval(slot:u32)->ng_instance{{
    let idx=slot%256u;
    let age=ng_history_age(slot);
    if age==0u {{return ng_replay(idx,0.0);}}
{settings}
    let lag=f32(age)*stride_frames;
    if age>steps || retention<=0.0 || blend_amount<=0.0 || lag>fx.clock.y {{return ng_instance();}}
    var past=ng_replay(idx,lag);
    past.opacity*=blend_amount*pow(retention,f32(age));
    return past;
}}
{}
"#,shader::INSTANCE_AGE,shader::INSTANCE_FETCH));
            return Ok(code);
        }
        code.push_str(&format!(r#"
fn ng_contact_base(idx:u32)->ng_instance{{
    var current=ng_replay(idx,0.0);
    if current.count<1.0 || fx.clock.y<=0.0 {{return current;}}
{settings}
    if retention<=0.0 || blend_amount<=0.0 {{return current;}}
    let goal=vec3<f32>(current.center,current.angle);
    var state=goal;
    var velocity=vec3<f32>(0.0);
    var initialized=false;
"#));
        let advance = if mode == "spring" {
            "velocity=velocity*(0.88*retention)+(point-state)*(1.0-0.42*retention);state+=velocity;"
        } else {
            "state=mix(point,state,retention);"
        };
        for age in (0..=7).rev() {
            let sample = if age == 0 { "current".to_owned() } else { "ng_replay(idx,lag)".to_owned() };
            code.push_str(&format!(r#"
    {{
        let lag={age}.0*stride_frames;
        if steps>={age}u && lag<=fx.clock.y {{
            let past={sample};
            if past.count>0.0 {{
                let point=vec3<f32>(past.center,past.angle);
                if initialized {{ {advance} }} else {{state=point;initialized=true;}}
            }} else {{initialized=false;velocity=vec3<f32>(0.0);}}
        }}
    }}
"#));
        }
        code.push_str("    let resolved=mix(goal,state,blend_amount);\n    current.center=resolved.xy;\n    current.angle=resolved.z;\n    return current;\n}\n");
        code
    } else { format!("fn ng_contact_base(ng_index_source:u32)->ng_instance{{{pose}}}\n") };
    let Some([radius, strength, range, force]) = contact else {
        return Ok(format!("{body}\nfn ng_instance_eval(idx:u32)->ng_instance{{return ng_contact_base(idx);}}\n{}", shader::INSTANCE_FETCH));
    };
    if bounds {
        return Ok(format!(r#"
{body}
fn ng_box(pose:ng_instance)->vec4<f32>{{
    let size=abs(pose.shape.extent*pose.scale);
    let extent=abs(cos(pose.angle))*size+abs(sin(pose.angle))*size.yx;
    return vec4<f32>(pose.center,select(vec2<f32>(0.0),extent,pose.opacity>0.0 && all(size>vec2<f32>(0.0))));
}}
{}
fn ng_instance_eval(idx:u32)->ng_instance{{
    var pose=ng_contact_base(idx);
    let own=ng_box(pose);
    if pose.count<2.0 || own.z<=0.0 {{return pose;}}
{params}
    let margin=max(0.0,{radius});
    let amount=clamp({strength},0.0,1.0);
    if amount==0.0 {{return pose;}}
    var push=vec2<f32>(0.0);
    for(var ng_other=0u;ng_other<256u;ng_other=ng_other+1u){{
        if f32(ng_other)>=pose.count {{break;}}
        if ng_other==idx {{continue;}}
        let other=ng_neighbor_box(ng_other);
        if other.z<=0.0 {{continue;}}
        let diff=own.xy-other.xy;
        let overlap=own.zw+other.zw+vec2<f32>(margin)-abs(diff);
        if any(overlap<=vec2<f32>(0.0)) {{continue;}}
        let direction=select(sign(diff),vec2<f32>(select(-1.0,1.0,idx>ng_other)),abs(diff)<vec2<f32>(0.00001));
        push+=direction*select(vec2<f32>(0.0,overlap.y),vec2<f32>(overlap.x,0.0),overlap.x<overlap.y);
    }}
    pose.center+=0.5*amount*push;
    return pose;
}}
{}
"#,shader::INSTANCE_BOUNDS,shader::INSTANCE_FETCH));
    }
    Ok(format!(r#"
{body}
{}
fn ng_instance_eval(idx:u32)->ng_instance{{
    var pose=ng_contact_base(idx);
    if pose.count<1.0 {{return pose;}}
{params}
    let diameter=2.0*max(0.0,{radius});
    let separation=clamp({strength},0.0,1.0);
    let reach=max(0.0,{range});
    let bias=clamp({force},-1.0,1.0);
    let outer=diameter+reach;
    if (separation==0.0 || diameter==0.0) && (bias==0.0 || reach==0.0) {{return pose;}}
    var push=vec2<f32>(0.0);
    var pull=vec2<f32>(0.0);
    var neighbors=0.0;
    for(var ng_other=0u;ng_other<256u;ng_other=ng_other+1u){{
        if f32(ng_other)>=pose.count {{break;}}
        if ng_other==idx {{continue;}}
        let diff=pose.center-ng_neighbor(ng_other);
        let d2=dot(diff,diff);
        if d2>=outer*outer {{continue;}}
        let dist=sqrt(d2);
        var axis=diff/max(dist,0.0001);
        if dist<0.0001 {{
            let theta=f32((min(idx,ng_other)*173u+max(idx,ng_other)*97u)%251u)*0.02503261;
            axis=vec2<f32>(cos(theta),sin(theta))*select(-1.0,1.0,idx<ng_other);
        }}
        let gap=dist-diameter;
        push+=axis*(max(0.0,-gap)*separation);
        if reach>0.0 && bias!=0.0 {{
            let fade=1.0-smoothstep(0.0,reach,max(gap,0.0));
            pull+=axis*bias*fade*select(max(0.0,gap),reach,bias>0.0);
            neighbors+=fade;
        }}
    }}
    pose.center+=0.5*(push+pull/max(1.0,neighbors));
    return pose;
}}
{}
"#, shader::INSTANCE_NEIGHBOR, shader::INSTANCE_FETCH))
}
