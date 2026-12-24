//! Build 42 retains the original Recipe source catalogue alongside
//! CraftRecipe. A loaded source list alone never authorizes a craft.
use super::*;
use crate::server::strings::{nonblank, qualify, trimmed, variable};

pub(super) struct Legacy {
    pub name: String,
    pub sources: Vec<Source>,
}
pub(super) struct Source {
    pub keep: bool,
    pub destroy: bool,
    pub count: f32,
    pub uses: f32,
    pub names: Vec<(String, String)>,
}
pub(super) struct ResultSpec {
    pub module: Option<String>,
    pub name: String,
    pub count: i32,
    pub drain_count: i32,
}
fn quantity<'a>(text: &'a str, separator: char, default: f32) -> Option<(&'a str, f32)> {
    let Some((left, right)) = text.split_once(separator) else {
        return Some((text, default));
    };
    let amount = trimmed(right).parse::<f32>().ok()?;
    (amount > 0. && amount <= 65535.).then(|| (trimmed(left), amount))
}
fn resource(item: &str) -> bool {
    if item.len() > 128 {
        return false;
    }
    match item.split_once('.') {
        Some((module, short)) => variable(module) && variable(short),
        None => variable(item),
    }
}
impl Source {
    pub(super) fn parse_source(
        line: &str,
        late_bound: bool,
        mut resolve: impl FnMut(&str) -> Option<String>,
    ) -> Option<Self> {
        let (raw, count) = quantity(trimmed(line), '=', 1.)?;
        let (keep, raw) = raw
            .strip_prefix("keep ")
            .map_or((false, raw), |rest| (true, rest));
        let (raw, uses) = quantity(raw, ';', 0.)?;
        let (destroy, raw) = raw
            .strip_prefix("destroy ")
            .map_or((false, raw), |rest| (true, rest));
        let mut names = Vec::new();
        if raw != "null" {
            for item in raw.split('/') {
                let callback = late_bound && item.len() <= 128 && item.strip_prefix('[')
                    .and_then(|name| name.strip_suffix(']'))
                    .is_some_and(|name| name.split('.').all(variable));
                if names.len() >= LIMIT || !(resource(item) || callback) {
                    return None;
                }
                let canonical = if item == "Water" || item.contains('.') {
                    item.to_owned()
                } else {
                    resolve(item)?
                };
                names.push((item.to_owned(), canonical));
            }
        }
        Some(Self {
            count,
            uses,
            keep,
            destroy,
            names,
        })
    }
}
impl ResultSpec {
    pub(super) fn parse_result(line: &str) -> Option<Self> {
        fn integer(s: &str, sep: char, default: i32) -> Option<(&str, i32)> {
            let Some((name, n)) = s.split_once(sep) else {
                return Some((s, default));
            };
            let n = trimmed(n).parse::<i32>().ok()?;
            (1..=65535).contains(&n).then_some((trimmed(name), n))
        }
        let (name, count) = integer(trimmed(line), '=', 1)?;
        let (name, drain_count) = integer(name, ';', 0)?;
        if !resource(name) {
            return None;
        }
        let (module, name) = name
            .split_once('.')
            .map_or((None, name), |(m, n)| (Some(m.to_owned()), n));
        Some(Self {
            module,
            name: name.to_owned(),
            count,
            drain_count,
        })
    }
}
impl Legacy {
    pub(super) fn parse_recipe(name: &str, data: &mut &str, defs: &Definitions) -> Option<Self> {
        if nonblank(Some(name))?.len() > 123
            || name.contains(['.', ':', '=', '/'])
            || name.chars().any(char::is_control)
        {
            return None;
        }
        let mut sources = Vec::new();
        let mut seen_override = false;
        loop {
            let (line, end) = source::token(data)?;
            if (line, end) == ("", b'}') {
                break;
            }
            if !matches!(end, b',' | b'}') || line.is_empty() {
                return None;
            }
            if let Some((key, value)) = line.split_once(':') {
                // Load accepts Override but does not call DoResult for
                // colon fields. Never invent a result or discard a callback.
                if !trimmed(key).eq_ignore_ascii_case("Override")
                    || seen_override
                    || !["true", "false"]
                        .iter()
                        .any(|v| trimmed(value).eq_ignore_ascii_case(v))
                {
                    return None;
                }
                seen_override = true;
            } else {
                if sources.len() >= LIMIT {
                    return None;
                }
                let source = Source::parse_source(line, false, |name| {
                    defs.registry(name)?;
                    Some(qualify("Base", name))
                })?;
                sources.push(source);
            }
            if end == b'}' {
                break;
            }
        }
        (!sources.is_empty()).then(|| Self {
            name: name.to_owned(),
            sources,
        })
    }
    pub(super) fn needed(&self) -> i32 {
        self.sources
            .iter()
            .filter(|s| !s.names.is_empty())
            .fold(0, |n, s| (n as f32 + s.count) as i32)
    }
}
