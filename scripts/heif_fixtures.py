"""Regenerate HEIF fixtures from our synthetic test chart with Pillow and pillow-heif."""
from pathlib import Path
from PIL import Image, ImageCms
import pillow_heif
pillow_heif.register_heif_opener()
base=Path(__file__).resolve().parents[1]/'codec/tests/data'
im=Image.open(base/'rgb.png')
im.save(base/'rgb.heic',format='HEIF',quality=95,icc_profile=ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes())
im.save(base/'rgb.heif',format='HEIF',quality=94)
buf=bytearray((base/'pq.avif').read_bytes())
pos=buf.index(b'mdat')-4
assert int.from_bytes(buf[pos:pos+4],'big')==len(buf)-pos
buf[pos:pos+4]=bytes(4)
(base/'pq-eof.avif').write_bytes(buf)
# Neutral 10-bit ramps with explicit HEVC transfer characteristics.
from struct import pack
from io import BytesIO
hdr=base.parent/'hdr'
hdr.mkdir(exist_ok=True)
ramp=b''.join(pack('<HHH',*([round(65535*x/95)]*3)) for x in range(96))*64
for transfer,name in [(16,'pq.heic'),(18,'hlg.heif')]:
    heif=pillow_heif.from_bytes('RGB;16',(96,64),ramp)
    heif.save(hdr/name,quality=98,bit_depth=10,save_nclx_profile=True,
              color_primaries=9,transfer_characteristics=transfer,matrix_coefficients=9,full_range_flag=1)

# Construct a small ISO tmap fixture with identical coding parameters on
# the primary and gain images, both at 96 x 64. It multiplies white by four.
def box(kind,body):
    return pack('>I',len(body)+8)+kind+body
def full(kind,body):
    return box(kind,bytes(4)+body)
def encoded(y):
    out=BytesIO()
    heif=pillow_heif.from_bytes('RGB',(96,64),bytes([y])*96*64*3)
    heif.save(out,quality=100,save_nclx_profile=True,color_primaries=1,
              transfer_characteristics=13,matrix_coefficients=1,full_range_flag=1)
    return out.getvalue()
main=encoded(220)
gain=encoded(255)
def part(data,key):
    pos=data.index(key)-4
    return data[pos:pos+int.from_bytes(data[pos:pos+4],'big')]
assert part(main,b'hvcC')==part(gain,b'hvcC')
payloads=[part(main,b'mdat')[8:],part(gain,b'mdat')[8:],
          bytes([0,0,0,0,0,64])+b''.join(pack('>II',v,1) for v in [0,2,0,2,1,0,0])]
ftyp=part(main,b'ftyp')
def meta(offset):
    loc=bytearray(b'\x44\x00\x00\x03')
    info=bytearray(b'\x00\x03')
    for i,payload in enumerate(payloads,1):
        loc.extend(pack('>HHHII',i,0,1,offset,len(payload)))
        offset+=len(payload)
        info.extend(box(b'infe',pack('>IHH',2<<24,i,0)+(b'tmap' if i==3 else b'hvc1')+b'\0'))
    refs=full(b'iref',box(b'dimg',pack('>HHHH',3,2,1,2)))
    props=box(b'ipco',b''.join(part(main,k) for k in [b'hvcC',b'colr',b'ispe',b'pixi']))
    links=full(b'ipma',pack('>I',3)+b''.join(pack('>H',n)+bytes([4,129,2,3,4]) for n in [1,2])+bytes([0,3,1,3]))
    return full(b'meta',part(main,b'hdlr')+part(main,b'pitm')+full(b'iloc',loc)+full(b'iinf',info)+refs+box(b'iprp',props+links))
(hdr/'iso.heic').write_bytes(ftyp+meta(len(ftyp)+len(meta(0))+8)+box(b'mdat',b''.join(payloads)))
