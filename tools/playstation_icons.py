"""Builds the menu files that make Elden Ring show PlayStation buttons.

The PC game already contains the PS5 icons. This reads the icon list from your
own copy of the game (without changing it) and points each Xbox icon at its PS5
twin. The result holds game data, so build it yourself rather than sharing it.

    python tools/playstation_icons.py "<game folder>" dist/icons
"""
import base64, ctypes as c, os, re, struct, sys

if len(sys.argv) != 3:
    sys.exit(__doc__)
G = os.path.join(os.path.abspath(sys.argv[1]), "")
OUT = sys.argv[2]

def keys():
    d=open(G+"eldenring.exe","rb").read()
    for m in re.finditer(rb"-----BEGIN RSA PUBLIC KEY-----(.*?)-----END",d,re.S):
        b=base64.b64decode(m[1]); p=0
        def tl(p):
            l=b[p+1]; p+=2
            if l&0x80: k=l&0x7f; l=int.from_bytes(b[p:p+k],"big"); p+=k
            return p,l
        p,_=tl(0); p,l=tl(p); n=int.from_bytes(b[p:p+l],"big"); p+=l; p,l=tl(p); yield n,int.from_bytes(b[p:p+l],"big")
def header(name):
    raw=open(G+name+".bhd","rb").read()
    if raw[:4]==b"BHD5": return raw
    for n,e in KEYS:
        s=(n.bit_length()+7)//8
        try: first=pow(int.from_bytes(raw[:s],"big"),e,n).to_bytes(s-1,"big")
        except OverflowError: continue
        if first[:4]==b"BHD5":
            return b"".join(pow(int.from_bytes(raw[i:i+s],"big"),e,n).to_bytes(s-1,"big") for i in range(0,len(raw),s))
KEYS=list(keys())
def h64(p):
    h=0
    for ch in p.lower(): h=(h*0x85+ord(ch))&0xFFFFFFFFFFFFFFFF
    return h
# --- AES-128 ECB decrypt
def _t():
    p=q=1; sb=[0]*256
    while True:
        p=p^((p<<1)&255)^(0x1B if p&0x80 else 0); q^=q<<1; q^=q<<2; q^=q<<4; q&=255
        if q&0x80: q^=9
        x=q^(q<<1|q>>7)^(q<<2|q>>6)^(q<<3|q>>5)^(q<<4|q>>4); sb[p]=(x^0x63)&255
        if p==1: break
    sb[0]=0x63; return sb
SB=_t(); IS=[0]*256
for i,v in enumerate(SB): IS[v]=i
def gm(a,b):
    r=0
    while b:
        if b&1: r^=a
        a=(a<<1)^(0x11B if a&0x80 else 0); b>>=1
    return r&255
M={k:[gm(i,k) for i in range(256)] for k in (9,11,13,14)}
def aes(key,data):
    w=[list(key[i:i+4]) for i in range(0,16,4)]; rc=1
    for i in range(4,44):
        t=list(w[i-1])
        if i%4==0: t=[SB[x] for x in t[1:]+t[:1]]; t[0]^=rc; rc=gm(rc,2)
        w.append([a^b for a,b in zip(w[i-4],t)])
    rk=[sum(w[i:i+4],[]) for i in range(0,44,4)]; out=bytearray()
    for o in range(0,len(data)//16*16,16):
        s=[a^b for a,b in zip(data[o:o+16],rk[10])]
        for r in range(9,-1,-1):
            s=[IS[s[(i-4*(i%4))%16]] for i in range(16)]; s=[a^b for a,b in zip(s,rk[r])]
            if r:
                n=[]
                for k in range(0,16,4):
                    a,b_,c_,d=s[k:k+4]
                    n+=[M[14][a]^M[11][b_]^M[13][c_]^M[9][d],M[9][a]^M[14][b_]^M[11][c_]^M[13][d],M[13][a]^M[9][b_]^M[14][c_]^M[11][d],M[11][a]^M[13][b_]^M[9][c_]^M[14][d]]
                s=n
        out+=bytes(s)
    return bytes(out)+data[len(data)//16*16:]
H={}
def find(path):
    want=h64(path)
    for name in ("Data0","Data1","Data2","Data3","DLC"):
        b=H.get(name) or H.setdefault(name,header(name))
        if not b: continue
        n,off=struct.unpack_from("<ii",b,16)
        cnt,fo=struct.unpack_from("<ii",b,off+8*(want%n))
        for i in range(cnt):
            hh,pad,size,at,sha,ak=struct.unpack_from("<Qiiqqq",b,fo+40*i)
            if hh==want:
                f=open(G+name+".bdt","rb"); f.seek(at); d=bytearray(f.read(pad))
                if ak:
                    key=b[ak:ak+16]; rn,=struct.unpack_from("<i",b,ak+16)
                    for r in range(rn):
                        s,e=struct.unpack_from("<qq",b,ak+20+16*r)
                        if s>=0 and e>s: d[s:e]=aes(key,bytes(d[s:e]))
                return name,bytes(d[:size] if size else d)
    return None
def dcx(d):
    assert d[:4]==b"DCX\0",d[:16]
    us,cs=struct.unpack_from(">II",d,0x1C); kind=d[0x28:0x2C]; p=d.index(b"DCA\0")+8; raw=d[p:p+cs]
    if kind==b"KRAK":
        o=c.WinDLL(G+"oo2core_6_win64.dll"); out=(c.c_ubyte*(us+64))()
        f=o.OodleLZ_Decompress; f.restype=c.c_longlong
        f.argtypes=[c.c_char_p,c.c_longlong,c.c_void_p,c.c_longlong,c.c_int,c.c_int,c.c_int]+[c.c_void_p,c.c_longlong,c.c_void_p,c.c_void_p,c.c_void_p,c.c_longlong,c.c_int]
        assert f(raw,cs,out,us,1,0,0,None,0,None,None,None,0,3)==us; return kind,bytes(out)[:us]
    import zlib; return kind,zlib.decompress(raw)
SUB=re.compile(rb'(<SubTexture name=")([^"]+)(")( x="\d+" y="\d+" width="\d+" height="\d+" half="\d")')
def remap(x):
    pos={m[2].decode():m[4] for m in SUB.finditer(x)}; done=[]
    def f(m):
        n=m[2].decode(); k=re.sub(r"^KG_(XboxSeries_)?","",n)
        if n.startswith(("KG_PS","KG_TEX")): return m[0]
        t="KG_PS5_"+("TP.png" if k=="Back.png" else k); done.append((n,t)); return m[1]+m[2]+m[3]+pos[t]
    y=SUB.sub(f,x)
    # same length as before, so nothing else in the archive has to move
    extra=len(y)-len(x)
    if extra>0: y=y.replace(b"\t",b"",extra)
    end=y.rindex(b"</TextureAtlas>"); y=y[:end]+b" "*(len(x)-len(y))+y[end:]
    assert len(y)==len(x),(len(y),len(x)); return y,done
def pack(orig,data):
    raw=orig.index(b"DCA\0")+8; o=c.WinDLL(G+"oo2core_6_win64.dll"); f=o.OodleLZ_Compress; f.restype=c.c_longlong
    f.argtypes=[c.c_int,c.c_char_p,c.c_longlong,c.c_void_p,c.c_int]+[c.c_void_p]*4+[c.c_longlong]
    buf=(c.c_ubyte*(len(data)+65536))(); n=f(8,data,len(data),buf,6,None,None,None,None,0); assert n>0
    h=bytearray(orig[:raw]); struct.pack_into(">II",h,0x1C,len(data),n); return bytes(h)+bytes(buf)[:n]
for q in("hi","low"):
    orig=find(f"/menu/{q}/01_common.sblytbnd.dcx")[1]; _,d=dcx(orig)
    s=d.index(b'<TextureAtlas imagePath="SB_KG.png"'); e=d.index(b"</TextureAtlas>",s)+15
    y,done=remap(d[s:e]); new=d[:s]+y+d[e:]; assert len(new)==len(d)
    p=pack(orig,new); assert dcx(p)[1]==new
    assert dcx(pack(orig,d))[1]==d
    dst=os.path.join(OUT,"menu",q,""); os.makedirs(dst,exist_ok=True); open(dst+"01_common.sblytbnd.dcx","wb").write(p)
    print(f"{dst}: {len(done)} icons changed")
