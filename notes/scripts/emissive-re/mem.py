# read-only live memory helper for Conviction_game.exe (32-bit)
import ctypes as C, ctypes.wintypes as W, struct, re, sys
k=C.WinDLL('kernel32',use_last_error=True)
psapi=C.WinDLL('psapi')
psapi.EnumProcessModulesEx.argtypes=[W.HANDLE,C.c_void_p,W.DWORD,C.POINTER(W.DWORD),W.DWORD]
psapi.GetModuleBaseNameW.argtypes=[W.HANDLE,C.c_void_p,C.c_wchar_p,W.DWORD]
k.OpenProcess.restype=W.HANDLE
PQI=0x400; PVR=0x10
def pid_of(name='Conviction_game.exe'):
    import subprocess
    o=subprocess.run(['tasklist','/FI',f'IMAGENAME eq {name}','/FO','CSV','/NH'],capture_output=True,text=True).stdout
    return int(o.split(',')[1].strip('"'))
class MBI(C.Structure):
    _fields_=[('BaseAddress',C.c_void_p),('AllocationBase',C.c_void_p),('AllocationProtect',W.DWORD),('PartitionId',W.WORD),('RegionSize',C.c_size_t),('State',W.DWORD),('Protect',W.DWORD),('Type',W.DWORD)]
k.VirtualQueryEx.argtypes=[W.HANDLE,C.c_void_p,C.POINTER(MBI),C.c_size_t]
k.ReadProcessMemory.argtypes=[W.HANDLE,C.c_void_p,C.c_void_p,C.c_size_t,C.POINTER(C.c_size_t)]
class P:
    def __init__(s):
        s.pid=pid_of(); s.h=k.OpenProcess(PQI|PVR,False,s.pid)
        assert s.h, C.get_last_error()
    def read(s,a,n):
        b=C.create_string_buffer(n); r=C.c_size_t()
        if not k.ReadProcessMemory(s.h,C.c_void_p(a),b,n,C.byref(r)): return None
        return b.raw[:r.value]
    def u32(s,a):
        d=s.read(a,4); return struct.unpack('<I',d)[0] if d else None
    def f32(s,a):
        d=s.read(a,4); return struct.unpack('<f',d)[0] if d else None
    def regions(s,private_only=True):
        a=0;m=MBI()
        while a<0x7FFF0000 and k.VirtualQueryEx(s.h,C.c_void_p(a),C.byref(m),C.sizeof(m)):
            base=m.BaseAddress or 0
            if m.State==0x1000 and (m.Protect&0xEE) and not (m.Protect&0x100) and (not private_only or m.Type in (0x20000,0x40000)):
                yield base,m.RegionSize,m.Type
            a=base+m.RegionSize
    def modules(s):
        hm=(C.c_void_p*1024)(); need=W.DWORD()
        psapi.EnumProcessModulesEx(s.h,hm,C.sizeof(hm),C.byref(need),3)
        out={}
        for i in range(need.value//C.sizeof(C.c_void_p)):
            nm=C.create_unicode_buffer(260); psapi.GetModuleBaseNameW(s.h,hm[i],nm,260)
            out[nm.value.lower()]=hm[i] or 0
        return out
    def scan(s,pattern_bytes_set):
        # yield (addr, matched) for 4-byte values in set, aligned
        for base,size,t in s.regions():
            for off in range(0,size,0x100000):
                d=s.read(base+off,min(0x100000,size-off))
                if not d: continue
                for val in pattern_bytes_set:
                    for m in re.finditer(re.escape(val),d):
                        if m.start()%4==0: yield base+off+m.start(),val
def vtables(p,modbase,modsize,names):
    """find vtable addresses for RTTI class names in a loaded module"""
    img=p.read(modbase,modsize)
    res={}
    for nm in names:
        tag=('.?AU%s@l3d@@'%nm).encode()
        i=img.find(tag)
        if i<0: tag=('.?AV%s@@'%nm).encode(); i=img.find(tag)
        if i<0: continue
        td=modbase+i-8
        for m in re.finditer(re.escape(struct.pack('<I',td)),img):
            col=m.start()-12
            if struct.unpack_from('<I',img,col)[0]!=0: continue
            colva=modbase+col
            for v in re.finditer(re.escape(struct.pack('<I',colva)),img):
                res.setdefault(nm,[]).append(modbase+v.start()+4)
    return res,img
