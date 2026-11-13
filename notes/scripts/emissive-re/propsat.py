import pefile,sys,subprocess
pe=pefile.PE(sys.argv[1]);img=pe.get_memory_mapped_image()
for r in sys.argv[2:]:
    r=int(r,16); st=img.rfind(b'\x55\x8b\xec\x81\xec',r-0x1000,r)
    print('== ref',hex(r),'fn',hex(st))
    print(subprocess.run([sys.executable,'props.py',sys.argv[1],hex(st),'0x1200'],capture_output=True,text=True).stdout)
