use crate::Sp;
pub struct Attention {pub t:f32,pub rise:Sp,pub look:Sp,melt:f32,armed:bool,next:f64}
impl Default for Attention {
    fn default()->Self {Self {t: -1.0,rise:Sp::new(0.0,170.0,17.0),look:Sp::new(0.0,100.0,15.0),melt: -1.0,armed:true,next:0.0}}
}
impl Attention {
    pub fn running(&self)->bool {self.t>=0.0}
    pub fn poll(&mut self,load:f64,now:f64,idle:bool)->bool {
        if load<0.70 {self.armed=true;}
        if load>=0.75 && self.armed && now>=self.next && idle && !self.running() {
            self.greet();self.armed=false;self.next=now+600.0;true
        } else {false}
    }
    pub fn greet(&mut self)->bool {
        if self.running() {return false;}
        self.t=0.0;self.rise=Sp::new(0.0,170.0,17.0);self.rise.t=1.0;
        self.look=Sp::new(0.0,100.0,15.0);self.melt= -1.0;true
    }
    pub fn stop(&mut self) {self.t= -1.0;self.rise=Sp::new(0.0,170.0,17.0);}
    pub fn dismiss(&mut self) {if self.running() && self.melt<0.0 {self.melt=0.0;}}
    pub fn opacity(&self)->f32 {if self.melt<0.0 {1.0} else {(1.0-self.melt/0.45).max(0.0)}}
    pub fn melting(&self)->f32 {if self.melt<0.0 {0.0} else {(self.melt/0.45).min(1.0)}}
    pub fn step(&mut self,dt:f32)->bool {
        if !self.running() {return false;}
        self.t+=dt;
        if self.melt>=0.0 {self.melt+=dt;self.rise.k=150.0;self.rise.c=24.0;}
        self.rise.t=if self.t<2.6 && self.melt<0.0 {1.0} else {0.0};
        self.look.t=if self.t<0.8 {0.0} else if self.t<1.6 {-1.0} else if self.t<2.3 {0.8} else {0.0};
        self.rise.step(dt);self.look.step(dt);
        if (self.t>2.6 && self.rise.x<0.02) || self.melt>=0.5 {
            self.t= -1.0;return true;
        }
        false
    }
}
// Cache only the body silhouette from the actual icon; the eyes remain animated.
pub fn body_mask(size:usize)->Vec<u8> {
    let svg=include_str!("../icon.svg");let path=svg.split("id=\"drop\" d=\"").nth(1).unwrap().split('"').next().unwrap();
    let nums:Vec<f32>=path.split(|c:char|!c.is_ascii_digit() && c!='.' && c!='-').filter_map(|n|n.parse().ok()).collect();
    let (mut x,mut y)=(nums[0],nums[1]);let mut points=vec![(x,y)];
    for c in nums[2..].as_chunks::<6>().0 {
        for j in 1..=32 {let t=j as f32/32.0;let u=1.0-t;points.push((u*u*u*x+3.0*u*u*t*c[0]+3.0*u*t*t*c[2]+t*t*t*c[4],u*u*u*y+3.0*u*u*t*c[1]+3.0*u*t*t*c[3]+t*t*t*c[5]));}
        x=c[4];y=c[5];
    }
    let sub=size*2;let mut coverage=vec![0u8;size*size];let mut hits=Vec::new();
    for sy in 0..sub {
        let y=(sy as f32+0.5)*64.0/sub as f32;hits.clear();
        for pair in points.windows(2) {let ((ax,ay),(bx,by))=(pair[0],pair[1]);if (ay<=y && by>y)||(by<=y && ay>y) {hits.push(ax+(y-ay)/(by-ay)*(bx-ax));}}
        hits.sort_by(f32::total_cmp);
        for span in hits.as_chunks::<2>().0 {
            let lo=(span[0]*sub as f32/64.0-0.5).ceil().max(0.0) as usize;let hi=(span[1]*sub as f32/64.0-0.5).ceil().min(sub as f32) as usize;
            for sx in lo..hi {coverage[(sy/2)*size+sx/2]+=1;}
        }
    }
    coverage.into_iter().map(|n|(n as u16*255/4) as u8).collect()
}


// A cached signed field lets the mascot fuse into the same ink surface.
pub struct Surface {pub size:usize,field:Vec<f32>}
impl Surface {
    pub fn new(size:usize,mask:&[u8])->Self {
        let mut field=vec![1e6f32;size*size];
        for y in 1..size-1 {for x in 1..size-1 {
            let i=y*size+x;let inside=mask[i]>=128;
            if [i-1,i+1,i-size,i+size].iter().any(|&j|(mask[j]>=128)!=inside) {field[i]=0.5;}
        }}
        for y in 1..size {for x in 1..size-1 {
            let i=y*size+x;field[i]=field[i].min(field[i-1]+1.0).min(field[i-size]+1.0).min(field[i-size-1]+std::f32::consts::SQRT_2).min(field[i-size+1]+std::f32::consts::SQRT_2);
        }}
        for y in (0..size-1).rev() {for x in (1..size-1).rev() {
            let i=y*size+x;field[i]=field[i].min(field[i+1]+1.0).min(field[i+size]+1.0).min(field[i+size-1]+std::f32::consts::SQRT_2).min(field[i+size+1]+std::f32::consts::SQRT_2);
        }}
        for (i,d) in field.iter_mut().enumerate() {if mask[i]>=128 {*d= -*d;}
            if mask[i]>0 && mask[i]<255 {*d=0.5-mask[i] as f32/255.0;}}
        Self {size,field}
    }
    pub fn sample(&self,x:f32,y:f32)->f32 {
        let (ix,iy)=(x.floor() as i32,y.floor() as i32);let (fx,fy)=(x-x.floor(),y-y.floor());
        let get=|x:i32,y:i32|if x>=0 && y>=0 && x<self.size as i32 && y<self.size as i32 {self.field[y as usize*self.size+x as usize]} else {64.0};
        (get(ix,iy)*(1.0-fx)+get(ix+1,iy)*fx)*(1.0-fy)+(get(ix,iy+1)*(1.0-fx)+get(ix+1,iy+1)*fx)*fy
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn threshold_is_quiet_rearmed_with_hysteresis_and_has_a_cooldown() {
        let mut a=Attention::default();assert!(!a.poll(0.74,0.0,true));assert!(!a.poll(0.8,0.0,false));assert!(a.poll(0.75,0.0,true));
        for _ in 0..600 {a.step(1.0/120.0);}assert!(!a.running());assert!(!a.poll(0.9,1000.0,true));
        a.poll(0.69,1001.0,true);assert!(a.poll(0.76,1002.0,true));a.dismiss();
        for _ in 0..100 {a.step(1.0/120.0);}assert!(!a.running());a.poll(0.69,1003.0,true);assert!(!a.poll(0.76,1004.0,true));
    }
    #[test] fn manual_greeting_does_not_restart_or_change_the_ram_policy() {
        let mut a=Attention::default();assert!(a.greet());assert!(!a.greet());assert!(a.armed);assert_eq!(a.next,0.0);
        for _ in 0..600 {a.step(1.0/120.0);}assert!(!a.running());assert!(a.poll(0.8,1.0,true));
        a.stop();let next=a.next;assert!(a.greet());assert!(!a.armed);assert_eq!(a.next,next);
        for _ in 0..600 {a.step(1.0/120.0);}assert!(!a.poll(0.8,1000.0,true));assert!(a.greet());
    }
    #[test] fn cached_surface_has_a_signed_interior_and_an_empty_exterior() {
        let mask=body_mask(64);let field=Surface::new(64,&mask);
        assert!(field.sample(30.0,36.0)< -5.0);assert!(field.sample(4.0,4.0)>0.0);
        assert!(field.sample(-2.0,30.0)>0.0);
    }
    #[test] fn icon_silhouette_is_cached_without_a_background_tile() {
        let pixels=body_mask(64);assert_eq!(pixels.len(),4096);assert_eq!(pixels[0],0);assert_eq!(pixels[36*64+30],255);
    }
}
