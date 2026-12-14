// SPDX-License-Identifier: GPL-3.0-or-later
//! LiveCinema (.lcm) timelines.
//!
//! The format is undocumented; this reader was worked out from the files
//! these games ship (versions 108 and 112). Layout, little endian:
//!
//! ```text
//! "LiveCinema" + 3-digit version
//! u32 width, u32 height, ...       record count (u32) at 0x26
//! records from 0x2a, each:
//!   u8 kind, i32 parent, u32 duration, u32 track, u32 start   (1/60 s)
//!   kind 0  image:  i32 anchor x/y @28/@32, position start @36/@40,
//!                   end @44/@48; v112: "transparent" flags for start/end
//!                   u8 @87/@91 (non-zero: invisible at that keyframe),
//!                   scale start f64 @70/@78 (v108 @62/@70);
//!                   then u32 length + Shift-JIS path at @163 (v108 @139)
//!   kind 2  rect:   black fill; position @28/@32, size start @54/@58,
//!                   end @62/@66; v112: opacity start/end u8 @46/@50
//!                   (0 transparent .. 255 opaque); 144 bytes (v108 128)
//!   kind 4  sound:  u32 length + path at @28, then 18 bytes
//!                   (u32 volume, 0..1000, first)
//! ```
//!
//! Higher tracks draw on top. Paths are relative to the .lcm file.

/// Timeline ticks per second.
pub const FPS: u64 = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Image { path: String, anchor: (f32, f32), scale0: (f32, f32), scale1: (f32, f32) },
    Rect { size0: (f32, f32), size1: (f32, f32) },
    Sound { path: String, volume: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rec {
    pub kind: Kind,
    pub track: u32,
    pub start: u64,
    pub dur: u64,
    pub pos0: (f32, f32),
    pub pos1: (f32, f32),
    pub op0: f32,
    pub op1: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lcm {
    pub width: u32,
    pub height: u32,
    pub recs: Vec<Rec>,
    /// Length in ticks.
    pub length: u64,
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
fn i32_at(d: &[u8], o: usize) -> Option<f32> {
    u32_at(d, o).map(|v| v as i32 as f32)
}
fn f64_at(d: &[u8], o: usize) -> Option<f32> {
    let b = d.get(o..o + 8)?;
    let v = f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32;
    Some(if v.is_finite() && v != 0.0 { v } else { 1.0 })
}
fn shown(flag: u8) -> f32 {
    if flag == 0 { 1.0 } else { 0.0 }
}
fn sjis_path(d: &[u8], o: usize) -> Option<(String, usize)> {
    let n = u32_at(d, o)? as usize;
    let raw = d.get(o + 4..o + 4 + n)?;
    let (s, _, _) = encoding_rs::SHIFT_JIS.decode(raw);
    Some((s.into_owned(), 4 + n))
}

/// Resolve `rel` (backslashes, may contain `..`) against the directory of `base`.
pub fn join(base: &str, rel: &str) -> String {
    let base = base.replace('\\', "/");
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    let rel = rel.replace('\\', "/");
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

pub fn parse(d: &[u8]) -> Option<Lcm> {
    if d.len() < 0x2a || &d[..10] != b"LiveCinema" {
        return None;
    }
    let ver: u32 = std::str::from_utf8(&d[10..13]).ok()?.parse().ok()?;
    let v112 = ver >= 112;
    let width = u32_at(d, 13)?;
    let height = u32_at(d, 17)?;
    let count = u32_at(d, 0x26)? as usize;
    let mut p = 0x2a;
    let mut recs = Vec::with_capacity(count);
    for _ in 0..count {
        let r = d.get(p..)?;
        let k = r[0];
        let dur = u32_at(r, 5)? as u64;
        let track = u32_at(r, 9)?;
        let start = u32_at(r, 13)? as u64;
        let (kind, size, op0, op1, pos0, pos1) = match k {
            0 => {
                let fixed = if v112 { 163 } else { 139 };
                let (path, n) = sjis_path(r, fixed)?;
                let s = if v112 { 70 } else { 62 };
                let anchor = (i32_at(r, 28)?, i32_at(r, 32)?);
                let scale0 = (f64_at(r, s)?, f64_at(r, s + 8)?);
                let scale1 = (f64_at(r, s + 60)?, f64_at(r, s + 68)?);
                let (o0, o1) = if v112 { (shown(r[87]), shown(r[91])) } else { (1.0, 1.0) };
                let pos0 = (i32_at(r, 36)?, i32_at(r, 40)?);
                let pos1 = (i32_at(r, 44)?, i32_at(r, 48)?);
                (Kind::Image { path, anchor, scale0, scale1 }, fixed + n, o0, o1, pos0, pos1)
            }
            2 => {
                let size0 = (i32_at(r, 54)?, i32_at(r, 58)?);
                let size1 = if v112 { (i32_at(r, 62)?, i32_at(r, 66)?) } else { size0 };
                let (o0, o1) = if v112 { (r[46] as f32 / 255.0, r[50] as f32 / 255.0) } else { (1.0, 1.0) };
                let pos = (i32_at(r, 28)?, i32_at(r, 32)?);
                (Kind::Rect { size0, size1 }, if v112 { 144 } else { 128 }, o0, o1, pos, pos)
            }
            4 => {
                let (path, n) = sjis_path(r, 28)?;
                let vol = u32_at(r, 28 + n).unwrap_or(1000).min(1000) as f32 / 1000.0;
                (Kind::Sound { path, volume: vol }, 28 + n + 18, 1.0, 1.0, (0.0, 0.0), (0.0, 0.0))
            }
            _ => return None,
        };
        recs.push(Rec { kind, track, start, dur, pos0, pos1, op0, op1 });
        p += size;
    }
    let length = recs.iter().map(|r| r.start + r.dur).max().unwrap_or(0);
    Some(Lcm { width, height, recs, length })
}

/// One thing to draw at a moment of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    Image { path: String, x: f32, y: f32, sx: f32, sy: f32, alpha: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32, alpha: f32 },
}

fn lerp(a: f32, b: f32, u: f32) -> f32 {
    a + (b - a) * u
}

impl Lcm {
    /// What is visible `ms` milliseconds in, bottom track first.
    pub fn frame(&self, ms: u64) -> Vec<Shot> {
        let tick = ms * FPS / 1000;
        let mut live: Vec<&Rec> = self.recs.iter().filter(|r| tick >= r.start && tick < r.start + r.dur.max(1)).collect();
        live.sort_by_key(|r| r.track);
        live.iter()
            .filter_map(|r| {
                let u = if r.dur > 1 { (tick - r.start) as f32 / (r.dur - 1) as f32 } else { 0.0 };
                let u = u.clamp(0.0, 1.0);
                let x = lerp(r.pos0.0, r.pos1.0, u);
                let y = lerp(r.pos0.1, r.pos1.1, u);
                let alpha = lerp(r.op0, r.op1, u);
                match &r.kind {
                    Kind::Image { path, anchor, scale0, scale1 } => {
                        let sx = lerp(scale0.0, scale1.0, u);
                        let sy = lerp(scale0.1, scale1.1, u);
                        Some(Shot::Image { path: path.clone(), x: x - anchor.0 * sx, y: y - anchor.1 * sy, sx, sy, alpha })
                    }
                    Kind::Rect { size0, size1 } => Some(Shot::Rect {
                        x,
                        y,
                        w: lerp(size0.0, size1.0, u),
                        h: lerp(size0.1, size1.1, u),
                        alpha,
                    }),
                    Kind::Sound { .. } => None,
                }
            })
            .collect()
    }

    pub fn length_ms(&self) -> u64 {
        self.length * 1000 / FPS
    }

    /// Sounds and their start times in ms.
    pub fn sounds(&self) -> impl Iterator<Item = (usize, u64, &str, f32)> {
        self.recs.iter().enumerate().filter_map(|(i, r)| match &r.kind {
            Kind::Sound { path, volume } => Some((i, r.start * 1000 / FPS, path.as_str(), *volume)),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec_header(k: u8, dur: u32, track: u32, start: u32, len: usize) -> Vec<u8> {
        let mut r = vec![0u8; len];
        r[0] = k;
        r[1..5].copy_from_slice(&(-1i32).to_le_bytes());
        r[5..9].copy_from_slice(&dur.to_le_bytes());
        r[9..13].copy_from_slice(&track.to_le_bytes());
        r[13..17].copy_from_slice(&start.to_le_bytes());
        r
    }

    fn file(recs: &[Vec<u8>]) -> Vec<u8> {
        let mut d = b"LiveCinema112".to_vec();
        d.extend(1024u32.to_le_bytes());
        d.extend(768u32.to_le_bytes());
        d.resize(0x26, 0);
        d.extend((recs.len() as u32).to_le_bytes());
        for r in recs {
            d.extend(r);
        }
        d
    }

    #[test]
    fn image_scroll_and_fade() {
        let mut img = rec_header(0, 61, 1, 60, 163);
        img[40..44].copy_from_slice(&768i32.to_le_bytes());
        img[48..52].copy_from_slice(&(-768i32).to_le_bytes());
        for o in [70, 78, 130, 138] {
            img[o..o + 8].copy_from_slice(&1.0f64.to_le_bytes());
        }
        img[91] = 1; // fades out
        img.extend(5u32.to_le_bytes());
        img.extend(b"a.gal");
        let mut rect = rec_header(2, 10, 2, 0, 144);
        rect[28..32].copy_from_slice(&5i32.to_le_bytes());
        rect[46] = 255;
        rect[50] = 1;
        rect[54..58].copy_from_slice(&1024i32.to_le_bytes());
        rect[58..62].copy_from_slice(&768i32.to_le_bytes());
        rect[62..66].copy_from_slice(&1024i32.to_le_bytes());
        rect[66..70].copy_from_slice(&768i32.to_le_bytes());
        let mut snd = rec_header(4, 120, 3, 0, 28);
        snd.extend(5u32.to_le_bytes());
        snd.extend(b"s.ogg");
        snd.extend(500u32.to_le_bytes());
        snd.extend([0u8; 14]);
        let l = parse(&file(&[img, rect, snd])).unwrap();
        assert_eq!(l.recs.len(), 3);
        assert_eq!(l.length, 121);
        assert_eq!(l.length_ms(), 2016);
        // 1 s in: image starts at the bottom, fully opaque.
        match &l.frame(1000)[0] {
            Shot::Image { y, alpha, path, .. } => {
                assert_eq!(path, "a.gal");
                assert_eq!(*y, 768.0);
                assert!((*alpha - 1.0).abs() < 1e-6);
            }
            s => panic!("{s:?}"),
        }
        // Last tick: at the top, nearly clear.
        match &l.frame(2000)[0] {
            Shot::Image { y, alpha, .. } => {
                assert_eq!(*y, -768.0);
                assert!(*alpha < 0.01);
            }
            s => panic!("{s:?}"),
        }
        // The rect is drawn at tick 0 opaque, above nothing else.
        match &l.frame(0)[0] {
            Shot::Rect { x, w, h, alpha, .. } => {
                assert_eq!(*x, 5.0);
                assert_eq!((*w, *h), (1024.0, 768.0));
                assert!((*alpha - 1.0).abs() < 1e-6);
            }
            s => panic!("{s:?}"),
        }
        let s: Vec<_> = l.sounds().collect();
        assert_eq!(s, vec![(2, 0, "s.ogg", 0.5)]);
    }

    #[test]
    fn join_paths() {
        assert_eq!(join("グラフィック/ed/a/ed.lcm", "..\\..\\..\\サウンド\\x.ogg"), "サウンド/x.ogg");
        assert_eq!(join("g/ed/ed.lcm", "1.gal"), "g/ed/1.gal");
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse(b"not a cinema file at all, not at all, nope....").is_none());
    }
}
