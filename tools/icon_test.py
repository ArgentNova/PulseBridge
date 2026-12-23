"""Verify each Explorer icon in the packaged Windows binary without launching it."""
import ctypes as c
from pathlib import Path
from struct import unpack_from

k=c.WinDLL('kernel32',use_last_error=True)
for fn in [k.LoadLibraryExW,k.FindResourceW,k.LoadResource,k.LockResource]:
    fn.restype=c.c_void_p
exe=Path('dist/PulseBridge.exe').resolve()
module=c.c_void_p(k.LoadLibraryExW(str(exe),None,2)) # LOAD_LIBRARY_AS_DATAFILE
assert module,c.WinError(c.get_last_error())

def resource(idx,kind):
    info=c.c_void_p(k.FindResourceW(module,c.c_void_p(idx),c.c_void_p(kind)))
    assert info,(idx,kind)
    data=c.c_void_p(k.LoadResource(module,info))
    assert data
    return c.string_at(k.LockResource(data),k.SizeofResource(module,info))

try:
    ico=Path('src/assets/PulseBridge.ico').read_bytes()
    group=resource(1,14)
    assert group[:6]==ico[:6]
    sizes=[]
    for i in range(unpack_from('<H',group,4)[0]):
        pos=6+14*i
        offset=6+16*i
        assert group[pos:pos+12]==ico[offset:offset+12]
        image=resource(unpack_from('<H',group,pos+12)[0],3)
        length,start=unpack_from('<II',ico,offset+8)
        assert image==ico[start:start+length]
        sizes.append(group[pos] or 256)
    assert {16,20,32,48,256}.issubset(sizes)
    print('PASS: packaged icon group and all image bytes match source:',sizes)
finally:
    k.FreeLibrary(module)
