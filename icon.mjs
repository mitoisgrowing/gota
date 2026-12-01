// Rasterize the cubic silhouette in icon.svg, with 8x supersampling.
// No dependencies. Run: node icon.mjs
import fs from 'node:fs';
import zlib from 'node:zlib';
const root = new URL('.', import.meta.url);
const source = fs.readFileSync(new URL('icon.svg', root), 'utf8');
const path = source.match(/id="drop" d="([^"]+)"/)[1];
const nums = path.match(/-?\d+(?:\.\d+)?/g).map(Number);
let x=nums[0], y=nums[1];
const points=[[x,y]];
for(let k=2;k<nums.length;k+=6){
  const [ax,ay,bx,by,cx,cy]=nums.slice(k,k+6);
  for(let j=1;j<=48;j++){
    const t=j/48,u=1-t;
    points.push([u*u*u*x+3*u*u*t*ax+3*u*t*t*bx+t*t*t*cx,u*u*u*y+3*u*u*t*ay+3*u*t*t*by+t*t*t*cy]);
  }
  x=cx;y=cy;
}
function crc(b){let c=0xffffffff;for(const v of b){c^=v;for(let i=0;i<8;i++)c=(c>>>1)^((c&1)?0xedb88320:0)}return(c^0xffffffff)>>>0}
function chunk(t,b){const type=Buffer.from(t),n=Buffer.alloc(4),c=Buffer.alloc(4);n.writeUInt32BE(b.length);c.writeUInt32BE(crc(Buffer.concat([type,b])));return Buffer.concat([n,type,b,c])}
const eyeShapes=[[26.5,35.5,3.4,5.4,-9],[37,34.5,3.6,5.9,8]].map(([x,y,rx,ry,a])=>[x,y,rx,ry,Math.cos(a*Math.PI/180),Math.sin(a*Math.PI/180)]);
function png(size){
  const aa=8,sub=size*aa,tiles=new Uint16Array(size*size),drops=new Uint16Array(size*size),eyes=new Uint16Array(size*size);
  for(let sy=0;sy<sub;sy++){
    const y=(sy+.5)*64/sub, row=Math.floor(sy/aa)*size, hits=[];
    for(let j=0;j<points.length-1;j++){
      const [ax,ay]=points[j],[bx,by]=points[j+1];
      if((ay<=y&&by>y)||(by<=y&&ay>y))hits.push(ax+(y-ay)/(by-ay)*(bx-ax));
    }
    hits.sort((a,b)=>a-b);
    for(let sx=0;sx<sub;sx++){
      const x=(sx+.5)*64/sub,qx=Math.abs(x-32)-14,qy=Math.abs(y-32)-14;
      const inside=Math.hypot(Math.max(qx,0),Math.max(qy,0))+Math.min(Math.max(qx,qy),0)<=16;
      if(inside)tiles[row+Math.floor(sx/aa)]++;
      for(const [cx,cy,rx,ry,cos,sin] of eyeShapes) {
        const dx=x-cx,dy=y-cy;
        if(((dx*cos+dy*sin)/rx)**2+((-dx*sin+dy*cos)/ry)**2<=1)eyes[row+Math.floor(sx/aa)]++;
      }
    }
    for(let j=0;j<hits.length;j+=2){
      const lo=Math.max(0,Math.ceil(hits[j]*sub/64-.5)),hi=Math.min(sub,Math.ceil(hits[j+1]*sub/64-.5));
      for(let sx=lo;sx<hi;sx++)drops[row+Math.floor(sx/aa)]++;
    }
  }
  const raw=Buffer.alloc((size*4+1)*size);
  const coverage=(x,y)=>x>=0&&y>=0&&x<size&&y<size?drops[y*size+x]/(aa*aa):0;
  for(let y=0;y<size;y++)for(let x=0;x<size;x++){
    const i=y*size+x,p=y*(size*4+1)+1+x*4,ratio=tiles[i]?Math.min(1,drops[i]/tiles[i]):0;
    const X=(x+.5)*64/size,Y=(y+.5)*64/size,t=Math.max(0,Math.min(1,(Y-2)/60));
    let shadow=0,weight=0;const radius=Math.max(1,Math.round(size*1.7/64)),dy=Math.round(size*2/64);
    for(let oy=-radius;oy<=radius;oy++)for(let ox=-radius;ox<=radius;ox++){
      const w=Math.exp(-(ox*ox+oy*oy)/(radius*radius));shadow+=coverage(x+ox,y+oy-dy)*w;weight+=w;
    }
    shadow=shadow/weight*.25;
    const soft=Math.exp(-((X-25)**2+(Y-23)**2)/190)*.12;
    const top=[250,250,250],bottom=[215,215,215],darkTop=[20,20,20],darkBottom=[5,5,5];
    for(let c=0;c<3;c++){
      const tile=(top[c]+(bottom[c]-top[c])*t)*(1-shadow);
      const drop=darkTop[c]+(darkBottom[c]-darkTop[c])*t+soft*(130-darkTop[c]);
      const eye=tiles[i]?Math.min(1,eyes[i]/tiles[i]):0;
      raw[p+c]=Math.round((tile*(1-ratio)+drop*ratio)*(1-eye)+250*eye);
    }
    raw[p+3]=Math.round(tiles[i]/(aa*aa)*255);
  }
  const hdr=Buffer.alloc(13);hdr.writeUInt32BE(size);hdr.writeUInt32BE(size,4);hdr[8]=8;hdr[9]=6;
  return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),chunk('IHDR',hdr),chunk('IDAT',zlib.deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);
}
const sizes=[16,20,24,32,48,64,128,256],images=sizes.map(png),header=Buffer.alloc(6+sizes.length*16);
header.writeUInt16LE(1,2);header.writeUInt16LE(sizes.length,4);let offset=header.length;
for(let i=0;i<sizes.length;i++){
  const p=6+i*16;header[p]=header[p+1]=sizes[i]%256;header.writeUInt16LE(1,p+4);header.writeUInt16LE(32,p+6);header.writeUInt32LE(images[i].length,p+8);header.writeUInt32LE(offset,p+12);offset+=images[i].length;
}
fs.writeFileSync(new URL('gota.ico',root),Buffer.concat([header,...images]));
fs.mkdirSync(new URL('target/icon-review/',root),{recursive:true});
for(let i=0;i<sizes.length;i++)fs.writeFileSync(new URL('target/icon-review/'+sizes[i]+'.png',root),images[i]);
fs.writeFileSync(new URL('target/icon-review/512.png',root),png(512));
console.log('Generated gota.ico: '+offset+' bytes, '+sizes.length+' sizes.');
