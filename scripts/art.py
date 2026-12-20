from pathlib import Path
from PIL import Image
import resvg_py,io,math,random
root=Path(__file__).resolve().parents[1]/'assets'
def render(name,size):
    return Image.open(io.BytesIO(resvg_py.svg_to_bytes(svg_string=(root/(name+'.svg')).read_text(),width=size))).convert('RGBA')
icon=render('icon',512)
icon.save(root/'icon.png')
icon.save(root/'icon.ico',sizes=[(s,s) for s in [16,20,24,28,32,40,48,56,60,64,72,80,96,128,256]])
random.seed(61)
svg="""<svg xmlns="http://www.w3.org/2000/svg" width="400" height="232" viewBox="0 0 400 232"><defs>
<linearGradient id="sky" x2="0" y2="1"><stop stop-color="#246580"/><stop offset=".45" stop-color="#79cdb8"/><stop offset=".68" stop-color="#ffdfad"/><stop offset="1" stop-color="#158896"/></linearGradient>
<linearGradient id="rim" x2=".35" y2="1"><stop stop-color="#d0fff5"/><stop offset="1" stop-color="#51797a"/></linearGradient>
<clipPath id="clip"><rect x="80" y="39" width="240" height="164" rx="12"/></clipPath></defs>
<g transform="rotate(-12 200 128)"><rect x="77" y="31" width="242" height="164" rx="14" fill="#365457" stroke="#79ada7" stroke-width="1.5"/></g>
<g transform="rotate(10 200 128)"><rect x="80" y="32" width="242" height="164" rx="14" fill="#335b63" stroke="#88baba" stroke-width="1.5"/></g>
<g clip-path="url(#clip)"><rect x="80" y="39" width="240" height="164" fill="url(#sky)"/>"""
for i in range(55):
    svg+=f'<circle cx="{random.randint(80,320)}" cy="{random.randint(38,98)}" r="{random.random()*.85:.2f}" fill="white" opacity=".65"/>'
svg+='<circle cx="236" cy="97" r="29" fill="#ffdf9d" opacity=".22"/><circle cx="236" cy="97" r="23" fill="#fff0bf"/>'
for i,color in enumerate(['#88b7a7','#4d9593','#277f82','#155569']):
    y=102+i*13
    points=[]
    delta=0
    for x in range(78,325,2):
        delta=.82*delta+random.gauss(0,1.8)
        h=y+math.sin(x*.046+i*1.8)*12+delta
        if i>1:h-=abs(207-x)*.26-21
        points.append(f'{x},{h:.1f}')
    svg+=f'<polygon fill="{color}" points="78,157 {" ".join(points)} 324,157"/>'
svg+='<path fill="#94d1b6" d="M80 151H320V155H80Z"/>'
for i in range(95):
    x=random.randint(80,320)
    y=random.randint(154,202)
    svg+=f'<rect x="{x}" y="{y}" width="{random.randint(6,36)}" height="1" rx=".5" fill="{random.choice(["#a9e8ce","#077388"])}" opacity=".42"/>'
for i in range(25):
    y=152+1.8*i
    svg+=f'<rect x="{236-random.randint(5,20)}" y="{y}" width="{random.randint(9,27)}" height="1.3" rx="1" fill="#fff0bf" opacity=".8"/>'
for start,end,color in [(80,180,'#185865'),(268,321,'#124c58'),(80,154,'#0a3744')]:
    for x in range(start,end,3):
        y=194-abs(x-220)*.16+(15 if end==154 else 0)
        h=random.uniform(.12,.56)*abs(x-220)
        svg+=f'<path fill="{color}" d="M{x} {y-h}l-5 {h*.57}h2l-6 {h*.43}v40h18v-40l-6 {-h*.43}h2Z"/>'
svg+='''</g><rect x="80" y="39" width="240" height="164" rx="12" fill="none" stroke="url(#rim)" stroke-width="2"/>
<path fill="#75e3c2" d="M355 44q0 14-13 15 13 1 13 15 1-14 14-15-13-1-14-15M47 151q0 9-9 10 9 0 9 9 1-9 10-9-9-1-10-10"/>
<circle cx="65" cy="60" r="3" fill="#ecc98f"/><circle cx="357" cy="158" r="2.5" fill="#8cccc5"/></svg>'''
(root/'welcome.svg').write_text(svg)
render('welcome',1200).save(root/'welcome.png')