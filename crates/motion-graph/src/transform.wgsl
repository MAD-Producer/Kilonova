fn ng_transform2(p:vec2<f32>, offset:vec2<f32>, pivot:vec2<f32>, scale:vec2<f32>, rotation:f32)->vec2<f32>{
    let delta=ng_rotate2(p-pivot-offset,-rotation*0.017453292519943295);
    let divisor=select(max(scale,vec2(0.000001)),min(scale,vec2(-0.000001)),scale<vec2(0.0));
    return pivot+delta/divisor;
}
fn ng_transform3(p:vec3<f32>, offset:vec3<f32>, pivot:vec3<f32>, scale:vec3<f32>, rotation:vec3<f32>)->vec3<f32>{
    let a=rotation*0.017453292519943295;
    let q=(p-pivot)*scale;
    let x=vec3(q.x,ng_rotate2(q.yz,a.x));
    let y=vec3(ng_rotate2(x.xz,-a.y),x.y).xzy;
    return pivot+offset+vec3(ng_rotate2(y.xy,a.z),y.z);
}
fn ng_project(p:vec3<f32>,camera:vec3<f32>,aim:vec3<f32>,up:vec3<f32>,zoom:f32,center:vec2<f32>)->vec4<f32>{
    let view=aim-camera;
    let forward=view/max(length(view),0.000001);
    let side=cross(forward,up);
    let right=side/max(length(side),0.000001);
    let down=cross(forward,right);
    let rel=p-camera;
    let depth=dot(rel,forward);
    let valid=depth>0.000001&&length(side)>0.000001&&zoom>0.0;
    let xy=center+vec2(dot(rel,right),dot(rel,down))*zoom/max(depth,0.000001);
    let inside=valid&&all(xy>=vec2(0.0))&&all(xy<fx.size.xy);
    return vec4(select(center,xy,valid),depth,select(0.0,1.0,inside));
}
