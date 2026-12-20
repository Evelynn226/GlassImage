"""Build distribution archives after cargo build --release --workspace --locked."""
from pathlib import Path
import hashlib, json, shutil, subprocess, os, zipfile
root=Path(__file__).resolve().parents[1]
os.chdir(root)
out=root/'dist'
out.mkdir(exist_ok=True)
build=Path(os.environ.get('CARGO_TARGET_DIR',root/'target'))/'release'
meta=json.loads(subprocess.check_output(['cargo','metadata','--format-version','1','--locked','--offline','--filter-platform','x86_64-pc-windows-msvc']))
pkgs=meta['packages']
licenses={}
notice=['GlassImage 0.1.3 • Third-party software',
        'rf-glass at https://github.com/gelenmedya/rustyfiles/tree/ef1bb6a6e28c8a36db47745cf823df3bd2cbafc5/crates/rf-glass',
        'avif-decode 3.0.0 has local modifications for metadata, limits and the portable decoder.',
        'The unmodified MPL-2.0 source for avif-parse 2.1.0 is available from https://crates.io/api/v1/crates/avif-parse/2.1.0/download',
        'The following list includes build-time dependencies and all license alternatives shipped in the crate packages.\n']
for p in pkgs:
    if p['license'] is None:continue
    name=p['name']
    path=Path(p['manifest_path']).parent
    alt={'atomig-macro':'atomig','alloc-stdlib':'alloc-no-stdlib'}.get(name)
    if alt:path=Path(next(q for q in pkgs if q['name']==alt)['manifest_path']).parent
    files=sorted(f for f in path.iterdir() if f.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE')) and f.is_file())
    if name=='rf-glass':files=[root/'assets/rf-glass-LICENSE']
    ids=[]
    for f in files:
        text=f.read_text('utf8',errors='replace').strip()
        if text not in licenses:licenses[text]=len(licenses)+1
        ids.append(str(licenses[text]))
    assert ids, name
    notice.append(f"{name} {p['version']} | {p['license']} | {p['repository'] or ''} | texts {', '.join(ids)}")
for text,idx in licenses.items():
    notice.append(f'\n\n======== {idx} ========\n{text}')
(root/'THIRD-PARTY.txt').write_text('\n'.join(notice),encoding='utf8')
installer=out/'GlassImage-0.1.3-Setup-x64.exe'
shutil.copyfile(build/'GlassImageSetup.exe',installer)
members={'GlassImage.exe':build/'GlassImage.exe','glass_thumb.dll':build/'glass_thumb.dll','使用说明.md':root/'docs/guide.zh-CN.md','THIRD-PARTY.txt':root/'THIRD-PARTY.txt'}
with zipfile.ZipFile(installer,'a',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
    for name,f in members.items():z.write(f,name)
with zipfile.ZipFile(installer) as z:
    assert z.testzip() is None and set(z.namelist())==set(members)
    for name,f in members.items():assert z.read(name)==f.read_bytes()
child=subprocess.Popen([installer,'--verify'])
assert child.wait(timeout=60)==0
extracted=Path(os.environ['TEMP'])/f'GlassImage-payload-{child.pid}'
for name,f in members.items():assert (extracted/name).read_bytes()==f.read_bytes()
subprocess.run(['python',root/'scripts/check_dll.py',extracted/'glass_thumb.dll'],check=True)
subprocess.run([extracted/'GlassImage.exe','--snapshot',out/'home.png'],check=True,timeout=30)
subprocess.run([extracted/'GlassImage.exe','--snapshot',out/'panel.png','--settings'],check=True,timeout=30)
for flag in ['appearance','fonts']:
    subprocess.run([extracted/'GlassImage.exe','--snapshot',out/(flag+'.png'),'--'+flag],check=True,timeout=30)
for name in members:(extracted/name).unlink()
extracted.rmdir()
source=out/'GlassImage-0.1.3-source.zip'
files=[Path(n) for n in ['Cargo.toml','Cargo.lock','build.rs','README.md','THIRD-PARTY.txt','.gitignore']]
for directory in ['src','assets','docs','scripts','codec','thumb','setup','vendor']:
    files.extend(sorted(f for f in Path(directory).rglob('*') if f.is_file() and '__pycache__' not in f.parts))
with zipfile.ZipFile(source,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
    for f in files:z.write(f,Path('GlassImage')/f)
with zipfile.ZipFile(source) as z:
    assert z.testzip() is None
    for f in files:assert z.read('GlassImage/'+f.as_posix())==f.read_bytes()
print('Source files',len(files))
hashes=[]
for f in [installer,source]:
    print(f.name,f.stat().st_size)
    hashes.append(hashlib.sha256(f.read_bytes()).hexdigest()+'  '+f.name)
(out/'SHA256SUMS.txt').write_text('\n'.join(hashes)+'\n',encoding='ascii')
