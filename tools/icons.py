from pathlib import Path
import resvg_py,io
from PIL import Image
for name in ('app','md'):
    path = Path("assets")/name
    image=Image.open(io.BytesIO(resvg_py.svg_to_bytes(svg_string=path.with_suffix('.svg').read_text(),width=1024,height=1024))).convert('RGBA')
    image.resize((512,512),Image.Resampling.LANCZOS).save(path.with_suffix('.png'))
    image.save(path.with_suffix('.ico'),sizes=[(x,x) for x in (16,20,24,28,32,40,48,56,60,64,72,80,96,128,256)])

