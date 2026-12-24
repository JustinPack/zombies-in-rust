import os, re

ROOT = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/'

def print_lines(rel, start, end):
    p = os.path.join(ROOT, rel)
    if os.path.exists(p):
        lines = open(p, encoding='utf-8').read().split('\n')
        print(f"=== {rel} ({start}-{end}) ===")
        for i in range(max(0, start-1), min(len(lines), end)):
            print(f"L{i+1}: {lines[i]}")

print_lines('mod.rs', 1, 20)
print_lines('mod.rs', 210, 230)
print_lines('safehouses.rs', 1, 15)
print_lines('safehouses.rs', 368, 382)
print_lines('inventory/loot/nesting.rs', 210, 225)
print_lines('survival/progression.rs', 930, 940)
print_lines('terrain.rs', 1495, 1510)
print_lines('inventory/storage/fields.rs', 1015, 1030)
print_lines('lua/character/identity.rs', 34150, 34160)
print_lines('lua.rs', 42088, 42100)
print_lines('lua.rs', 40120, 40132)
