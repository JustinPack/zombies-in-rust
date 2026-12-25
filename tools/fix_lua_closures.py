import re, json

LUA_PATH = 'crates/zrn_server/src/server/lua.rs'
src = open(LUA_PATH, encoding='utf-8').read()
specs = json.load(open('logs/migrated_specs.json'))

def close_paren(t, i):
    d = 0
    j = i
    while j < len(t):
        c = t[j]
        if c == '"':
            j += 1
            while t[j] != '"':
                j += 2 if t[j] == '\\' else 1
        elif c in '([{':
            d += 1
        elif c in ')]}':
            d -= 1
            if d == 0:
                return j
        j += 1
    return -1

def split_top(s):
    out = []
    d = 0
    cur = []
    i = 0
    n = len(s)
    in_pipe = False
    while i < n:
        c = s[i]
        if c == '"':
            j = i + 1
            while s[j] != '"':
                j += 2 if s[j] == '\\' else 1
            cur.append(s[i:j+1]); i = j + 1; continue
        if c == '-' and i + 1 < n and s[i+1] == '>':
            cur.append('->'); i += 2; continue
        if c in '([{':
            d += 1
        elif c in ')]}':
            d -= 1
        elif c == '|' and d == 0:
            in_pipe = not in_pipe
        if c == ',' and d == 0 and not in_pipe:
            out.append(''.join(cur).strip()); cur = []
        else:
            cur.append(c)
        i += 1
    if ''.join(cur).strip():
        out.append(''.join(cur).strip())
    return out

def find_call_open(t, name_end):
    i = name_end
    while i < len(t) and t[i] in ' \n\r\t':
        i += 1
    if t.startswith('::<', i):
        d = 0
        j = i + 2
        while j < len(t):
            c = t[j]
            if c == '<':
                d += 1
            elif c == '>':
                d -= 1
                if d == 0:
                    j += 1
                    break
            j += 1
        i = j
        while i < len(t) and t[i] in ' \n\r\t':
            i += 1
    if i < len(t) and t[i] == '(':
        return i
    return -1

CLOSURE_RE = re.compile(
    r'crate::native_methods::Access::new\(\|(?P<params>[^|]*)\|\s*->\s*mlua::Result<(?P<ret>[^>]+)>\s*\{(?P<body>.*?)\}\)',
    re.S)

def parse_closure(arg):
    arg = arg.strip()
    prefix = 'crate::native_methods::Access::new(|'
    if not arg.startswith(prefix) or not arg.endswith(')'):
        return None
    arg = arg[:-1].strip()
    p = arg.find('|', len(prefix))
    if p == -1:
        return None
    params = arg[len(prefix):p].strip()
    rest = arg[p+1:].strip()
    marker = '-> mlua::Result<'
    mi = rest.find(marker)
    if mi == -1:
        return None
    d = 0
    j = mi + len(marker) - 1
    while j < len(rest):
        c = rest[j]
        if c == '<':
            d += 1
        elif c == '>':
            d -= 1
            if d == 0:
                break
        j += 1
    ret = rest[mi + len(marker):j].strip()
    after = rest[j+1:].strip()
    if not after.startswith('{') or not after.endswith('}'):
        return None
    body = after[1:-1].strip()
    return params, ret, body

def field_and_handle(body):
    m = re.search(r'v\.\w+(?:::<[^>]*>)?\(\s*"([^"]+)",\s*([^,]+),', body)
    if m:
        return m.group(1), m.group(2).strip()
    m = re.search(r'v\.\w+(?:::<[^>]*>)?\(\s*"([^"]+)"', body)
    return (m.group(1) if m else None), 'handle'

def tuple_pattern(inner):
    # inner is the content inside parentheses, e.g. 'bool' or 'Option<H>, Option<H>'
    if inner.strip() == '':
        return '()'
    parts = split_top(inner)
    if len(parts) == 1:
        return '(value,)'
    names = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't']
    return '(' + ', '.join(names[:len(parts)]) + ')'

def expected_params(args):
    # parse spec args by top-level comma
    a = args.replace("&'a ", '&').replace('&mut ', '')
    parts = split_top(a)
    # parts[0] is S
    rest = parts[1:]
    if not rest:
        return 'v: &mut MultiFieldView'
    if len(rest) == 1:
        p = rest[0]
        if p == 'H':
            return 'v: &mut MultiFieldView, handle'
        if p == '()':
            return 'v: &mut MultiFieldView, _'
        if p.startswith('(') and p.endswith(')'):
            inner = p[1:-1].strip()
            if inner == '':
                return 'v: &mut MultiFieldView, _'
            return 'v: &mut MultiFieldView, ' + tuple_pattern(inner)
        return 'v: &mut MultiFieldView, value'
    if len(rest) == 2:
        p = rest[1]
        if p == '()':
            return 'v: &mut MultiFieldView, handle, _'
        if p.startswith('(') and p.endswith(')'):
            inner = p[1:-1].strip()
            if inner == '':
                return 'v: &mut MultiFieldView, handle, _'
            return 'v: &mut MultiFieldView, handle, ' + tuple_pattern(inner)
        return 'v: &mut MultiFieldView, handle, value'
    return None

def normalize_ret(ret):
    return ret.replace("&'a ", '&').replace('Option<H>', 'Option<usize>')

def rewrite_host_closure(arg, spec):
    pc = parse_closure(arg)
    if pc is None:
        return None
    params, ret, body = pc
    exp_ret = normalize_ret(spec['ret'])
    exp_args = spec['args']
    tgt_params = expected_params(exp_args)
    if tgt_params is None:
        return None
    field, handle = field_and_handle(body)
    tgt_ret = exp_ret
    tgt_body = body
    if exp_ret == '&mut Option<usize>':
        tgt_body = f'v.read_handle_ref_mut("{field}", {handle})' if field else body
    elif exp_ret == '&Option<usize>':
        tgt_body = f'v.read_handle_ref("{field}", {handle})' if field else body
    elif exp_ret == '&mut bool':
        tgt_body = f'v.write_bool_ref("{field}", {handle})' if field else body
    elif exp_ret == '&bool':
        tgt_body = f'v.read_bool_ref("{field}", {handle})' if field else body
    elif exp_ret == '&mut i32':
        tgt_body = f'v.write_i32_ref("{field}", {handle})' if field else body
    elif exp_ret == '&i32':
        tgt_body = f'v.read_i32_ref("{field}", {handle})' if field else body
    elif exp_ret == '&mut f32':
        tgt_body = f'v.write_f32_ref("{field}", {handle})' if field else body
    elif exp_ret == '&f32':
        tgt_body = f'v.read_f32_ref("{field}", {handle})' if field else body
    elif exp_ret == '&f64':
        tgt_body = f'v.read_f64_ref("{field}", {handle})' if field else body
    elif exp_ret == '&mut f64':
        tgt_body = f'v.write_f64_ref("{field}", {handle})' if field else body
    elif exp_ret == '&i64':
        tgt_body = f'v.read_i64_ref("{field}", {handle})' if field else body
    elif exp_ret == '&mut i64':
        tgt_body = f'v.write_i64_ref("{field}", {handle})' if field else body
    elif exp_ret == '&[Option<usize>]':
        tgt_body = f'v.array_ref({handle})'
    elif exp_ret == '&[i32]':
        tgt_body = f'v.i_array_ref({handle})'
    elif exp_ret == '&mut [i32]':
        tgt_body = f'v.i_array_mut({handle})'
    elif exp_ret == '&[f32]':
        tgt_body = f'v.f_array_ref({handle})'
    elif exp_ret == '&mut [f32]':
        tgt_body = f'v.f_array_mut({handle})'
    elif exp_ret == '&[f64]':
        tgt_body = f'v.d_array_ref({handle})'
    elif exp_ret == '&mut [f64]':
        tgt_body = f'v.d_array_mut({handle})'
    elif exp_ret == 'usize':
        tgt_body = f'v.read_len("{field}", {handle})' if field else body
    elif exp_ret == '(&mut [Option<usize>], &dyn Fn(usize) -> bool)':
        tgt_body = f'v.array_mut_and_accept({handle})'
    elif exp_ret.startswith('Dispatch<'):
        if field:
            if '&mut Option<usize>' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref_mut("{field}", {handle})?))'
            elif '&Option<usize>' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref("{field}", {handle})?))'
            elif '&mut bool' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.write_bool_ref("{field}", {handle})?))'
            elif '&bool' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.read_bool_ref("{field}", {handle})?))'
            elif '&mut i32' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.write_i32_ref("{field}", {handle})?))'
            elif '&i32' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.read_i32_ref("{field}", {handle})?))'
            elif '&mut f32' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.write_f32_ref("{field}", {handle})?))'
            elif '&f32' in exp_ret:
                tgt_body = f'Ok(crate::native_methods::Dispatch::Local(v.read_f32_ref("{field}", {handle})?))'
            else:
                tgt_body = 'Ok(crate::native_methods::Dispatch::Local(()))'
        else:
            tgt_body = 'Ok(crate::native_methods::Dispatch::Local(()))'
    # For () ret with old body returning a read value, keep as-is (write/Ok)
    new_arg = f'crate::native_methods::Access::new(|{tgt_params}| -> mlua::Result<{tgt_ret}> {{ {tgt_body} }})'
    return new_arg

def fix(src):
    edits = []
    for m in re.finditer(r'crate::native_methods::(migrated_\w+)', src):
        name = m.group(1)
        sp = specs.get(name)
        if sp is None:
            continue
        i = find_call_open(src, m.end())
        if i == -1:
            continue
        j = close_paren(src, i)
        if j == -1:
            continue
        args = split_top(src[i+1:j])
        if len(args) != len(sp):
            continue
        pos = i + 1
        for arg, spec in zip(args, sp):
            st = src.find(arg, pos)
            if st == -1:
                continue
            pos = st + len(arg)
            if not spec.get('closure'):
                continue
            if spec.get('host') and arg.strip().startswith('crate::native_methods::Access::new('):
                new_arg = rewrite_host_closure(arg, spec)
                if new_arg is not None and new_arg != arg:
                    edits.append((st, st + len(arg), new_arg))
    for st, en, new in sorted(edits, reverse=True):
        src = src[:st] + new + src[en:]
    return src, len(edits)

if __name__ == '__main__':
    out, n = fix(src)
    print('edits:', n)
    open(LUA_PATH, 'w', encoding='utf-8').write(out)
