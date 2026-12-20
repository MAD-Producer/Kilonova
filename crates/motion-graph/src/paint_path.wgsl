fn ng_path_vertex(i:i32,row:i32,extent:vec2<f32>)->vec2<f32>{
    return (vec2<f32>(ng_axis(i,row),ng_axis(i,row+1))*2.0-vec2<f32>(1.0))*extent;
}
fn ng_path_piece(x:f32,y:f32,len:f32,r:f32,interval:vec2<f32>,span:vec2<f32>,cap:i32,closing:bool)->f32{
    let lo=max(interval.x,span.x);
    let hi=min(interval.y,span.y);
    if hi<=lo {return 1.0e20;}
    let unit=len/max(span.y-span.x,1.0e-8);
    let left=(lo-span.x)*unit-x;
    let right=x-(hi-span.x)*unit;
    let edge=select(left,right,right>left);
    let tip=select(lo==interval.x,hi==interval.y,right>left) && !closing;
    if tip && cap==0 {return length(vec2<f32>(max(edge,0.0),y))-r;}
    return max(y-r,edge-select(0.0,r,tip && cap==2));
}
fn ng_paint_path(p:vec2<f32>,row:i32,extent:vec2<f32>,scale:f32,width:f32,stroke:vec4<f32>,fill:vec4<f32>,start:f32,end:f32,offset:f32,closed:bool,cap:i32,rounded:bool)->vec4<f32>{
    let count=i32(round(ng_axis(1024,row)*256.0));
    let d=clamp(end,0.0,1.0)-clamp(start,0.0,1.0);
    let span=select(d,d+1.0,d<0.0);
    let paint=width>0.0 && span>0.0 && stroke.a>0.0;
    let solid=closed && fill.a>0.0 && count>=3;
    if count==0 || (!solid && !paint) {return vec4<f32>(0.0);}
    let origin=select(fract(clamp(start,0.0,1.0)+offset),0.0,span>=1.0);
    let interval=vec2<f32>(origin,origin+span);
    let closing=closed && span>=1.0;
    let r=max(0.0,width*0.5);
    var a=ng_path_vertex(0,row,extent);
    var previous=a-ng_path_vertex(count-1,row,extent);
    var t=0.0;
    var ink=1.0e20;
    var border=1.0e20;
    var inside=false;
    for(var seg=1;seg<=PATH_LIMIT;seg=seg+1){
        if seg>count {break;}
        let b=ng_path_vertex(seg,row,extent);
        let u=select(ng_axis(512+seg,row),1.0,seg==count);
        let v=b-a;
        let len=length(v);
        if len>0.000001 {
            let q=p-a;
            let tangent=v/len;
            let x=dot(q,tangent);
            let y=abs(dot(q,vec2<f32>(-tangent.y,tangent.x)));
            if solid {
                border=min(border,length(vec2<f32>(y,max(max(-x,x-len),0.0))));
                if (a.y>p.y)!=(b.y>p.y) {
                    if q.x<v.x*q.y/v.y {inside=!inside;}
                }
            }
            if paint && y<=r+1.0/scale {
                let part=vec2<f32>(t,u);
                ink=min(ink,ng_path_piece(x,y,len,r,interval,part,cap,closing));
                if interval.y>1.0 {
                    ink=min(ink,ng_path_piece(x,y,len,r,interval-vec2<f32>(1.0),part,cap,closing));
                }
                let joint=(seg==1 && closed && (closing || interval.y>1.0)) || (seg>1 && fract(t-origin)>0.0 && fract(t-origin)<span);
                let before=previous/max(length(previous),1.0e-7);
                if joint && x<=0.65/scale && dot(q,before)>=-0.65/scale {
                    var join_distance=length(q)-r;
                    if !rounded {
                        let normal=before-tangent;
                        let turn=length(normal);
                        if turn>0.00001 {
                            join_distance=max(join_distance,dot(q,normal/turn)-r*length(before+tangent)*0.5);
                        }
                    }
                    ink=min(ink,join_distance);
                }
            }
            previous=v;
        }
        a=b;
        t=u;
    }
    let sa=stroke.a*(1.0-smoothstep(-0.65,0.65,ink*scale));
    let fa=fill.a*(1.0-smoothstep(-0.65,0.65,select(border,-border,inside)*scale))*(1.0-sa);
    return vec4<f32>((stroke.rgb*sa+fill.rgb*fa)/max(sa+fa,1.0e-8),sa+fa);
}
