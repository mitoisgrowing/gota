// A single cohesive bridge. Thickness decreases with stretch; no strand lattice or per-frame allocation.
#[derive(Clone,Copy)]
pub struct Bridge {points:[(f32,f32,f32);13],pub bounds:[f32;4]}
impl Bridge {
    pub fn new(root:(f32,f32),tip:(f32,f32),normal:(f32,f32),bend:(f32,f32),width:[f32;4])->Self {
        let length=(tip.0-root.0).hypot(tip.1-root.1).max(0.01);
        let limit=length*0.2;let bend_length=bend.0.hypot(bend.1).max(limit.max(0.001));
        let bend=(bend.0*limit/bend_length,bend.1*limit/bend_length);
        let c1=(root.0+normal.0*length*0.35,root.1+normal.1*length*0.35);
        let c2=(tip.0-(tip.0-root.0)*0.2+bend.0,tip.1-(tip.1-root.1)*0.2+bend.1);
        let points=std::array::from_fn(|i| {
            let t=i as f32/12.0;let u=1.0-t;
            let radius=(width[0]*u.powi(4)+width[1]*t.powi(4)+width[2]*16.0*u*u*t*t)*(1.0-(1.0-width[3])*4.0*u*t);
            (u*u*u*root.0+3.0*u*u*t*c1.0+3.0*u*t*t*c2.0+t*t*t*tip.0,u*u*u*root.1+3.0*u*u*t*c1.1+3.0*u*t*t*c2.1+t*t*t*tip.1,radius.max(0.0))
        });
        let bounds=points.iter().fold([f32::INFINITY,f32::INFINITY,f32::NEG_INFINITY,f32::NEG_INFINITY],|b,p|[b[0].min(p.0-p.2-1.0),b[1].min(p.1-p.2-1.0),b[2].max(p.0+p.2+1.0),b[3].max(p.1+p.2+1.0)]);
        Self {points,bounds}
    }
    pub fn distance(&self,x:f32,y:f32)->f32 {
        if x<self.bounds[0] || y<self.bounds[1] || x>self.bounds[2] || y>self.bounds[3] {return 1e6;}
        let mut distance=1e6f32;
        for pair in self.points.windows(2) {
            let (a,b)=(pair[0],pair[1]);let (dx,dy)=(b.0-a.0,b.1-a.1);
            let radius=a.2.max(b.2)+1.0;
            if x<a.0.min(b.0)-radius || x>a.0.max(b.0)+radius || y<a.1.min(b.1)-radius || y>a.1.max(b.1)+radius {continue;}
            let t=(((x-a.0)*dx+(y-a.1)*dy)/(dx*dx+dy*dy).max(0.0001)).clamp(0.0,1.0);
            distance=distance.min((x-a.0-t*dx).hypot(y-a.1-t*dy)-(a.2+(b.2-a.2)*t));
        }distance
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn one_bridge_has_a_thin_waist_and_no_bulbs_at_sample_boundaries() {
        let bridge=Bridge::new((0.0,0.0),(40.0,0.0),(1.0,0.0),(0.0,0.0),[8.0,2.0,0.8,1.0]);
        assert!(bridge.distance(20.0,0.0)<0.0);assert!(bridge.distance(20.0,4.0)>0.0);
        assert!(bridge.distance(200.0,0.0)>1000.0);
        let pinched=Bridge::new((0.0,0.0),(40.0,0.0),(1.0,0.0),(0.0,0.0),[8.0,2.0,0.05,0.02]);
        assert!(pinched.distance(20.0,0.3)>0.0);
    }
}
