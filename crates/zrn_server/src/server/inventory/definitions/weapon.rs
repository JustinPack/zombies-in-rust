//! Stock 42.22.2 HandWeapon.load subclass, after InventoryItem fields.
//! Attached parts require their own inventory/weight model and remain opaque.
pub(super) const PIN: &str = "67c91e62c0d60fdc8b2eba528e8dfb9b054b2847992c8befe1f79fe831e087c5";

pub(super) fn valid(mut bytes: &[u8]) -> bool {
    fn word(bytes: &mut &[u8]) -> Option<u32> {
        let (value, tail) = bytes.split_first_chunk::<4>()?;
        *bytes = tail;
        Some(u32::from_be_bytes(*value))
    }
    fn read(bytes: &mut &[u8]) -> Option<()> {
        let flags = word(bytes)?;
        const FLOATS: u32 = 1 | 2 | 8 | 16 | 512 | 4096 | 131072 | 262144 | 8388608 | 16777216;
        const INTS: u32 = 4 | 32 | 64 | 128 | 256 | 65536;
        const TEXT: u32 = 2048 | 4194304;
        const BOOLS: u32 = 524288 | 1048576 | 2097152;
        if flags & !(FLOATS | INTS | TEXT | BOOLS) != 0 { return None; }
        for bit in 0..25 {
            let mask = 1 << bit;
            if flags & mask == 0 { continue; }
            if mask & FLOATS != 0 {
                if !f32::from_bits(word(bytes)?).is_finite() { return None; }
            } else if mask & INTS != 0 {
                word(bytes)?;
            } else if mask & TEXT != 0 {
                let (length, tail) = bytes.split_first_chunk::<2>()?;
                let (text, tail) = tail.split_at_checked(u16::from_be_bytes(*length) as usize)?;
                std::str::from_utf8(text).ok()?;
                *bytes = tail;
            }
        }
        bytes.is_empty().then_some(())
    }
    read(&mut bytes).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baked_rolling_pin_and_exact_boundaries() {
        let mut body = 0x01800219u32.to_be_bytes().to_vec();
        for value in [1.1f32, 0.2, 0.5, 0.67, 0., 0.] { body.extend(value.to_be_bytes()); }
        assert!(valid(&body));
        for n in 0..body.len() { assert!(!valid(&body[..n])); }
        body.push(0);
        assert!(!valid(&body));
    }
    #[test]
    fn attachments_and_nonfinite_overrides_are_not_plain_weapons() {
        assert!(!valid(&1024u32.to_be_bytes()));
        assert!(!valid(&(1u32 << 25).to_be_bytes()));
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend(f32::NAN.to_be_bytes());
        assert!(!valid(&body));
        assert!(valid(&0u32.to_be_bytes()));
    }
}
