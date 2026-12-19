
fn ng_glyph_uv(p:vec2<f32>,size:f32,index:f32,count:f32,cols:f32,atlas:vec2<f32>,shift:f32)->vec2<f32>{
    let i=floor(index);
    let k=i-floor(i/count)*count;
    let cell=vec2<f32>(atlas.x/cols,176.0);
    let row=floor(k/cols);
    let origin=vec2<f32>(k-row*cols,row)*cell;
    let local=p*(96.0/max(size,0.0001))+cell*0.5+vec2<f32>(shift,0.0);
    let valid=all(local>=vec2<f32>(0.5))&&all(local<=cell-vec2<f32>(0.5));
    return select(vec2<f32>(-1.0),(origin+local)/atlas,valid);
}
fn ng_glyph_distance(alpha:f32,size:f32)->f32{
    let distance=(128.0-alpha*255.0)*size/384.0;
    let edge=max(0.0,1.0-alpha*4.0);
    let extended=distance+size*edge*edge*edge;
    return select(1.0e6,extended,size>0.0&&alpha>0.0);
}
fn ng_glyph_coverage(d:f32)->f32{
    let width=clamp(fwidth(d),0.5,1.414214);
    return 1.0-smoothstep(-0.5*width,0.5*width,d);
}
