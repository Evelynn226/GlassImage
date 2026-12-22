"""Original cover art and raster-only PDF fixtures. Run at the repository root."""
from PIL import Image,ImageDraw,ImageFont
import random, math
import numpy as np
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
random.seed(888)
rng=np.random.default_rng(123)
def font(px,name='msyh'):
    return ImageFont.truetype('C:/Windows/Fonts/'+name+('.ttc' if name.startswith('msyh') else '.ttf'),px)
def rgb(s):return np.array(list(bytes.fromhex(s)))
def noise(im,s=4):
    a=np.array(im).astype(float)
    a+=rng.normal(0,s,(*a.shape[:2],1))
    return Image.fromarray(a.clip(0,255).astype('uint8'))
def sky(w,h,c1,c2):
    return Image.fromarray(np.repeat(np.linspace(rgb(c1),rgb(c2),h)[:,None,:],w,axis=1).astype('uint8'))
def lake():
    w,h=2400,620
    im=sky(w,h,'225359','c1dfcb')
    d=ImageDraw.Draw(im,'RGBA')
    for r in range(340,85,-4):
        d.ellipse((1730-r,191-r,1730+r,191+r),(255,240,192,3))
    d.ellipse((1645,106,1815,276),'#feecc2')
    for layer,c in enumerate(['91bbae','6d9d96','477e7b','295e61','133e47','0c303a']):
        y=np.array([0,1,2,3,4,5,6,7,8,9,10])*w/10
        points=np.array([[160,120,240,100,216,90,234,281,191,80,220],
                         [28,140,70,100,40,170,145,340,299,149,44],
                         [90,220,160,170,240,208,306,387,348,210,180],
                         [190,155,238,206,184,300,380,441,383,291,105],
                         [240,110,222,177,256,384,434,460,416,355,259],
                         [183,278,200,264,402,433,513,488,513,400,304]])[layer]
        v=np.interp(range(w),y,points)
        for step in [100,50,20,10,4,2]:
            v+=np.interp(range(w),np.arange(0,w+step,step),rng.normal(0,step**.68,1+w//step))
        d.polygon([(0,h),*enumerate(v),(w,h)],'#'+c)
        if layer>=3:
            for x in range(0,w,random.randint(2,4)):
                if v[x]>430:continue
                ht=random.uniform(.15,1)*(layer-2)**2*6
                d.polygon([(x-ht*.17,v[x]+7),(x,v[x]-ht),(x+ht*.17,v[x]+7)],'#'+c)
        if layer<5:
            for i in range(120):
                a=int((i/120)**1.8*55)
                d.line((0,326+i,w,326+i),(191,222,205,a))
    im.paste(sky(w,181,'83b4a8','1c5056'),(0,439))
    d=ImageDraw.Draw(im,'RGBA')
    for i in range(1800):
        x=random.randint(0,w);y=random.randint(439,h)
        d.line((x,y,x+random.randrange(4,109),y),(6,53,63,random.randint(4,41)),random.randint(1,3))
    for i in range(200):
        y=random.randint(440,590);x=1730+random.gauss(0,(y-400)*.48)
        d.line((x-10,y,x+random.randrange(1,30),y),(255,242,186,random.randrange(10,100)),2)
    for i in range(11):
        x=random.randint(1340,1620);y=random.randint(94,204);s=random.randint(5,14)
        d.line((x-s,y-3,x-4,y-3,x,y+2,x+s*.55,y-5,x+s,y-6),'#153435',2)
    d.polygon([(1828,520),(1990,518),(1962,532),(1862,533)],'#122e34')
    d.polygon([(1874,521),(1884,499),(1928,499),(1944,520)],'#14343b')
    d.rectangle((1887,504,1899,513),'#ffc768')
    d.line((1953,518,1953,456),'#1b3738',3)
    d.polygon([(1950,459),(1910,494),(1948,497)],'#f7d79a')
    return noise(im,5)
im=lake()
im.save('assets/lake.jpg',quality=92)
def title(im,zh,en,color='white'):
    d=ImageDraw.Draw(im)
    d.text((400,147),zh,color,font(88,'msyhbd'),anchor='mm')
    d.text((400,246),en,color,font(27),anchor='mm')
    d.line((360,323,440,323),color,4)
    return im
cover=sky(800,1120,'0d2e38','225359')
cover.paste(im.crop((1220,0,2150,620)).resize((800,620)),(0,500))
cover=title(cover,'渡 口 与 灯','T H E   F E R R Y   L I G H T')
from io import BytesIO
def makebook(name,cover,chapters=None):
    png=BytesIO();cover.save(png,format='PNG')
    with ZipFile('tools/渡口与灯.epub') as src,ZipFile('tests/fixtures/'+name+'.epub','w') as out:
        for f in src.namelist():
            b=src.read(f)
            if f.endswith('.png'):b=png.getvalue()
            else:
                t=b.decode().replace('书页示例','GlassReader')
                if chapters:
                    t=t.replace('渡口与灯',name).replace('b82ab8bd','fe130a1c').replace('渡口的早晨','月亮升起时').replace('山里的灯','寻找北极星')
                    if f.endswith(('river.xhtml','night.xhtml')):
                        i=int('night' in f)
                        t=t.split('<body>')[0]+'<body><h2>'+['月亮升起时','寻找北极星'][i]+'</h2>'+''.join('<p>'+p+'</p>' for p in chapters[i])+'</body></html>'
                b=t.encode()
            out.writestr(f,b,compress_type=0 if f=='mimetype' else ZIP_DEFLATED)
makebook('渡口与灯',cover)
im=sky(800,1120,'152040','674d85')
d=ImageDraw.Draw(im,'RGBA')
for i in range(1100):
    x=random.randint(0,800);y=random.randint(0,1120);r=random.choice([1,1,1,2,3])
    d.ellipse((x-r,y-r,x+r,y+r),(240,235,222,random.randint(50,225)))
for r in (190,257,311,350,365):
    d.ellipse((400-r,750-r,400+r,750+r),None,'#dfcba3',1)
d.ellipse((258,608,542,892),'#f2ce9b')
d.ellipse((308,583,552,827),'#373260')
for x,y in [(143,750),(620,530),(400,400),(657,750),(400,1007)]:
    d.polygon((x-15,y,x-4,y-5,x,y-26,x+4,y-5,x+15,y,x+4,y+5,x,y+26,x-4,y+5),'#fbeec3')
makebook('夜空漫游',title(noise(im),'夜 空 漫 游','A   N I G H T   S K Y   G U I D E','#ffe1b0'),[
['把灯关掉，沿着河堤向东走。走过第三盏路灯，你会看见月亮从两幢楼之间升起。','天边的月亮似乎格外大。试着伸直手臂，用小指盖住它。两小时以后，在高处再做一遍。两次月亮占去的指甲面积，几乎是一样的。','看月亮不必等到满月。在半月的明暗交界处，阳光贴着地面掠过，环形山投下长长的影子。用一副普通的双筒望远镜，就能分辨月面的起伏。','带一本小册子，每晚在同一时间画下月亮的位置。记得在纸上留下地平线，标出远处屋顶的轮廓。过几天，把画叠在一起。','如果今晚看不见月亮，也请记下云的颜色。'],
['先找到北斗七星。它像一把巨大的勺子，四颗星组成勺身，另外三颗勾出弯曲的柄。','从勺口的天璇向天枢连一条线，再沿这个方向延长大约五倍，就到了北极星附近。','它比周围许多星星都暗。你能认出它，是因为一夜之间，别的星辰都围着它转。']])
im=sky(800,1120,'f1e7cd','fbc984');d=ImageDraw.Draw(im)
d.ellipse((240,410,560,730),'#ea784c')
for i,c in enumerate(['#e7a464','#cf7246','#984736','#542d31']):
    v=[(x,650+i*108+95*math.sin(x/195+i*2)) for x in range(800)]
    d.polygon([(0,1120),*v,(800,1120)],c)
im=title(noise(im),'旷野来信','L E T T E R S   F R O M   A F A R','#482e27')
pages=[im.resize((1200,1680))]
for i,lines in enumerate([['风从沙丘的另一边吹来','在天亮之前，我们沿着河床出发。','太阳升起来的时候，远处的山变成了金色。','中文识别测试  12345','GlassReader  Morning Light'],['A letter from the desert','The morning light crossed the sand.','We walked along a quiet river.','English recognition test 12345'],['归途','傍晚，风把来时的脚印一一抚平。','我把这封信夹在书里，等你来读。','See you in spring.']]):
    p=Image.new('RGB',(1200,1680),'#fffcf7');d=ImageDraw.Draw(p)
    d.text((100,100),'GLASSREADER     /     0'+str(i+2),'#984736',font(28))
    for j,line in enumerate(lines):
        d.text((100,300+j*160),line,'#28232a',font(62 if not j else 47,'msyhbd' if not j else 'msyh'))
    pages.append(p)
pages[0].save('tests/fixtures/旷野来信.pdf',save_all=True,append_images=pages[1:],resolution=144.,quality=94)

