
import json, re, hashlib, collections, os, zipfile, shutil
ROOT='work/build/zomboid-rust-native/'
D=json.load(open('work/dup2.json')); M=json.load(open('work/mask.json')); G=json.load(open('work/graph.json'))
NMF='crates/zrn_native_methods/src/native_methods.rs'
t=open(ROOT+NMF,encoding='utf-8').read(); m_=M[NMF]
assert len(t)==len(m_)
def sig_norm(x):
    seg=t[x['start']:x['end']]; mk=m_[x['start']:x['end']]
    code=''.join(c if (k!=' ' or c in ' \n') else ' ' for c,k in zip(seg,mk))  # drop comments, keep strings
    return re.sub(r'\s+',' ',code.replace('fn '+x['name'],'fn _',1))
edits=[]; groups_done=0; skipped=collections.Counter(); alias_lines=0
for grp in D['rn']:
    g=[x for x in grp if x['f']==NMF and x['ind']==0]
    if len(g)<2: skipped['not module-level/same file']+=1; continue
    byfull=collections.defaultdict(list)
    for x in g: byfull[hashlib.sha1(sig_norm(x).encode()).hexdigest()].append(x)
    for v in byfull.values():
        if len(v)<2: continue
        v.sort(key=lambda x:x['start']); canon=v[0]; groups_done+=1
        for x in v[1:]:
            ls=t.rfind('\n',0,x['start'])+1
            prefix=t[ls:x['start']]
            prev=t[t.rfind('\n',0,ls-1)+1:ls-1].strip()
            if prefix.strip() not in ('pub','pub(crate)','') or prev.startswith('#['):
                skipped['attrs/visibility']+=1; continue
            vis=(prefix.strip()+' ') if prefix.strip() else ''
            rep=f"{vis}use self::{canon['name']} as {x['name']}; // identical body+signature (dedup)"
            edits.append((ls,x['end'],rep)); alias_lines+=x['lines']-1
    skipped['signature differs']+= sum(1 for v in byfull.values() if len(v)==1 and len(g)>1)
edits.sort(reverse=True)
for a,b,r in edits: t=t[:a]+r+t[b:]
open(ROOT+NMF,'w',encoding='utf-8').write(t)
# ---- whitespace hygiene (never touches string literal contents) ----
ws=0; nl=0
for a,_,fs in os.walk(ROOT):
    for f in fs:
        if not f.endswith('.rs'): continue
        p=os.path.join(a,f); rel=os.path.relpath(p,ROOT)
        s=open(p,encoding='utf-8').read()
        mk=M.get(rel) if rel!=NMF else None
        if mk is None or len(mk)!=len(s):
            # recompute a fresh mask-free safe rule: only strip if line has no quote char
            out=[]
            for l in s.split('\n'):
                if l!=l.rstrip() and '"' not in l: l=l.rstrip(); ws+=1
                out.append(l)
        else:
            out=[];pos=0
            for l in s.split('\n'):
                r=l.rstrip()
                if r!=l and 'x' not in mk[pos+len(r):pos+len(l)]: ws+=1; l2=r
                else: l2=l
                out.append(l2); pos+=len(l)+1
        n='\n'.join(out)
        if not n.endswith('\n'): n+='\n'; nl+=1
        if n!=s: open(p,'w',encoding='utf-8').write(n)
# ---- verification ----
def balanced(s):
    s=re.sub(r'//[^\n]*','',s); s=re.sub(r'"(?:\\.|[^"\\])*"','""',s)
    return all(s.count(o)==s.count(c) for o,c in ['{}','()','[]'])
nm=open(ROOT+NMF,encoding='utf-8').read()
defs=collections.Counter(re.findall(r'\bfn (migrated_\w+)',nm)); aliases=re.findall(r'use self::(migrated_\w+) as (migrated_\w+);',nm)
dupnames=[k for k,v in defs.items() if v>1]; alias_names={b for _,b in aliases}
missing=[a for a,_ in aliases if a not in defs]; clash=[b for b in alias_names if b in defs]
bad=[f for a,_,fs in os.walk(ROOT) for f in fs if f.endswith('.rs') and not balanced(open(os.path.join(a,f),encoding='utf-8').read())]
before=sum(1 for _ in open('work/main.rs',encoding='utf-8'))
after=sum(open(os.path.join(a,f),encoding='utf-8').read().count('\n') for a,_,fs in os.walk(ROOT) for f in fs if f.endswith('.rs'))
print('dedup groups',groups_done,'aliases',len(edits),'lines removed≈',alias_lines,'skipped',dict(skipped))
print('verify: alias targets missing',len(missing),'name clashes',len(clash),'duplicate defs',len(dupnames),'unbalanced files',bad)
print('whitespace lines fixed',ws,'final newlines added',nl,'| total .rs lines',after,'(was',before,')')
# ---- loops ----
CR={'network':'network','world':'world','player':'world','session':'world','outbox':'world','chunk_record':'terrain','prepared_terrain':'terrain','terrain_file':'terrain_file','simulation':'simulation','transport':'transport','application':'application','persistence':'application','play':'play','native_methods':'native_methods','server':'server'}
cdeps={}
for a,_,fs in os.walk(ROOT+'crates'):
    if 'Cargo.toml' in fs:
        c=os.path.basename(a); cdeps[c]=re.findall(r'^(zrn_\w+) =',open(a+'/Cargo.toml').read(),re.M)
def cyc(graph):
    color={};found=[]
    def dfs(v,path):
        color[v]=1
        for w in graph.get(v,[]):
            if color.get(w)==1: found.append(path[path.index(w):]+[w] if w in path else [v,w])
            elif w not in color: dfs(w,path+[w])
        color[v]=2
    for v in graph:
        if v not in color: dfs(v,[v])
    return found
print('crate-level cycles:',cyc(cdeps))
def sccs(nodes,E):
    idx={};low={};st=[];on=set();out=[];c=[0]
    def f(v):
        idx[v]=low[v]=c[0];c[0]+=1;st.append(v);on.add(v)
        for w in E.get(v,{}):
            if w not in nodes: continue
            if w not in idx: f(w);low[v]=min(low[v],low[w])
            elif w in on: low[v]=min(low[v],idx[w])
        if low[v]==idx[v]:
            comp=[]
            while True:
                w=st.pop();on.discard(w);comp.append(w)
                if w==v:break
            out.append(comp)
    for v in nodes:
        if v not in idx: f(v)
    return [s for s in out if len(s)>1]
intra={}
for crate in set(CR.values()):
    nodes={n for n in G if (CR.get(n.split('::')[0])==crate)} | {n for n,c in CR.items() if c==crate}
    for s in sccs(nodes,G): intra.setdefault(crate,[]).append(sorted(s))
for k,v in intra.items(): print('module-level cycle in zrn_'+k,':',[len(s) for s in v], [s if len(s)<5 else s[:6]+['...'] for s in v])
json.dump({'groups':groups_done,'aliases':len(edits),'lines':alias_lines,'ws':ws,'nl':nl,'after':after,'before':before,'intra':intra,'cdeps':cdeps,'skipped':dict(skipped)},open('work/audit.json','w'))
