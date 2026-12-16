// SPDX-License-Identifier: GPL-3.0-or-later
//! Rich text of message rows: <color>, <size>, <b>, <speed>, <param=...>.

use crate::expr::Params;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// RGBA, or None for the text component's own colour.
    pub color: Option<[u8; 4]>,
    /// Absolute size in UI units, or None for the component's size.
    pub size: Option<f32>,
    pub bold: bool,
    /// Seconds per character override from <speed>, if any.
    pub speed: Option<f32>,
}

impl Default for Style {
    fn default() -> Self {
        Style { color: None, size: None, bold: false, speed: None }
    }
}

/// One character with its style. Newlines are kept as '\n'.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub ch: char,
    pub style: Style,
}

const NAMED: [(&str, [u8; 4]); 12] = [
    ("black", [0, 0, 0, 255]),
    ("white", [255, 255, 255, 255]),
    ("red", [255, 0, 0, 255]),
    ("green", [0, 128, 0, 255]),
    ("blue", [0, 0, 255, 255]),
    ("yellow", [255, 235, 4, 255]),
    ("orange", [255, 165, 0, 255]),
    ("purple", [128, 0, 128, 255]),
    ("grey", [128, 128, 128, 255]),
    ("gray", [128, 128, 128, 255]),
    ("cyan", [0, 255, 255, 255]),
    ("magenta", [255, 0, 255, 255]),
];

pub fn parse_color(s: &str) -> Option<[u8; 4]> {
    let s = s.trim().trim_matches('"');
    if let Some(h) = s.strip_prefix('#') {
        let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        return match h.len() {
            6 => Some([v(0)?, v(2)?, v(4)?, 255]),
            8 => Some([v(0)?, v(2)?, v(4)?, v(6)?]),
            3 => {
                let c = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|x| x * 17);
                Some([c(0)?, c(1)?, c(2)?, 255])
            }
            _ => None,
        };
    }
    NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(s)).map(|(_, c)| *c)
}

/// Replace <param=name> with the parameter's value (also used for names).
pub fn subst_params(s: &str, params: &Params) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = match tail.find('>') {
            Some(e) => e,
            None => {
                out.push_str(tail);
                return out;
            }
        };
        let tag = &tail[1..end];
        let t = tag.trim();
        if let Some(v) = t.strip_prefix("param").map(str::trim_start).and_then(|x| x.strip_prefix('=')) {
            out.push_str(&params.get(v.trim()).map(|v| v.text()).unwrap_or_default());
        } else {
            out.push_str(&tail[..=end]);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Parse message text into styled characters. Unknown tags are dropped.
pub fn parse(src: &str, params: &Params) -> Vec<Glyph> {
    let src = subst_params(src, params);
    let mut out = Vec::new();
    let mut stack: Vec<Style> = vec![Style::default()];
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            if let Some(len) = chars[i..].iter().position(|&x| x == '>') {
                let tag: String = chars[i + 1..i + len].iter().collect();
                if apply_tag(tag.trim(), &mut stack) {
                    i += len + 1;
                    continue;
                }
            }
        }
        if c == '\\' && chars.get(i + 1) == Some(&'n') {
            out.push(Glyph { ch: '\n', style: *stack.last().unwrap() });
            i += 2;
            continue;
        }
        if c != '\r' {
            out.push(Glyph { ch: c, style: *stack.last().unwrap() });
        }
        i += 1;
    }
    out
}

/// Handle one tag; false if it is not a tag (so the text is shown as is).
fn apply_tag(tag: &str, stack: &mut Vec<Style>) -> bool {
    let cur = *stack.last().unwrap();
    if let Some(name) = tag.strip_prefix('/') {
        let name = name.trim().to_ascii_lowercase();
        if ["color", "size", "b", "speed", "i", "u", "s", "ruby"].contains(&name.as_str()) {
            if stack.len() > 1 {
                stack.pop();
            }
            return true;
        }
        return false;
    }
    let (name, val) = match tag.find('=') {
        Some(p) => (tag[..p].trim().to_ascii_lowercase(), tag[p + 1..].trim()),
        None => (tag.to_ascii_lowercase(), ""),
    };
    let mut s = cur;
    match name.as_str() {
        "color" => s.color = parse_color(val).or(cur.color),
        "size" => {
            let v = val.trim_end_matches('%');
            if let Ok(n) = v.parse::<f32>() {
                s.size = Some(if val.ends_with('%') { -n / 100.0 } else { n });
            }
        }
        "b" => s.bold = true,
        "speed" => s.speed = val.parse::<f32>().ok().map(|v| if v > 0.0 { 1.0 / v } else { 0.0 }),
        "i" | "u" | "s" | "ruby" => {}
        _ => return false,
    }
    stack.push(s);
    true
}

pub fn plain(glyphs: &[Glyph]) -> String {
    glyphs.iter().map(|g| g.ch).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::Val;
    #[test]
    fn tags() {
        let mut p = Params::new();
        p.insert("player_name".into(), Val::Str("空午".into()));
        let g = parse("<param=player_name>は<color=#ff0000>赤</color>", &p);
        assert_eq!(plain(&g), "空午は赤");
        assert_eq!(g[3].style.color, Some([255, 0, 0, 255]));
        assert_eq!(g[2].style.color, None);
        assert_eq!(plain(&parse("a<</color>b", &p)), "a<b");
    }
}
