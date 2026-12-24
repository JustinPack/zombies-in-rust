import re, os

# 1. tables.rs: line 118: ? operator applied to ()
p_tables = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/inventory/loot/tables.rs'
if os.path.exists(p_tables):
    tt = open(p_tables, encoding='utf-8').read().split('\n')
    print("tables.rs L110-125:")
    for i in range(max(0, 109), min(len(tt), 125)):
        print(f"L{i+1}: {tt[i]}")

# 2. native_methods/src/lib.rs: Add From<Fault<E>> for mlua::Error or helper
p_nm_lib = 'work/build/zomboid-rust-native/crates/zrn_native_methods/src/lib.rs'
nml = open(p_nm_lib, encoding='utf-8').read()

fault_impl = """
pub trait ProjectionError {
    fn from_access<E>(fault: native_methods::Fault<E>) -> Self;
}

impl ProjectionError for mlua::Error {
    fn from_access<E>(fault: native_methods::Fault<E>) -> Self {
        match fault {
            native_methods::Fault::Access(_) => mlua::Error::runtime("access error"),
            native_methods::Fault::NullReceiver => mlua::Error::runtime("null receiver"),
            native_methods::Fault::Bounds => mlua::Error::runtime("bounds error"),
            native_methods::Fault::IncompatibleClass => mlua::Error::runtime("incompatible class"),
            native_methods::Fault::Arithmetic => mlua::Error::runtime("arithmetic error"),
        }
    }
}
"""

if 'pub trait ProjectionError' not in nml:
    open(p_nm_lib, 'a', encoding='utf-8').write('\n' + fault_impl)
    print("Added ProjectionError trait implementation.")

