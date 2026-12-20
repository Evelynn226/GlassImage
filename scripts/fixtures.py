from PIL import Image, ImageCms
import os,struct,subprocess,zlib
from pathlib import Path
os.chdir(Path(__file__).resolve().parents[1]/'codec/tests/data')
w,h=128,96
im=Image.new("RGB",(w,h),(128,64,32))
im.paste((25,80,180),(64,0,128,96))
im.paste((248,237,204),(24,60,104,96))
for ext in ['jpg','gif','webp','tif','bmp','png']:
    im.save('rgb.'+ext)
for name,prim,trc in [('hlg.png',9,18),('p3.png',12,13)]:
    src=Path('rgb.png').read_bytes()
    chunk=b'cICP'+bytes([prim,trc,0,1])
    Path(name).write_bytes(src[:33]+(4).to_bytes(4,'big')+chunk+zlib.crc32(chunk).to_bytes(4,'big')+src[33:])
im.save('icc.jpg',icc_profile=ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes())
ex=Image.Exif()
ex[274]=6
im.save('exif.jpg',exif=ex)
def fmt(f,*a):return struct.pack('>'+f,*a)
for ver in [1,2]:
    data=b'8BPS'+fmt('H6xHIIHH',ver,3,h,w,8,3)+bytes(8+4*ver)
    if ver==2:
        data+=fmt('H',1)+fmt('I',129)*(3*h)
        for channel in im.split():
            pixels=channel.tobytes()
            for row in range(h):data+=b'\x7f'+pixels[w*row:w*row+w]
    else:
        data+=fmt('H',2)+zlib.compress(b''.join(c.tobytes() for c in im.split()))
    Path('rgb.psd' if ver==1 else 'rgb.psb').write_bytes(data)
hdr=b'#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 96 +X 128\n'
for y in range(96):
    hdr+=bytes([2,2,0,128])+b''.join(bytes([192,v,192,v]) for v in [128,128,128])+bytes([192,129,192,132])
Path("test.hdr").write_bytes(hdr)
def encode(out,*options):
    subprocess.run(["ffmpeg","-loglevel","error","-y","-i","rgb.png","-frames:v","1",*options,out],check=True)
encode("rgb.jxl","-c:v","libjxl","-distance","0")
encode("rgb.avif","-c:v","libaom-av1","-pix_fmt","yuv444p","-cpu-used","6","-crf","10")
encode("pq.avif","-vf","scale=out_color_matrix=bt2020,format=yuv444p10le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc","-c:v","libaom-av1","-pix_fmt","yuv444p10le","-color_primaries","bt2020","-color_trc","smpte2084","-colorspace","bt2020nc","-crf","10","-cpu-used","6")
encode("rgb.exr","-pix_fmt","gbrpf32le")
