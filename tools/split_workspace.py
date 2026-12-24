
import re, json, os, collections, shutil, zipfile
L=open('work/main.rs',encoding='utf-8').read().split('\n')
regs=json.load(open('work/regs.json')); TD=json.load(open('work/topdeps.json'))
for k,r in enumerate(regs): r['k']=k
st=[]
for r in regs:
    while st and not (st[-1]['s']<r['s'] and r['e']<st[-1]['e']): st.pop()
    r['par']=st[-1]['k'] if st else None; st.append(r)
CH=collections.defaultdict(list)
for r in regs:
    if r['par'] is not None: CH[r['par']].append(r['k'])
MOD=re.compile(r'^(\s*)((?:pub(?:\([^)]*\))?\s+)?)mod (\w+) \{$')
def tname(p): return p[4:-3].split('/')[0]
CR={'network':'network','world':'world','player':'world','session':'world','outbox':'world',
    'chunk_record':'terrain','prepared_terrain':'terrain','terrain_file':'terrain_file','simulation':'simulation',
    'transport':'transport','application':'application','persistence':'application','play':'play',
    'native_methods':'native_methods','server':'server'}
P='zrn_'
crates=sorted(set(CR.values())); assert len(crates)==10
E=collections.defaultdict(set)
for a,bs in TD.items():
    for b in bs:
        if CR[a]!=CR[b]: E[CR[a]].add(CR[b])
def clos(c,seen=None):
    seen=set() if seen is None else seen
    for d in E[c]:
        if d not in seen: seen.add(d); clos(d,seen)
    return seen
C={c:clos(c) for c in crates}
for c in crates: assert c not in C[c],("cycle",c)
OWN=collections.defaultdict(list)
for r in regs:
    if r['d']==1: OWN[CR[tname(r['p'])]].append(r)
def expect(parent,name):
    pp=parent['p']; b='src/' if pp=='src/lib.rs' else (pp[:-6] if pp.endswith('/mod.rs') else pp[:-3]+'/')
    return {b+name+'.rs', b+name+'/mod.rs'}
OUT='work/build/zomboid-rust-native'; shutil.rmtree('work/build',ignore_errors=True)
stats=collections.Counter(); mism=0
def vis(lines,top_level):
    res=[]
    for l in lines:
        n=re.sub(r'\bpub\(crate\)','pub',l)
        if top_level: n=re.sub(r'\bpub\(super\)','pub',n)
        if n!=l: stats['visibility_widened']+=1
        res.append(n)
    return res
def render(r):
    global mism
    out=[]; i=r['s']+1; ks=sorted(CH[r['k']],key=lambda k:regs[k]['s']); ki=0
    while i<r['e']:
        if ki<len(ks) and i==regs[ks[ki]]['s']-1:
            ch=regs[ks[ki]]; lead,v,name=MOD.match(L[i]).groups()
            if ch['p'] not in expect(r,name): mism+=1
            out.append(f'{lead}{v}mod {name};'); i=ch['e']+2; ki+=1; continue
        out.append(L[i]); i+=1
    pre=' '*r['ind']
    return vis([l[r['ind']:] if l.startswith(pre) else l for l in out], r['d']==1)
written=0
for r in regs[1:]:
    dst=f'{OUT}/crates/{P}{CR[tname(r["p"])]}/src/{r["p"][4:]}'
    os.makedirs(os.path.dirname(dst),exist_ok=True)
    open(dst,'w',encoding='utf-8').write('\n'.join(render(r)).rstrip('\n')+'\n'); written+=1
EXT={'mlua':'{ version = "0.10", features = ["lua54", "vendored", "send"] }','ring':'"0.17"',
     'rusqlite':'{ version = "0.32", features = ["bundled", "backup"] }','miniz_oxide':'"0.8"',
     'tokio':'{ version = "1", features = ["full"] }','zeroize':'"1"','raknet_rust':'"*"'}
def exts(text): return sorted(e for e in EXT if re.search(r'\b'+e+r'::',text))
lib=regs[0]; inside=set(); attrs={}
for r in regs:
    if r['d']!=1: continue
    a=r['s']-1
    while L[a-1].strip().startswith('#['): a-=1
    attrs[r['k']]=L[a:r['s']-1]; inside.update(range(a,r['e']+2))
libdocs=[L[i] for i in range(lib['s']+1,lib['e']) if i not in inside]
for c in crates:
    d=f'{OUT}/crates/{P}{c}'
    text=''.join(open(os.path.join(a,f),encoding='utf-8').read() for a,_,fs in os.walk(d+'/src') for f in fs)
    lb=[f'//! `{P}{c}`: split out of the former single-file main.rs.','',
        '// Re-export dependency modules so the original `crate::<module>` paths keep resolving.']
    for dc in sorted(C[c]):
        mods=[tname(r['p']) for r in OWN[dc]]
        lb.append(f'#[allow(unused_imports)]\npub use {P}{dc}::{{{", ".join(mods)}}};')
    lb.append('')
    for r in OWN[c]: lb+= [re.sub(r'\bpub\(crate\)','pub',a) for a in attrs[r['k']]]+[f'pub mod {tname(r["p"])};']
    open(d+'/src/lib.rs','w').write('\n'.join(lb)+'\n')
    deps=[f'{P}{x} = {{ path = "../{P}{x}" }}' for x in sorted(C[c])]+[f'{e}.workspace = true' for e in exts(text)]
    open(d+'/Cargo.toml','w').write(f'[package]\nname = "{P}{c}"\nversion.workspace = true\nedition.workspace = true\n\n[dependencies]\n'+'\n'.join(deps)+'\n')
tail=L[lib['e']+1:]
reach=C['server']|{'server'}
mainl=[L[0]]+[l for l in libdocs if l.strip()]+['',
 '// The former inline modules now live in workspace crates under crates/.',
 f'use {P}server::server;']+[f'use {P}{c} as _;' for c in crates if c not in reach]+tail
os.makedirs(OUT+'/src',exist_ok=True)
open(OUT+'/src/main.rs','w',encoding='utf-8').write('\n'.join(vis(mainl,False)).rstrip('\n')+'\n')
root='[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n\n[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n\n'
root+='# External versions/features are best guesses; replace with those from the original Cargo.toml.\n[workspace.dependencies]\n'+''.join(f'{k} = {v}\n' for k,v in EXT.items())
root+='\n[package]\nname = "zomboid-rust-native"\nversion.workspace = true\nedition.workspace = true\n\n[dependencies]\n'
root+=''.join(f'{P}{c} = {{ path = "crates/{P}{c}" }}\n' for c in crates)+''.join(f'{e}.workspace = true\n' for e in exts('\n'.join(tail)))
open(OUT+'/Cargo.toml','w').write(root)
open(OUT+'/SPLIT_NOTES.md','w').write(open('work/notes.md').read())
def norm(l): return re.sub(r'\bpub\((crate|super)\)','pub',l.strip())
orig=collections.Counter(norm(l) for l in L if l.strip() and not re.match(r'\s*// (end)?region src/',l))
new=collections.Counter(); nfiles=0
for a,_,fs in os.walk(OUT):
    for f in fs:
        if f.endswith('.rs'):
            nfiles+=1
            for l in open(os.path.join(a,f),encoding='utf-8').read().split('\n'):
                if l.strip(): new[norm(l)]+=1
lost=orig-new; added=new-orig
lost_x={k:v for k,v in lost.items() if not (MOD.match(k) or k=='}' or k.startswith('#['))}
added_x={k:v for k,v in added.items() if not re.match(r'(pub )?mod \w+;|pub use |use zrn_|//|#\[allow',k)}
print('region files',written,'(+ lib.rs split =',written+1,') total .rs',nfiles,'path mismatches',mism,dict(stats))
print('unexpected lost',sum(lost_x.values()),list(lost_x)[:3],'| unexpected added',sum(added_x.values()),list(added_x)[:3])
sup=[f for f in ['strings','login_queue','peace_zones'] if os.path.exists(f'{OUT}/crates/{P}server/src/server/{f}.rs')]
print('server_support crate gone:',not os.path.exists(f'{OUT}/crates/{P}server_support'),'| moved back into zrn_server:',sup)
for c in crates:
    n=sum(open(os.path.join(a,f)).read().count('\n') for a,_,fs in os.walk(f'{OUT}/crates/{P}{c}') for f in fs if f.endswith('.rs'))
    nf=sum(1 for a,_,fs in os.walk(f'{OUT}/crates/{P}{c}') for f in fs if f.endswith('.rs'))
    print(f'  {P}{c:15} files={nf:4} lines={n:7} deps={sorted(C[c])}')
print('main.rs lines',open(OUT+'/src/main.rs').read().count('\n'))
os.makedirs('outputs',exist_ok=True)
for f in os.listdir('outputs'): os.remove('outputs/'+f)
z='outputs/zomboid-rust-native-workspace.zip'
with zipfile.ZipFile(z,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as zf:
    for a,_,fs in os.walk(OUT):
        for f in fs: p=os.path.join(a,f); zf.write(p,os.path.relpath(p,'work/build'))
print(z,os.path.getsize(z),'entries',len(zipfile.ZipFile(z).namelist()))
