"""Make Access::new(|..| -> mlua::Result<T> {..}) closures in zrn_server match the
FnMut signatures declared in native_methods.rs. Idempotent. Report -> work/access_fix_report.json"""
import re, os, json, collections
ROOT='work/build/zomboid-rust-native/'
nm=open(ROOT+'crates/zrn_native_methods/src/native_methods.rs',encoding='utf-8').read()
alias=dict((b,a) for a,b in re.findall(r'use self::(\w+) as (\w+);',nm))
def close(t,i):              # i just after an opening '(' ; skips strings/chars
    d=1
    while d:
        c=t[i]
        if c=='"':
            i+=1
            while t[i]!='"': i+= 2 if t[i]=='\\' else 1
        elif c in '([{': d+=1
        elif c in ')]}': d-=1
        i+=1
    return i
def split(s, angle=False):
    out=[];d=0;cur=[];i=0
    while i<len(s):
        c=s[i]
        if s.startswith('->',i): cur.append('->'); i+=2; continue
        if c=='"':
            j=i+1
            while s[j]!='"': j+= 2 if s[j]=='\\' else 1
            cur.append(s[i:j+1]); i=j+1; continue
        if c in '([{' or (angle and c=='<'): d+=1
        elif c in ')]}' or (angle and c=='>'): d-=1
        if c==',' and d==0: out.append(''.join(cur).strip()); cur=[]
        else: cur.append(c)
        i+=1
    if ''.join(cur).strip(): out.append(''.join(cur).strip())
    return out
cache={}
def sig(fn):
    fn=alias.get(fn,fn)
    if fn in cache: return cache[fn]
    m=re.search(rf'fn {fn}\b',nm); r=None
    if m:
        i=nm.find('(',m.end()); j=close(nm,i+1); r=[]
        for p in split(nm[i+1:j-1],angle=True):
            mm=re.search(r'FnMut\((.*)\)\s*->\s*Result<(.*),\s*E>>\s*$',p)
            r.append((split(mm.group(1),angle=True), mm.group(2).strip()) if mm else None)
    cache[fn]=r; return r
norm=lambda s: re.sub(r'\s','',s).replace('Option<H>','Option<usize>')
NUM={'i8','i16','i32','i64','u8','u16','u32','u64','f32','f64','usize','isize'}
CL=re.compile(r'crate::native_methods::Access::new\(\|')
stats=collections.Counter(); todo=[]; files=0
for a,_,fs in os.walk(ROOT+'crates/zrn_server/src'):
  for f in fs:
    if not f.endswith('.rs'): continue
    p=os.path.join(a,f); t=open(p,encoding='utf-8').read(); edits=[]
    for m in re.finditer(r'native_methods::(migrated_\w+)(?:::<[^()]*?>)?\(',t):
        ps=sig(m.group(1))
        if ps is None: continue
        e=close(t,m.end()); body=t[m.end():e-1]; args=split(body)
        if len(args)!=len(ps): stats['argcount differs (not touched)']+=1; todo.append((p,t.count('\n',0,m.start())+1,m.group(1),'argcount')); continue
        pos=m.end()
        for arg,sp in zip(args,ps):
            st=t.index(arg,pos); pos=st+len(arg)
            if sp is None: continue
            cm=re.match(r'crate::native_methods::Access::new\(\|([^|]*)\|\s*->\s*mlua::Result<(.*?)>\s*\{',arg,re.S)
            if not cm: continue
            prm=split(cm.group(1)); ret=cm.group(2).strip(); exp_n=len(sp[0]); exp_ret=sp[1]
            new_prm=prm
            if len(prm)==exp_n+1 and prm[-1]=='_': new_prm=prm[:-1]; stats['dropped extra `_` param']+=1
            elif len(prm)!=exp_n:
                stats['param count differs (not touched)']+=1; todo.append((p,t.count('\n',0,st)+1,m.group(1),'params')); continue
            want=norm(exp_ret); new_arg=None
            hdr_end=cm.end(); inner=arg[hdr_end:-2] if arg.endswith('})') else None
            if norm(ret)==want:
                new_ret=ret; new_body=None
            elif ret in NUM and want in NUM and inner is not None:
                new_ret=want; new_body=f'{{ ({inner.strip()}).map(|x| x as {want}) }})'; stats[f'cast {ret}->{want}']+=1
            elif want.startswith('Dispatch<(),') and inner is not None:
                new_ret=exp_ret.replace('Option<H>','Option<usize>'); new_body='{ Ok(crate::native_methods::Dispatch::Local(())) })'; stats['virtual dispatch -> Dispatch::Local']+=1
            else:
                stats['return type differs (not touched)']+=1; todo.append((p,t.count('\n',0,st)+1,m.group(1),f'ret {ret} vs {exp_ret}')); new_ret=ret; new_body=None
            if new_prm==prm and new_ret==ret and new_body is None: continue
            head=f"crate::native_methods::Access::new(|{', '.join(new_prm)}| -> mlua::Result<{new_ret}> "
            new_arg=head+(new_body if new_body else arg[hdr_end-1:])
            edits.append((st,st+len(arg),new_arg))
    if edits:
        files+=1
        for s,e2,r in sorted(edits,reverse=True): t=t[:s]+r+t[e2:]
        open(p,'w',encoding='utf-8').write(t)
json.dump(todo,open('work/access_fix_report.json','w'),indent=0)
print('files changed',files)
for k,v in stats.most_common(): print(' ',v,k)
print('not touched, first 5:',[(os.path.basename(x[0]),x[1],x[3][:60]) for x in todo[:5]])
