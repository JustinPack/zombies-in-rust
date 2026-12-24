import re, difflib, sys
B='build/zomboid-rust-native/crates/zrn_server/src/server/'
PAT=re.compile(r'\s*use (crate::|zrn_|super::)')
targets=['safehouses.rs','inventory/hands.rs','inventory/transfer.rs','lua.rs']
orig={'src/server/'+t:[] for t in targets}; stack=[]
with open('main.rs',encoding='utf-8') as f:
    for line in f:
        s=line.strip()
        m=re.match(r'// region (src/\S+)',s)
        if m: stack.append(m.group(1)); continue
        if s.startswith('// endregion'): stack.pop(); continue
        if stack and stack[-1] in orig: orig[stack[-1]].append(line.rstrip('\n'))
for t in targets:
    o=orig['src/server/'+t]; p=B+t
    cur=open(p,encoding='utf-8').read().split('\n')
    sm=difflib.SequenceMatcher(None,[l.strip() for l in o],[l.strip() for l in cur],autojunk=False)
    inserts=[]  # (cur_index, lines)
    for tag,i1,i2,j1,j2 in sm.get_opcodes():
        if tag in('delete','replace'):
            miss=[l for l in o[i1:i2] if PAT.match(l)]
            if miss: inserts.append((j1,miss))
    for j,ls in sorted(inserts,reverse=True): cur[j:j]=ls
    # make sure no use precedes an inner doc comment / inner attribute
    first_code=next(i for i,l in enumerate(cur) if l.strip() and not l.strip().startswith(('//!','#![')))
    late=[i for i,l in enumerate(cur) if l.strip().startswith(('//!','#![')) and i>first_code]
    open(p,'w',encoding='utf-8').write('\n'.join(cur))
    print(f'{t}: restored {sum(len(x) for _,x in inserts)} use lines; inner-doc after code: {len(late)}')
