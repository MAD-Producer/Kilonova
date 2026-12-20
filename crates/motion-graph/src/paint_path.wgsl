fn ng_live_weight(p:vec2<f32>,row:i32,radius:f32)->f32{
    let count=i32(round(ng_axis(1024,row)*256.0));
    var a=vec2<f32>(ng_axis(0,row),ng_axis(0,row+1))*fx.size.xy;
    var dist=1.0e30;
    for(var j=1;j<=256;j=j+1){
        if j>count {break;}
        let b=vec2<f32>(ng_axis(j,row),ng_axis(j,row+1))*fx.size.xy;
        let v=b-a;
        let delta=p-a-v*clamp(dot(p-a,v)/max(dot(v,v),1.0e-8),0.0,1.0);
        dist=min(dist,dot(delta,delta));
        a=b;
    }
    return 1.0-smoothstep(0.0,max(radius,0.00001),sqrt(dist));
}
fn ng_path_length(i:i32,row:i32)->f32{
    return round(ng_axis(i,row)*4096.0)*256.0+ng_axis(i,row+1)*32.0;
}
fn ng_path_rand(x:f32)->f32{
    let a=fract(x*0.1031);
    return fract((a+33.33)*a*(a+7.17))*2.0-1.0;
}
fn ng_path_vertex(i:i32,row:i32,extent:vec2<f32>,warp:vec4<f32>)->vec2<f32>{
    let p=(vec2<f32>(ng_axis(i,row),ng_axis(i,row+1))*2.0-vec2<f32>(1.0))*extent;
    if warp.x==0.0 {return p;}
    let v=vec2<f32>(ng_axis(1025+i,row),ng_axis(1025+i,row+1))*extent;
    let looped=ng_axis(1024,row+1)>0.5;
    let freq=select(warp.y,round(warp.y),looped);
    let u=ng_axis(512+i,row)*freq+warp.z;
    var d=sin(6.2831853*u);
    if warp.w>0.5 {
        let period=max(abs(freq),1.0);
        let cells=vec2<f32>(floor(u),floor(u)+1.0);
        let keys=select(cells,cells-floor(cells/period)*period,looped);
        d=mix(ng_path_rand(keys.x),ng_path_rand(keys.y),smoothstep(0.0,1.0,fract(u)));
    }
    return p+vec2<f32>(-v.y,v.x)*(warp.x*d/max(length(v),0.000001));
}
fn ng_path_bisect(row:i32,t:f32,bounds:vec2<i32>)->vec2<i32>{
    let mid=(bounds.x+bounds.y)/2;
    return select(vec2<i32>(bounds.x,mid),vec2<i32>(mid,bounds.y),ng_axis(512+mid,row)<=t);
}
fn ng_sample_path(row:i32,extent:vec2<f32>,progress:f32,warp:vec4<f32>)->vec4<f32>{
    let count=i32(round(ng_axis(1024,row)*256.0));
    if count<1 {return vec4<f32>(ng_path_vertex(0,row,extent,warp),1.0,0.0);}
    let t=clamp(progress,0.0,1.0);
    let b0=vec2<i32>(0,count);
    let b1=ng_path_bisect(row,t,b0);
    let b2=ng_path_bisect(row,t,b1);
    let b3=ng_path_bisect(row,t,b2);
    let b4=ng_path_bisect(row,t,b3);
    let b5=ng_path_bisect(row,t,b4);
    let b6=ng_path_bisect(row,t,b5);
    let b7=ng_path_bisect(row,t,b6);
    let b8=ng_path_bisect(row,t,b7);
    let lo=b8.x;
    let hi=b8.y;
    let a=ng_path_vertex(lo,row,extent,warp);
    let b=ng_path_vertex(hi,row,extent,warp);
    let left=ng_axis(512+lo,row);
    let right=ng_axis(512+hi,row);
    let ratio=select(clamp((t-left)/max(right-left,1.0e-8),0.0,1.0),1.0,t>=1.0);
    let len=length(b-a);
    return vec4<f32>(mix(a,b,ratio),select(vec2<f32>(1.0,0.0),(b-a)/max(len,1.0e-7),len>1.0e-7));
}
fn ng_along_path(base:ng_instance,idx:f32,row:i32,extent:vec2<f32>,warp:vec4<f32>,offset:f32,speed:f32,delay:f32,follow:bool,cycle:bool,clock:vec4<f32>)->ng_instance{
    var item=base;
    if ng_axis(1024,row)<0.001 {item.opacity=0.0;return item;}
    let step_count=select(max(base.count-1.0,1.0),base.count,cycle);
    let travel=speed*clock.x;
    let stagger=idx*delay*speed/max(clock.z,0.0001);
    let progress=idx/step_count+offset+select(travel,fract(travel),cycle)-stagger;
    let pose=ng_sample_path(row,extent,select(progress,fract(progress),cycle),warp);
    item.center=fx.size.xy*0.5+pose.xy;
    if follow {item.angle=atan2(pose.w,pose.z);}
    return item;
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
fn ng_paint_path(p:vec2<f32>,row:i32,extent:vec2<f32>,scale:f32,width:f32,stroke:vec4<f32>,fill:vec4<f32>,start:f32,end:f32,offset:f32,closed:bool,cap:i32,rounded:bool,warp:vec4<f32>)->vec4<f32>{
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
    var a=ng_path_vertex(0,row,extent,warp);
    var previous=a-ng_path_vertex(count-1,row,extent,warp);
    var t=0.0;
    var ink=1.0e20;
    var border=1.0e20;
    var inside=false;
    for(var seg=1;seg<=PATH_LIMIT;seg=seg+1){
        if seg>count {break;}
        let b=ng_path_vertex(seg,row,extent,warp);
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
