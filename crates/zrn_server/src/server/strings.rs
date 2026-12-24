//! Script identifiers and names use three different notions of whitespace.
//! Delimiter trimming uses String.trim, while a blank field follows
//! Character.isWhitespace. Keep the latter distinct from Unicode White_Space.
pub(super) fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c <= '\u{20}')
}
// Java's default regex \s includes vertical tab and excludes Unicode spaces.
// The fluid component parser supplies a single trimmed line. The surrounding
// dots in String.matches cannot consume any additional line terminator.
pub(super) fn contains_whitespace(text: &str) -> bool {
    let mut term = false;
    let mut found = false;
    for c in text.chars() {
        match c {
            '\n' | '\r' if !term => {
                term = true;
                found = true;
            }
            '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => return false,
            ' ' | '\t' | '\u{b}' | '\u{c}' => found = true,
            _ => {}
        }
    }
    found
}
pub(super) fn remove_whitespace(text: &str) -> String {
    text.chars()
        .filter(|&c| !matches!(c, ' ' | '\t'..='\r'))
        .collect()
}
pub(super) fn whitespace(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| {
            matches!(c,
        '\t'..='\r'|'\u{1c}'..=' '|'\u{1680}'|'\u{2000}'..='\u{2006}'|
        '\u{2008}'..='\u{200a}'|'\u{2028}'|'\u{2029}'|'\u{205f}'|'\u{3000}')
        })
}
pub(super) fn nonblank(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.is_empty() && !whitespace(s))
}
pub(super) fn variable(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
pub(super) fn trim_prefix<'a>(s: &'a str, prefix: &str) -> &'a str {
    s.strip_prefix(prefix).unwrap_or(s)
}
pub(super) fn trim_suffix<'a>(s: &'a str, suffix: &str) -> &'a str {
    s.strip_suffix(suffix).unwrap_or(s)
}
pub(super) fn unquote(s: &str, trim: bool) -> &str {
    let s = if trim { trimmed(s) } else { s };
    s.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(s)
}
pub(super) fn contains_double_dot(s: &str) -> bool {
    s.contains("..") || s.contains("\0.\0.")
}
pub(super) fn boolean(s: &str) -> Option<bool> {
    let s = trimmed(s);
    if s.eq_ignore_ascii_case("true") || matches!(s, "1" | "1.0") {
        Some(true)
    } else if s.eq_ignore_ascii_case("false") || matches!(s, "0" | "0.0") {
        Some(false)
    } else {
        None
    }
}
// Match the signed decimal and hexadecimal strings consumed by Float.parseFloat.
// Convert directly to the requested precision. Reading a decimal as f64 and
// narrowing it can round a value on the wrong side of an f32 midpoint.
pub(super) fn floating(value: &str, single: bool) -> Option<f64> {
    let s = trimmed(value);
    match s {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        "NaN" | "+NaN" | "-NaN" => return Some(f64::NAN),
        _ => {}
    }
    let number = s.strip_suffix(['d','D','f','F']).unwrap_or(s);
    let unsigned = number.strip_prefix(['+','-']).unwrap_or(number);
    if let Some(hex) = unsigned.strip_prefix("0x").or_else(|| unsigned.strip_prefix("0X")) {
        let value = hex_float(hex, single)?;
        return Some(if number.starts_with('-') { -value } else { value });
    }
    if !number.bytes().all(|b| b.is_ascii_digit() || b".+-eE".contains(&b)) { return None; }
    if single { number.parse::<f32>().ok().map(f64::from) } else { number.parse().ok() }
}

fn hex_float(text: &str, single: bool) -> Option<f64> {
    let (digits,power) = text.split_once(['p','P'])?;
    let exponent = power.strip_prefix(['+','-']).unwrap_or(power);
    if exponent.is_empty() { return None; }
    let mut exp = 0_i64;
    for b in exponent.bytes() {
        if !b.is_ascii_digit() { return None; }
        exp = (exp * 10 + i64::from(b - b'0')).min(1_i64 << 40);
    }
    if power.starts_with('-') { exp = -exp; }
    // A retained prefix of at least 60 significant bits leaves a guard bit for
    // either width. A discarded nonzero digit breaks a tie toward the larger value.
    let (mut value,mut dot,mut sticky,mut seen) = (0_u64,false,false,false);
    for ch in digits.chars() {
        if ch == '.' && !dot { dot = true; continue; }
        let next = u64::from(ch.to_digit(16)?);
        seen = true;
        if dot { exp -= 4; }
        if value < 1_u64 << 60 {
            value = (value << 4) | next;
        } else {
            sticky |= next != 0;
            exp += 4;
        }
    }
    if !seen { return None; }
    if value == 0 { return Some(0.0); }
    let top = 63 - i64::from(value.leading_zeros());
    let (width, max, min) = if single { (24,127,-149) } else { (53,1023,-1074) };
    if top + exp > max { return Some(f64::INFINITY); }
    if top + exp < min - 1 { return Some(0.0); }
    let cut = (top + 1 - width).max(min - exp).max(0);
    if cut > 0 {
        let half = 1_u64 << (cut - 1);
        let rem = value & half.wrapping_mul(2).wrapping_sub(1);
        value = value.checked_shr(cut as u32).unwrap_or(0);
        if rem > half || (rem == half && (sticky || value & 1 != 0)) { value += 1; }
        exp += cut;
    }
    let scale = if exp < -1022 {
        f64::from_bits(1_u64 << (exp + 1074))
    } else {
        f64::from_bits(((exp + 1023) as u64) << 52)
    };
    let result = (value as f64) * scale;
    Some(if single { f64::from(result as f32) } else { result })
}

pub(super) fn integer(value: &str) -> Option<i32> {
    // Decimal script data uses the ASCII subset. Callers that accept spaces
    // apply String.trim first. A sign alone and overflow both fail.
    value.parse::<i32>().ok()
}

// The case-insensitive Java overloads use individual character mappings.
// Do not expand a ligature or the sharp s into multiple letters.
fn case_char(ch: char) -> char {
    if ch.is_ascii() { return ch.to_ascii_lowercase(); }
    let mut upper = ch.to_uppercase();
    let c = upper.next().unwrap_or(ch);
    let c = if upper.next().is_some() { ch } else { c };
    c.to_lowercase().next().unwrap_or(c)
}
pub(super) fn compare_case(a: &str, b: &str) -> i32 {
    for (x,y) in a.chars().zip(b.chars()) {
        if x == y { continue; }
        let diff = case_char(x) as i32 - case_char(y) as i32;
        if diff != 0 { return diff; }
    }
    a.encode_utf16().count() as i32 - b.encode_utf16().count() as i32
}
pub(super) fn equal_case(a: Option<&str>, b: Option<&str>) -> bool {
    compare_case(a.unwrap_or_default(), b.unwrap_or_default()) == 0
}
pub(super) fn starts_case(text: &str, prefix: &str) -> bool {
    let mut content = text.chars().map(case_char);
    prefix.chars().all(|c| content.next() == Some(case_char(c)))
}
pub(super) fn ends_case(text: &str, suffix: &str) -> bool {
    let mut content=text.chars().rev().map(case_char);
    suffix.chars().rev().all(|c|content.next()==Some(case_char(c)))
}
pub(super) fn contains_case(text: &str, part: &str) -> bool {
    let normalized = |s: &str| s.chars().map(case_char).collect::<String>();
    normalized(text).contains(&normalized(part))
}
pub(super) fn without_bom(text: &str) -> &str {
    trim_prefix(text, "\u{feff}")
}
pub(super) fn qualify(module: &str, name: &str) -> String {
    if name.contains('.') {
        name.to_owned()
    } else {
        format!("{module}.{name}")
    }
}
// Strip only a caller-approved module. Ignoring an unknown module would
// alias the same short name in Base when resolving an immutable registry.
pub(super) fn base_name(name: &str) -> Option<&str> {
    let short = match name.split_once('.') {
        Some(("Base", s)) => s,
        Some(_) => return None,
        None => name,
    };
    (!short.contains('.')).then_some(short)
}
