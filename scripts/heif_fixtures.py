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