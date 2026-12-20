"""Deterministic 4K color / zoom sample. Requires numpy and Pillow."""
from PIL import Image,ImageDraw,ImageFilter
from pathlib import Path
import numpy as np
rng=np.random.default_rng(276)
w,h=3840,2160
x=np.linspace(0,1,w,dtype='f')
y=np.linspace(0,1,h,dtype='f')[:,None]
def curve(n):
    return np.interp(x,np.linspace(0,1,n),rng.normal(0,1,n)).astype('f')
def field(a,b):
    return np.asarray(Image.fromarray(rng.standard_normal((a,b),dtype='f')).resize((w,h),Image.Resampling.BICUBIC))
def gradient(ys,cs):
    return np.stack([np.interp(y,ys,c) for c in zip(*cs)],axis=-1).astype('f')
base=gradient([0,.28,.47,.6,.65,1],[(12,31,72),(90,87,146),(255,145,131),(255,201,150),(193,131,124),(10,28,52)])
d=((x-.65)**2+((y-.455)*h/w)**2)**.5
sky=base+np.exp(-d[:,:,None]*8)*np.array([113,48,1],dtype='f')
noise=sum(field(18*2**i,6*2**i)*.52**i for i in range(7))
sky+=np.clip(noise-.23,0,1.8)[:,:,None]*np.exp(-((y-.27)/.21)**2)[:,:,None]*np.array([32.,17.,13.],dtype='f')
sky[d<.034]=[255,247,209]
for i in range(6):
    a=.44+.041*i
    m=curve(7+i*3)*.036+sum(curve(28*2**k)*.015*.61**k for k in range(8))
    ridge=a+m-(abs(x-.62)**1.7)*.38+np.exp(-((x-.65)/.091)**2)*.09
    tone=np.array([[206,119,126],[165,94,116],[111,74,111],[68,61,100],[35,47,77],[15,34,56]][i],dtype='f')
    k=y-ridge
    color=tone+np.clip(k*5,0,1)[:,:,None]*np.array([58,23,27],dtype='f')
    color+=13*np.maximum(0,noise)[:,:,None]*np.clip(k*2,0,1)[:,:,None]
    if i>2:
        k+=(rng.random(w)*.004*(i-2)).astype('f')
    sky=np.where((k>=0)[:,:,None],color,sky)
shore=1364
water=sky.copy()
m=field(500,42)+field(990,100)*.56+field(600,20)*.32
for j in range(shore,h):
    t=(j-shore)/(h-shore)
    idx=(shore-(j-shore)*.92+(2+22*t)*m[j]).astype(int).clip(0,shore-1)
    water[j]=sky[idx,np.arange(w)]*(.92-.46*t)+[0,4,11]
    shine=(abs(x-.65)<(.015+.038*t))&(m[j]>1.5*t+.2)
    water[j][shine]+=[55,42,17]
water+=rng.normal(0,1.8,(h,w,1)).astype('f')
im=Image.fromarray(water.clip(0,255).astype('uint8'))
draw=ImageDraw.Draw(im)
for side in [0,1]:
    for i in range(2):
        length=(1230 if side==0 else 840)-i*190
        col=[(13,34,49),(8,20,34)][i]
        edge=curve(150)*14+curve(14)*56
        for j in range(length):
            xx=w-1-j if side else j
            top=1580+210*i+int(180*(1-j/length)+edge[xx])
            draw.line((xx,top,xx,h),fill=col,width=3)
            if rng.random()>.12:continue
            size=int(rng.uniform(12,620)*(1-j/length)**1.6)
            for b in range(0,size,4):
                r=int((.14*b+1)*rng.uniform(.3,1))
                yy=top-size+b
                draw.line((xx-r,yy+int(.24*r),xx,yy,xx+r,yy+int(.24*r)),fill=col,width=5)
        draw.polygon([(w-1 if side else 0,1730+i*210),(w-1-length if side else length,1580+i*210),(w-1-length-410 if side else length+410,1820+i*210),(w-1-length-740 if side else length+740,h),(w-1 if side else 0,h)],fill=col)
dest=Path(__file__).resolve().parents[1]/'target'/'暮色山湖.jpg'
im.save(dest,quality=94,subsampling=0)