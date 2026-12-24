//! IsoMovingObject's optional v251 table precedes the descriptor. Only
//! server-owned character records pass here. Never import a client's table.
use super::*;

const TABLE: usize = 26;
const FIELDS: [&str; 4] = [
    "strengthUpTimer",
    "fitnessUpTimer",
    "strengthMod",
    "fitnessMod",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) struct Inactivity {
    pub minutes: [i32; 2],
    pub period: [i32; 2],
}

impl Inactivity {
    // Accept the original table-free prefix or exactly the four numeric
    // fields we emit. Reject unrecognized records without rewriting them.
    pub(in crate::server) fn prefix(body: &[u8]) -> Option<(Self, usize)> {
        let mut b = body.get(TABLE..)?;
        let mut values = [-50000, -50000, 0, 0];
        match byte(&mut b)? {
            0 => (),
            1 if u32be(&mut b)? == 4 => {
                let mut seen = [false; 4];
                for _ in FIELDS {
                    if byte(&mut b)? != 0 {
                        return None;
                    }
                    let name = string(&mut b, 32)?;
                    let index = FIELDS.iter().position(|&key| key == name)?;
                    if seen[index] || byte(&mut b)? != 1 {
                        return None;
                    }
                    seen[index] = true;
                    let n = f64::from_be_bytes(take(&mut b, 8)?.try_into().ok()?);
                    let value = n as i32;
                    if f64::from(value) != n
                        || index < 2 && (!(-50000..=31000).contains(&value) || value % 10 != 0)
                        || index >= 2 && !matches!(value, 0 | 16..=25)
                    {
                        return None;
                    }
                    values[index] = value;
                }
            }
            _ => return None,
        }
        if byte(&mut b)? != 1 {
            return None;
        }
        let [strength, fitness, first, second] = values;
        Some((
            Self {
                minutes: [strength, fitness],
                period: [first, second],
            },
            body.len() - b.len(),
        ))
    }

    pub(in crate::server) fn store(self, body: &mut Vec<u8>, descriptor: usize) {
        let mut table = vec![1];
        table.extend(4u32.to_be_bytes());
        let values = self.minutes.into_iter().chain(self.period);
        for (key, value) in FIELDS.into_iter().zip(values) {
            table.push(0);
            put_text(&mut table, key);
            table.push(1);
            table.extend(f64::from(value).to_be_bytes());
        }
        // Preserve the descriptor-present byte immediately before its ID.
        body.splice(TABLE..descriptor - 1, table);
    }
}
