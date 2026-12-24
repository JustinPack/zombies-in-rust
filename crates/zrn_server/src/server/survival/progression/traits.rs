//! Server-driven changes to one trait family at a time. The save also
//! contains names which are not interpreted by the native host. Preserve
//! their exact encodings and sequence across a level or weight transition.
use super::*;

pub(in crate::server::survival) fn group_table(
    input: &mut &[u8],
    group: &[&str],
    chosen: Option<&str>,
) -> io::Result<Option<Vec<u8>>> {
    let mut table = vec![0; 4];
    let mut retained = 0u32;
    let prior = stock::int(input).ok_or_else(invalid)?;
    if prior > 256 {
        return Err(invalid());
    }
    for _ in 0..prior {
        let start = *input;
        let name = std::str::from_utf8(stock::text(input, 128).ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        let (namespace, path) = name.split_once(':').unwrap_or(("base", name));
        if namespace.eq_ignore_ascii_case("base")
            && group.iter().any(|id| path.eq_ignore_ascii_case(id))
        {
            continue;
        }
        table.extend_from_slice(&start[..start.len() - input.len()]);
        retained += 1;
    }
    if let Some(path) = chosen {
        if retained == 256 {
            return Ok(None);
        }
        stock::utf(&mut table, format!("base:{path}").as_bytes());
        retained += 1;
    }
    table[..4].copy_from_slice(&retained.to_be_bytes());
    Ok(Some(table))
}

impl Progress {
    // XpUpdate.levelPerk reassigns only the family for the skill whose
    // level changed, including losses. Level five has no passive trait.
    pub(super) fn passive_level(&mut self, skill: &str, level: u8) -> io::Result<bool> {
        let group = match skill {
            "Strength" => ["weak", "feeble", "stout", "strong"],
            "Fitness" => ["unfit", "out of shape", "fit", "athletic"],
            _ => return Ok(true),
        };
        let chosen = match level {
            0..=1 => Some(group[0]),
            2..=4 => Some(group[1]),
            5 => None,
            6..=8 => Some(group[2]),
            9..=10 => Some(group[3]),
            _ => return Err(invalid()),
        };
        self.replace_group(&group, chosen)
    }
    pub(super) fn replace_group(&mut self, group: &[&str], chosen: Option<&str>) -> io::Result<bool> {
        let mut globals = self.header.as_slice();
        let Some(mut header) = group_table(&mut globals, group, chosen)? else {
            return Ok(false);
        };
        if globals.len() != 12 {
            return Err(invalid());
        }
        header.extend_from_slice(globals);
        self.header = header;
        for &path in group {
            self.traits.remove(path);
        }
        if let Some(path) = chosen {
            self.traits.insert(path.to_owned());
        }
        Ok(true)
    }
}
