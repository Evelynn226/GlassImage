"""Exercise the exported COM class factory without modifying the Windows shell."""
from ctypes import WINFUNCTYPE, WinDLL,byref,c_uint32,c_void_p,c_long,POINTER,cast,c_int,create_string_buffer
from pathlib import Path
import uuid,sys
P=c_void_p
U=c_uint32
def guid(v):return create_string_buffer(uuid.UUID(v).bytes_le)
def call(obj,i,*args):
    fn=cast(obj,POINTER(POINTER(P))).contents[i]
    hr=WINFUNCTYPE(c_long,P,*([P]*len(args)))(fn)(obj,*args)
    assert hr>=0,(i,hex(hr & 0xffffffff))
dll=WinDLL(str(Path(sys.argv[1]).resolve()))
s=WinDLL("shlwapi")
s.SHCreateMemStream.restype=P
g=WinDLL('gdi32')
factory=P()
assert dll.DllGetClassObject(guid('5139c2bf-5b36-461c-a4c8-108667df543d'),guid('00000001-0000-0000-c000-000000000046'),byref(factory))==0
files=list((Path(__file__).resolve().parents[1]/'codec/tests/data').glob('*'))
files.extend(Path(arg) for arg in sys.argv[2:])
for f in files:
    data=f.read_bytes()
    st=P(s.SHCreateMemStream(data,len(data)))
    provider=P()
    call(factory,3,None,guid('e357fccd-a995-4576-b01f-234630154e96'),byref(provider))
    init=P()
    call(provider,0,guid('b824b49d-22ac-4161-ac8a-9916e8fa3f7f'),byref(init))
    call(init,3,st,0)
    hb=P()
    alpha=U()
    call(provider,3,64,byref(hb),byref(alpha))
    assert hb.value and alpha.value==2, (f,alpha.value)
    assert g.DeleteObject(hb)
    for obj in (init,provider,st):call(obj,2)
call(factory,2)
print('DLL thumbnail calls passed',len(files))
