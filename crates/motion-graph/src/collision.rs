use super::*;

fn dependencies(prefix: &str, body: &str) -> String {
    let split = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    let mut needed: BTreeSet<_> = body.split(split).collect();
    let mut declarations = Vec::new();
    for line in prefix.lines().rev() {
        let Some(decl) = line.strip_prefix("    let ") else { continue };
        let Some(name) = decl.split(split).next() else { continue };
        if needed.contains(name) {
            declarations.push(line);
            needed.extend(decl.split(split));
        }
    }
    declarations.reverse();
    declarations.join("\n")
}

pub(super) fn kernel(
    name: &str,
    prefix: &str,
    setup: &str,
    item: &str,
    limit: &str,
    [radius, strength, range, force]: [String; 4],
) -> Result<String> {
    let base = dependencies(prefix, &format!("{setup} {item} {limit}"));
    let params = dependencies(prefix, &format!("{radius} {strength} {range} {force}"));
    if [&base, &params, setup].into_iter().any(|code| {
        code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|s| matches!(s, "p" | "dpdx" | "dpdy" | "fwidth") || (s.starts_with("ng_acc") && !s.contains("_goal")))
    }) {
        return Err(Error::invalid(ErrorCode::TypeMismatch, Some(name), None,
            "实例碰撞需要独立于像素的布局和参数，请将像素计算接到绘制或材质分支"));
    }
    Ok(format!(r#"
fn ng_contact_base(ng_index_source:u32)->ng_instance{{
{base}
    if f32(ng_index_source)>={limit} {{return ng_instance();}}
{setup}
    return {item};
}}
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
