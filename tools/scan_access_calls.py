import re, os, json, collections
ROOT='work/build/zomboid-rust-native/'
nm=open(ROOT+'crates/zrn_native_methods/src/native_methods.rs',encoding='utf-8').read()
alias=dict((b,a) for a,b in re.findall(r'use self::(\w+) as (\w+);',nm))
def match_close(t,i,o='(',c=')'):
    d=1
    while d:
        ch=t[i]
        if ch==o: d+=1
        elif ch==c: d-=1
        i+=1
    return i
def split_top(s):
    out=[];d=0;cur=''
    i=0
    while i<len(s):
        ch=s[i]
        if s.startswith('->',i): cur+='->'; i+=2; continue
        if ch in '(<[{': d+=1
        elif ch in ')>]}': d-=1
        if ch==',' and d==0: out.append(cur.strip()); cur=''
        else: cur+=ch
        i+=1
    if cur.strip(): out.append(cur.strip())
    return out
sigcache={}
def params(fn):
    fn=alias.get(fn,fn)
    if fn in sigcache: return sigcache[fn]
    m=re.search(rf'fn {fn}\b',nm)
    if not m: sigcache[fn]=None; return None
    i=nm.find('(',m.end()); j=match_close(nm,i+1)
    res=[]
    for p in split_top(nm[i+1:j-1]):
        mm=re.search(r'FnMut\((.*)\)\s*->\s*(.*)>>\s*$',p)
        if mm: res.append((len(split_top(mm.group(1))), mm.group(2).strip(), split_top(mm.group(1))))
        else: res.append(None)
    sigcache[fn]=res; return res
issues=[]; calls=0
for a,_,fs in os.walk(ROOT+'crates/zrn_server/src'):
    for f in fs:
        if not f.endswith('.rs'): continue
        p=os.path.join(a,f); t=open(p,encoding='utf-8').read()
        for m in re.finditer(r'native_methods::(migrated_\w+)(?:::<[^>]*>)?\(',t):
            ps=params(m.group(1))
            if ps is None: continue
            calls+=1
            e=match_close(t,m.end()); args=split_top(t[m.end():e-1])
            line=t.count('\n',0,m.start())+1
            if len(args)!=len(ps):
                issues.append(dict(f=os.path.relpath(p,ROOT),line=line,fn=m.group(1),kind='argcount',exp=len(ps),got=len(args))); continue
            for k,(arg,sp) in enumerate(zip(args,ps)):
                if sp is None: continue
                cm=re.match(r'crate::native_methods::Access::new\(\|(.*?)\|\s*->\s*(.*?)\s*\{',arg,re.S)
                if not cm: continue
                cp=split_top(cm.group(1)); cret=cm.group(2)
                want=re.sub(r'\bE\b','mlua::Error',sp[1]).replace('Result<','mlua::Result<',1).replace(', mlua::Error>','>')
                if len(cp)!=sp[0] or cret.replace(' ','')!=want.replace(' ','').replace('Option<H>','Option<usize>'):
                    issues.append(dict(f=os.path.relpath(p,ROOT),line=line,fn=m.group(1),kind='closure',pos=k,exp_n=sp[0],got_n=len(cp),exp_ret=want.replace('Option<H>','Option<usize>'),got_ret=cret,params=cm.group(1),exp_types=sp[2]))
json.dump(issues,open('work/access_issues.json','w'),indent=1)
c=collections.Counter((i['kind'],i.get('exp_n'),i.get('got_n'),i.get('exp_ret')==i.get('got_ret')) for i in issues)
print('calls checked',calls,'| issues',len(issues),'| lines',len({(i['f'],i['line']) for i in issues}),'| files',len({i['f'] for i in issues}))
for k,v in c.most_common(): print(' ',k,v)
