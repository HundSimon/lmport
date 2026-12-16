// SPDX-License-Identifier: GPL-3.0-or-later
//! SDL frontend for packs made from Utage games (game.json "engine": "utage").
//!
//! utcore runs the game; this draws the stage and the UI scene, plays the
//! sound, and turns touches and keys into UI events.

use crate::audio;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect as SRect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use utcore::engine::Wait;
use utcore::text::Glyph;
use utcore::ui::{color, fnum, NodeId, Rect};
use utcore::{App, AudioCmd, Request};

pub fn is_utage(pak: &mut lmcore::Pak) -> bool {
    pak.read("game.json")
        .and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok())
        .is_some_and(|j| j["engine"] == "utage")
}

struct Img {
    tex: Texture,
    w: u32,
    h: u32,
    used: u64,
}

struct Fonts {
    list: Vec<(String, fontdue::Font)>,
}

impl Fonts {
    /// The font chain for a language: its own script first, then the rest.
    fn order(&self, lang: &str) -> Vec<usize> {
        let first = match lang {
            "Korean" => "ko",
            "ChineseSimplified" => "sc",
            "ChineseTraditional" => "tc",
            "Thai" => "thsarabunnew",
            _ => "ja",
        };
        let mut v: Vec<usize> = (0..self.list.len()).collect();
        v.sort_by_key(|&i| if self.list[i].0 == first { 0 } else { 1 });
        v
    }
    fn pick(&self, order: &[usize], ch: char) -> usize {
        for &i in order {
            if self.list[i].1.lookup_glyph_index(ch) != 0 {
                return i;
            }
        }
        order[0]
    }
}

struct Gfx {
    tc: TextureCreator<WindowContext>,
    imgs: HashMap<String, Img>,
    bytes: usize,
    budget: usize,
    frame: u64,
    glyphs: HashMap<(usize, char, u32), Option<(Texture, i32, i32, u32, u32, f32)>>,
    atlases: HashMap<String, (u32, u32, Vec<u8>)>,
    /// The GPU's texture size limit (old devices: 2048).
    max_tex: u32,
}

/// Halve an RGBA image (2x2 box filter).
fn halve(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let mut sum = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                    sum += px[((sy * w + sx) * 4 + c) as usize] as u32;
                }
                out[((y * nw + x) * 4 + c) as usize] = (sum / 4) as u8;
            }
        }
    }
    (nw, nh, out)
}

fn decode_png(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|p| [*p, *p, *p, 255]).collect(),
        _ => return None,
    };
    Some((info.width, info.height, rgba))
}

fn sepia(px: &mut [u8]) {
    for p in px.chunks_mut(4) {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        p[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0) as u8;
        p[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0) as u8;
        p[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0) as u8;
    }
}

impl Gfx {
    /// A picture by key: "img/..png", "ui/..png", or "dice/..json#pattern";
    /// a "|sepia" suffix gives the sepia-toned version.
    fn image(&mut self, app: &mut App, key: &str) -> Option<&mut Img> {
        if !self.imgs.contains_key(key) {
            let (base, tone) = match key.strip_suffix("|sepia") {
                Some(b) => (b, true),
                None => (key, false),
            };
            if std::env::var("UT_DEBUG").is_ok() {
                eprintln!("load {key}");
            }
            let (w, h, mut px) = if let Some((entry, pat)) = base.split_once(".json#") {
                let entry = format!("{entry}.json");
                let entry = entry.as_str();
                self.dice(app, entry, pat)?
            } else {
                decode_png(&app.e.res.read(base)?)?
            };
            if tone {
                sepia(&mut px);
            }
            let (mut w, mut h) = (w, h);
            while w > self.max_tex || h > self.max_tex {
                let r = halve(w, h, &px);
                (w, h, px) = r;
            }
            let mut t = self.tc.create_texture_static(PixelFormatEnum::ABGR8888, w, h).ok()?;
            t.update(None, &px, w as usize * 4).ok()?;
            t.set_blend_mode(BlendMode::Blend);
            self.bytes += (w * h * 4) as usize;
            self.imgs.insert(key.to_string(), Img { tex: t, w, h, used: self.frame });
            self.evict();
        }
        let i = self.imgs.get_mut(key)?;
        i.used = self.frame;
        Some(i)
    }

    /// Assemble a Dicing pattern from its atlas cells.
    fn dice(&mut self, app: &mut App, entry: &str, pat: &str) -> Option<(u32, u32, Vec<u8>)> {
        let j = app.e.dice_json(entry)?.clone();
        let p = &j["patterns"][pat];
        let cell = j["cell"].as_u64()? as u32;
        let pad = j["pad"].as_u64()? as u32;
        let inner = cell - pad * 2;
        let (w, h) = (p["w"].as_u64()? as u32, p["h"].as_u64()? as u32);
        let atlas_name = p["atlas"].as_str()?.to_lowercase();
        let atlas_key = format!("{}/{atlas_name}.png", entry.trim_end_matches(".json"));
        if !self.atlases.contains_key(&atlas_key) {
            let a = decode_png(&app.e.res.read(&atlas_key)?)?;
            if self.atlases.len() > 6 {
                self.atlases.clear();
            }
            self.atlases.insert(atlas_key.clone(), a);
        }
        let (aw, ah, apx) = &self.atlases[&atlas_key];
        let per = aw / cell;
        let nx = w.div_ceil(inner);
        let ny = h.div_ceil(inner);
        let (fw, fh) = (nx * inner, ny * inner);
        let mut out = vec![0u8; (fw * fh * 4) as usize];
        let clear = p["clear"].as_i64().unwrap_or(-1);
        for (k, ci) in p["cells"].as_array()?.iter().enumerate() {
            let ci = ci.as_i64()?;
            if ci == clear {
                continue;
            }
            let ci = ci as u32;
            let (cx, cy) = (k as u32 % nx, k as u32 / nx); // cy from the bottom
            let (ax, ay) = ((ci % per) * cell + pad, (ci / per) * cell + pad); // ay from the bottom
            for row in 0..inner {
                // Row `row` from the top of the cell.
                let sy = ah - ay - inner + row;
                let dy = fh - (cy + 1) * inner + row;
                let s = ((sy * aw + ax) * 4) as usize;
                let d = ((dy * fw + cx * inner) * 4) as usize;
                let n = (inner * 4) as usize;
                if s + n <= apx.len() && d + n <= out.len() {
                    out[d..d + n].copy_from_slice(&apx[s..s + n]);
                }
            }
        }
        // Crop to the pattern size: the image sits at the bottom left.
        let top = fh - h;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let s = (((top + y) * fw) * 4) as usize;
            px.extend_from_slice(&out[s..s + (w * 4) as usize]);
        }
        Some((w, h, px))
    }

    fn evict(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        let mut v: Vec<(u64, String)> = self.imgs.iter().map(|(k, i)| (i.used, k.clone())).collect();
        v.sort();
        for (used, k) in v {
            if self.bytes <= self.budget * 3 / 4 || used + 2 >= self.frame {
                break;
            }
            if let Some(i) = self.imgs.remove(&k) {
                self.bytes -= (i.w * i.h * 4) as usize;
                unsafe { i.tex.destroy() };
            }
        }
    }

    fn glyph(&mut self, fonts: &Fonts, fi: usize, ch: char, size: u32) -> Option<&mut (Texture, i32, i32, u32, u32, f32)> {
        let key = (fi, ch, size);
        if !self.glyphs.contains_key(&key) {
            let (m, cov) = fonts.list[fi].1.rasterize(ch, size as f32);
            let g = if m.width == 0 || m.height == 0 {
                // Keep the advance for spaces.
                let t = self.tc.create_texture_static(PixelFormatEnum::ABGR8888, 1, 1).ok()?;
                Some((t, 0, 0, 0, 0, m.advance_width))
            } else {
                let rgba: Vec<u8> = cov.iter().flat_map(|a| [255, 255, 255, *a]).collect();
                let mut t = self.tc.create_texture_static(PixelFormatEnum::ABGR8888, m.width as u32, m.height as u32).ok()?;
                t.update(None, &rgba, m.width * 4).ok()?;
                t.set_blend_mode(BlendMode::Blend);
                Some((t, m.xmin, m.ymin, m.width as u32, m.height as u32, m.advance_width))
            };
            if self.glyphs.len() > 6000 {
                for (_, g) in self.glyphs.drain() {
                    if let Some(g) = g {
                        unsafe { g.0.destroy() };
                    }
                }
            }
            self.glyphs.insert(key, g);
        }
        self.glyphs.get_mut(&key).and_then(|g| g.as_mut())
    }
}

/// Text settings of a TMP or legacy Text component.
struct TextStyle {
    size: f32,
    min: f32,
    auto: bool,
    color: [f32; 4],
    h: i32, // 0 left 1 centre 2 right
    v: i32, // 0 top 1 middle 2 bottom
    wrap: bool,
    spacing: f32,
    bold: bool,
}

fn text_style(app: &App, n: NodeId) -> Option<TextStyle> {
    let node = &app.ui.nodes[n];
    for c in &node.comps {
        let d = &c.data;
        match c.kind.as_str() {
            "TextMeshProUGUI" => {
                let mut size = fnum(&d["m_fontSize"]);
                if size <= 0.0 {
                    size = fnum(&d["m_fontSizeBase"]).max(24.0);
                }
                // Per-language size from the localization text setting.
                for c2 in &node.comps {
                    if c2.kind == "UguiLocalizeTextSettingTMP" {
                        if let Some(list) = c2.data["settingList"].as_array() {
                            if let Some(e) = list.iter().find(|e| e["language"].as_str() == Some(app.lang_name())) {
                                let s = fnum(&e["fontSize"]);
                                if s > 0.0 {
                                    size = s;
                                }
                            }
                        }
                    }
                }
                let ha = d["m_HorizontalAlignment"].as_i64().unwrap_or(1);
                let va = d["m_VerticalAlignment"].as_i64().unwrap_or(256);
                let h = if ha & 2 != 0 { 1 } else if ha & 4 != 0 { 2 } else { 0 };
                let v = if va & (512 | 4096) != 0 { 1 } else if va & 1024 != 0 { 2 } else { 0 };
                return Some(TextStyle {
                    size,
                    min: fnum(&d["m_fontSizeMin"]).max(8.0),
                    auto: d["m_enableAutoSizing"].as_i64() == Some(1),
                    color: color(&d["m_fontColor"]),
                    h,
                    v,
                    wrap: d["m_enableWordWrapping"].as_i64() != Some(0) && d["m_TextWrappingMode"].as_i64() != Some(0),
                    spacing: fnum(&d["m_lineSpacing"]),
                    bold: d["m_fontStyle"].as_i64().unwrap_or(0) & 1 != 0,
                });
            }
            "Text" | "UguiNovelText" => {
                let f = &d["m_FontData"];
                let a = f["m_Alignment"].as_i64().unwrap_or(0);
                let size = fnum(&f["m_FontSize"]).max(14.0);
                return Some(TextStyle {
                    size,
                    min: fnum(&f["m_MinSize"]).max(8.0),
                    auto: f["m_BestFit"].as_i64() == Some(1),
                    color: color(&d["m_Color"]),
                    h: (a % 3) as i32,
                    v: (a / 3) as i32,
                    wrap: f["m_HorizontalOverflow"].as_i64() != Some(1),
                    spacing: (fnum(&f["m_LineSpacing"]) - 1.0) * 100.0,
                    bold: f["m_FontStyle"].as_i64().unwrap_or(0) & 1 != 0,
                });
            }
            _ => {}
        }
    }
    None
}

struct Line {
    start: usize,
    end: usize,
    width: f32,
    size: f32,
}

/// Break glyphs into lines that fit `width` (CJK breaks anywhere, Latin at spaces).
fn layout_lines(fonts: &Fonts, order: &[usize], gl: &[Glyph], base: f32, width: f32, wrap: bool) -> Vec<Line> {
    let adv = |g: &Glyph| -> f32 {
        let size = gsize(g, base);
        let fi = fonts.pick(order, g.ch);
        fonts.list[fi].1.metrics(g.ch, size).advance_width
    };
    let mut lines = Vec::new();
    let mut start = 0;
    let mut w = 0.0;
    let mut last_space: Option<usize> = None;
    let mut maxsize = base;
    let mut i = 0;
    while i < gl.len() {
        let g = &gl[i];
        if g.ch == '\n' {
            lines.push(Line { start, end: i, width: w, size: maxsize });
            start = i + 1;
            w = 0.0;
            last_space = None;
            maxsize = base;
            i += 1;
            continue;
        }
        let a = adv(g);
        if wrap && w + a > width && i > start {
            let brk = match last_space {
                Some(s) if s > start && !g.ch.is_whitespace() && is_latin(g.ch) => s,
                _ => i,
            };
            // Keep closing punctuation on the line it ends.
            let brk = if brk == i && "、。，．）」』！？…ー".contains(g.ch) { i + 1 } else { brk };
            let width_to = gl[start..brk.min(gl.len())].iter().map(|x| adv(x)).sum();
            lines.push(Line { start, end: brk.min(gl.len()), width: width_to, size: maxsize });
            start = brk.min(gl.len());
            while start < gl.len() && gl[start].ch == ' ' {
                start += 1;
            }
            w = gl[start..=i.max(start).min(gl.len() - 1)].iter().map(|x| adv(x)).sum::<f32>();
            if start > i {
                w = 0.0;
            }
            last_space = None;
            maxsize = base;
            i += 1;
            continue;
        }
        if g.ch == ' ' {
            last_space = Some(i + 1);
        }
        maxsize = maxsize.max(gsize(g, base));
        w += a;
        i += 1;
    }
    lines.push(Line { start, end: gl.len(), width: w, size: maxsize });
    lines
}

fn is_latin(c: char) -> bool {
    (c as u32) < 0x2E80 && !matches!(c as u32, 0x0E00..=0x0E7F)
}

fn gsize(g: &Glyph, base: f32) -> f32 {
    match g.style.size {
        Some(s) if s < 0.0 => base * -s,
        Some(s) => s,
        None => base,
    }
}

struct Ctx<'a> {
    canvas: &'a mut Canvas<Window>,
    gfx: &'a mut Gfx,
    fonts: &'a Fonts,
    /// Canvas units -> window pixels.
    scale: f32,
    off: (f32, f32),
}

impl Ctx<'_> {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Option<SRect> {
        let x0 = (self.off.0 + x * self.scale).round();
        let y0 = (self.off.1 + y * self.scale).round();
        let x1 = (self.off.0 + (x + w) * self.scale).round();
        let y1 = (self.off.1 + (y + h) * self.scale).round();
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(SRect::new(x0 as i32, y0 as i32, (x1 - x0) as u32, (y1 - y0) as u32))
    }

    fn clip(&mut self, c: Option<Rect>) {
        match c.and_then(|c| self.r(c.x, c.y, c.w, c.h)) {
            Some(r) => self.canvas.set_clip_rect(r),
            None => self.canvas.set_clip_rect(None),
        }
        if let Some(c) = c {
            if c.w <= 0.0 || c.h <= 0.0 {
                self.canvas.set_clip_rect(SRect::new(-10, -10, 1, 1));
            }
        }
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
        if let Some(r) = self.r(x, y, w, h) {
            self.canvas.set_blend_mode(BlendMode::Blend);
            self.canvas.set_draw_color(Color::RGBA((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (c[3] * 255.0) as u8));
            let _ = self.canvas.fill_rect(r);
        }
    }

    fn blit(&mut self, app: &mut App, key: &str, src: Option<SRect>, x: f32, y: f32, w: f32, h: f32, tint: [f32; 4]) {
        let Some(dst) = self.r(x, y, w, h) else { return };
        if let Some(img) = self.gfx.image(app, key) {
            img.tex.set_color_mod((tint[0] * 255.0) as u8, (tint[1] * 255.0) as u8, (tint[2] * 255.0) as u8);
            img.tex.set_alpha_mod((tint[3].clamp(0.0, 1.0) * 255.0) as u8);
            let _ = self.canvas.copy(&img.tex, src, dst);
        }
    }

    fn img_size(&mut self, app: &mut App, key: &str) -> Option<(u32, u32)> {
        self.gfx.image(app, key).map(|i| (i.w, i.h))
    }

    /// A sliced (nine patch) sprite.
    fn sliced(&mut self, app: &mut App, key: &str, r: Rect, border: [f32; 4], tint: [f32; 4], fill_center: bool) {
        let Some((iw, ih)) = self.img_size(app, key) else { return };
        let [l, b, rr, t] = border;
        let (iw, ih) = (iw as f32, ih as f32);
        // Shrink borders that do not fit.
        let k = ((r.w / (l + rr).max(1.0)).min(r.h / (t + b).max(1.0))).min(1.0);
        let (dl, dr, dt, db) = (l * k, rr * k, t * k, b * k);
        let xs = [(0.0, l, r.x, dl), (l, iw - l - rr, r.x + dl, r.w - dl - dr), (iw - rr, rr, r.x + r.w - dr, dr)];
        let ys = [(0.0, t, r.y, dt), (t, ih - t - b, r.y + dt, r.h - dt - db), (ih - b, b, r.y + r.h - db, db)];
        for (yi, &(sy, sh, dy, dh)) in ys.iter().enumerate() {
            for (xi, &(sx, sw, dx, dw)) in xs.iter().enumerate() {
                if xi == 1 && yi == 1 && !fill_center {
                    continue;
                }
                if sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0 {
                    continue;
                }
                let src = SRect::new(sx as i32, sy as i32, sw.max(1.0) as u32, sh.max(1.0) as u32);
                self.blit(app, key, Some(src), dx, dy, dw, dh, tint);
            }
        }
    }

    fn text(&mut self, app: &App, gl: &[Glyph], shown: usize, r: Rect, st: &TextStyle, alpha: f32) {
        if gl.is_empty() {
            return;
        }
        let order = self.fonts.order(app.lang_name());
        let mut size = st.size;
        let line_gap = |s: f32| s * (1.3 + st.spacing / 100.0);
        let mut lines = layout_lines(self.fonts, &order, gl, size, r.w, st.wrap);
        if st.auto {
            while size > st.min {
                let total: f32 = lines.iter().map(|l| line_gap(l.size)).sum();
                let widest = lines.iter().map(|l| l.width).fold(0.0, f32::max);
                if total <= r.h + 1.0 && widest <= r.w + 1.0 {
                    break;
                }
                size = (size - 2.0).max(st.min);
                lines = layout_lines(self.fonts, &order, gl, size, r.w, st.wrap);
            }
        }
        let total: f32 = lines.iter().map(|l| line_gap(l.size)).sum();
        let mut y = r.y + match st.v {
            1 => (r.h - total) / 2.0,
            2 => r.h - total,
            _ => 0.0,
        };
        for line in &lines {
            let lh = line_gap(line.size);
            let base_y = y + line.size * 1.05;
            let mut x = r.x + match st.h {
                1 => (r.w - line.width) / 2.0,
                2 => r.w - line.width,
                _ => 0.0,
            };
            for i in line.start..line.end {
                if i >= shown {
                    return;
                }
                let g = &gl[i];
                let gs = if g.style.size.is_some() { gsize(g, size) } else { size };
                let px = (gs * self.scale).round().max(4.0) as u32;
                let fi = self.fonts.pick(&order, g.ch);
                let c = g.style.color.map(|c| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0]).unwrap_or(st.color);
                let bold = st.bold || g.style.bold;
                let scale = self.scale;
                let (ox, oy) = self.off;
                if let Some((tex, xmin, ymin, w, h, adv)) = self.gfx.glyph(self.fonts, fi, g.ch, px) {
                    if *w > 0 {
                        tex.set_color_mod((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
                        tex.set_alpha_mod((c[3] * alpha * 255.0) as u8);
                        let gx = (ox + x * scale).round() as i32 + *xmin;
                        let gy = (oy + base_y * scale).round() as i32 - *ymin - *h as i32;
                        let _ = self.canvas.copy(tex, None, SRect::new(gx, gy, *w, *h));
                        if bold {
                            let _ = self.canvas.copy(tex, None, SRect::new(gx + 1, gy, *w, *h));
                        }
                    }
                    x += *adv / scale;
                }
            }
            y += lh;
        }
    }
}

fn node_tint(app: &App, n: NodeId) -> [f32; 4] {
    app.ui.nodes[n].tint.unwrap_or([1.0; 4])
}

fn mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

fn draw_node(cx: &mut Ctx, app: &mut App, n: NodeId) {
    let node = app.ui.nodes[n].clone();
    let alpha = node.alpha;
    if alpha <= 0.001 {
        return;
    }
    cx.clip(node.clip);
    let r = node.world;
    let tint = node_tint(app, n);
    for c in &node.comps {
        if !c.enabled {
            continue;
        }
        let d = &c.data;
        match c.kind.as_str() {
            "Image" if node.comps.iter().any(|m| m.kind == "Mask" && m.data["m_ShowMaskGraphic"].as_i64() == Some(0)) => {}
            "Image" => {
                let col = mul(mul(color(&d["m_Color"]), tint), [1.0, 1.0, 1.0, alpha]);
                let sprite = node.image.clone().or_else(|| d["m_Sprite"]["sprite"].as_str().map(|s| format!("ui/{s}.png")));
                match sprite {
                    Some(key) => {
                        let sk = key.trim_start_matches("ui/").trim_end_matches(".png").to_string();
                        let border = app.ui.sprites.get(&sk).copied().unwrap_or([0.0; 4]);
                        let ty = d["m_Type"].as_i64().unwrap_or(0);
                        if ty == 1 && border.iter().any(|&b| b > 0.0) && node.image.is_none() {
                            let ppu = fnum(&d["m_PixelsPerUnitMultiplier"]).max(0.01);
                            let b = border.map(|x| x / ppu);
                            cx.sliced(app, &key, r, b, col, d["m_FillCenter"].as_i64() != Some(0));
                        } else if ty == 3 && d["m_FillMethod"].as_i64() == Some(0) {
                            let amt = fnum(&d["m_FillAmount"]).clamp(0.0, 1.0);
                            if let Some((iw, ih)) = cx.img_size(app, &key) {
                                let src = SRect::new(0, 0, ((iw as f32 * amt) as u32).max(1), ih);
                                cx.blit(app, &key, Some(src), r.x, r.y, r.w * amt, r.h, col);
                            }
                        } else if d["m_PreserveAspect"].as_i64() == Some(1) || node.image.is_some() {
                            if let Some((iw, ih)) = cx.img_size(app, &key) {
                                let s = (r.w / iw as f32).min(r.h / ih as f32);
                                let (w, h) = (iw as f32 * s, ih as f32 * s);
                                cx.blit(app, &key, None, r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h, col);
                            }
                        } else {
                            cx.blit(app, &key, None, r.x, r.y, r.w, r.h, col);
                        }
                    }
                    None => cx.fill(r.x, r.y, r.w, r.h, col),
                }
            }
            "RawImage" => {
                let col = mul(mul(color(&d["m_Color"]), tint), [1.0, 1.0, 1.0, alpha]);
                let key = node.image.clone().or_else(|| d["m_Texture"]["image"].as_str().map(|s| format!("ui/{s}.png")));
                if let Some(key) = key {
                    if let Some((iw, ih)) = cx.img_size(app, &key) {
                        // Fit inside, keeping the aspect ratio.
                        let s = (r.w / iw as f32).min(r.h / ih as f32);
                        let (w, h) = (iw as f32 * s, ih as f32 * s);
                        cx.blit(app, &key, None, r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h, col);
                    }
                }
            }
            "AdvUguiMessageWindowFaceIcon" => {
                if let Some(key) = node.image.clone() {
                    if let Some((iw, ih)) = cx.img_size(app, &key) {
                        let s = (r.w / iw as f32).min(r.h / ih as f32);
                        let (w, h) = (iw as f32 * s, ih as f32 * s);
                        cx.blit(app, &key, None, r.x + (r.w - w) / 2.0, r.y + r.h - h, w, h, [1.0, 1.0, 1.0, alpha]);
                    }
                }
            }
            "TextMeshProUGUI" | "Text" | "UguiNovelText" => {
                let Some(mut st) = text_style(app, n) else { continue };
                st.color = mul(st.color, tint);
                st.size *= node.gscale;
                st.min *= node.gscale;
                if Some(n) == app.message_text {
                    let gl = app.e.glyphs.clone();
                    let shown = app.e.shown as usize;
                    cx.text(app, &gl, shown, r, &st, alpha);
                } else if let Some(t) = app.ui.text_of(n) {
                    let t = t.replace('\u{200b}', "");
                    if t.is_empty() {
                        continue;
                    }
                    let gl = utcore::text::parse(&t, &app.e.params);
                    cx.text(app, &gl, usize::MAX, r, &st, alpha);
                }
                break;
            }
            _ => {}
        }
    }
}

fn canvases(app: &App) -> Vec<(i64, usize, NodeId)> {
    let mut out = Vec::new();
    let mut idx = 0;
    let mut stack: Vec<NodeId> = app.ui.roots.iter().rev().copied().collect();
    while let Some(n) = stack.pop() {
        if let Some(c) = app.ui.comp(n, "Canvas") {
            let top = app.ui.is_root_canvas(n) || c.data["m_OverrideSorting"].as_i64() == Some(1);
            if top {
                let order = c.data["m_SortingOrder"].as_i64().unwrap_or(0);
                out.push((order, idx, n));
                idx += 1;
            }
        }
        stack.extend(app.ui.nodes[n].children.iter().rev());
    }
    out.sort();
    out
}

/// Nodes of a canvas, without nested canvases that sort on their own.
fn canvas_nodes(app: &App, root: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    fn walk(app: &App, n: NodeId, root: NodeId, out: &mut Vec<NodeId>) {
        let node = &app.ui.nodes[n];
        if !node.active || node.dead {
            return;
        }
        if n != root && app.ui.comp(n, "Canvas").is_some_and(|c| c.data["m_OverrideSorting"].as_i64() == Some(1)) {
            return;
        }
        out.push(n);
        for &k in &node.children {
            walk(app, k, root, out);
        }
    }
    if app.ui.visible(root) {
        walk(app, root, root, &mut out);
    }
    out
}

fn draw_stage(cx: &mut Ctx, app: &mut App, shake: (f32, f32)) {
    cx.canvas.set_clip_rect(None);
    let items = app.e.stage();
    let sep = app.e.sepia;
    let (sw, sh) = (app.ui.width, app.ui.height);
    for it in items {
        let key = if sep { format!("{}|sepia", it.key) } else { it.key.clone() };
        let (w, h) = app.e.pic_size(&it.key);
        let (w, h) = (w * it.scale, h * it.scale);
        let al = it.align.to_ascii_lowercase();
        let cx0 = sw / 2.0 + it.x + shake.0;
        let x = if al.contains("left") { it.x + shake.0 } else if al.contains("right") { sw - w + it.x + shake.0 } else { cx0 - w / 2.0 };
        let y = if al.starts_with("bottom") {
            sh - h - it.y + shake.1
        } else if al.starts_with("top") {
            -it.y + shake.1
        } else {
            sh / 2.0 - it.y - h / 2.0 + shake.1
        };
        cx.blit(app, &key, None, x, y, w, h, [1.0, 1.0, 1.0, it.alpha]);
    }
    let f = app.e.fade_stage;
    if f.alpha > 0.0 {
        let c = f.color.map(|v| v as f32 / 255.0);
        cx.fill(0.0, 0.0, sw, sh, [c[0], c[1], c[2], f.alpha]);
    }
}

fn draw(cx: &mut Ctx, app: &mut App) {
    cx.canvas.set_draw_color(Color::RGB(0, 0, 0));
    cx.canvas.set_clip_rect(None);
    cx.canvas.clear();
    let shake = if app.e.shake > 0.0 {
        let t = app.e.shake * 60.0;
        ((t * 1.7).sin() * 20.0, (t * 2.3).cos() * 12.0)
    } else {
        (0.0, 0.0)
    };
    let list = canvases(app);
    let mut stage_done = false;
    for (_, _, root) in &list {
        let is_bg = app.ui.nodes[*root].name.contains("BackGround");
        if !is_bg && !stage_done {
            if app.in_game() || app.e.running() {
                draw_stage(cx, app, shake);
            }
            stage_done = true;
        }
        for n in canvas_nodes(app, *root) {
            draw_node(cx, app, n);
        }
    }
    if !stage_done && (app.in_game() || app.e.running()) {
        draw_stage(cx, app, shake);
    }
    cx.canvas.set_clip_rect(None);
    let f = app.e.fade_ui;
    if f.alpha > 0.0 && app.in_game() {
        let c = f.color.map(|v| v as f32 / 255.0);
        cx.fill(0.0, 0.0, app.ui.width, app.ui.height, [c[0], c[1], c[2], f.alpha]);
    }
    if app.title_fade > 0.0 && app.view == "UtageUguiTitle" {
        cx.fill(0.0, 0.0, app.ui.width, app.ui.height, [0.0, 0.0, 0.0, app.title_fade]);
    }
}

#[allow(dead_code)]
fn open_pak(path: Option<&str>) -> Result<lmcore::Pak, String> {
    #[cfg(target_os = "android")]
    {
        let _ = path;
        let rw = sdl2::rwops::RWops::from_file("game.pak", "rb")?;
        return lmcore::Pak::open(Box::new(rw)).map_err(|e| e.to_string());
    }
    #[cfg(not(target_os = "android"))]
    {
        let p = match path {
            Some(p) => PathBuf::from(p),
            None => std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("game.pak"),
        };
        lmcore::Pak::open_file(&p.to_string_lossy()).map_err(|e| format!("{}: {e}", p.display()))
    }
}

fn play_audio(app: &mut App, mixer: &audio::Shared, cache: &mut HashMap<String, Arc<Vec<u8>>>) {
    let sy = app.e.sys.clone();
    let cmds: Vec<AudioCmd> = app.e.audio.drain(..).collect();
    for c in cmds {
        match c {
            AudioCmd::Play { ch, file, volume, looped, .. } => {
                let data = match cache.get(&file) {
                    Some(d) => d.clone(),
                    None => match app.e.res.read(&file) {
                        Some(d) => {
                            let d = Arc::new(d);
                            if cache.len() > 24 {
                                cache.clear();
                            }
                            cache.insert(file.clone(), d.clone());
                            d
                        }
                        None => continue,
                    },
                };
                let chv = match ch.as_str() {
                    "bgm" => sy.bgm,
                    "se" => sy.se,
                    "ambience" => sy.ambience,
                    _ => sy.voice,
                };
                // SE may overlap: give each one its own channel name.
                let name = if ch == "se" { format!("se:{file}") } else { ch.clone() };
                audio::play(mixer, &name, data, volume * chv * sy.master * 2.0, 0.0, looped, 0);
                if ch == "bgm" {
                    if let Ok(mut m) = mixer.lock() {
                        m.channels.retain(|k, _| !k.starts_with("bgmvol"));
                    }
                }
            }
            AudioCmd::Stop { ch, fade } => {
                let ms = (fade * 1000.0) as i64;
                if ch == "se" {
                    let names: Vec<String> = mixer.lock().map(|m| m.channels.keys().filter(|k| k.starts_with("se:")).cloned().collect()).unwrap_or_default();
                    for n in names {
                        audio::stop(mixer, &n, ms);
                    }
                } else {
                    audio::stop(mixer, &ch, ms);
                }
            }
        }
    }
    // Follow the config sliders.
    let bgm_vol = app.e.bgm.as_ref().map(|b| b.1).unwrap_or(1.0);
    audio::set_volume(mixer, "bgm", bgm_vol * sy.bgm * sy.master * 2.0);
}

fn now_string() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    // Civil date from days since 1970 (UTC).
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y}/{m:02}/{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

pub fn run(sdl: &sdl2::Sdl, mut pak: lmcore::Pak) -> Result<(), String> {
    let _ = &mut pak;
    let video = sdl.video()?;
    let mut fonts = Fonts { list: Vec::new() };
    let names: Vec<String> = pak.names().filter(|n| n.starts_with("fonts/")).cloned().collect();
    let mut sorted = names.clone();
    sorted.sort_by_key(|n| ["fonts/ja.otf", "fonts/sc.otf", "fonts/tc.otf", "fonts/ko.otf", "fonts/thsarabunnew.ttf"].iter().position(|x| x == n).unwrap_or(9));
    for n in sorted {
        if n.contains("bold") {
            continue;
        }
        if let Some(d) = pak.read(&n) {
            if let Ok(f) = fontdue::Font::from_bytes(d, fontdue::FontSettings::default()) {
                let short = n.trim_start_matches("fonts/").split('.').next().unwrap_or("").to_string();
                fonts.list.push((short, f));
            }
        }
    }
    if fonts.list.is_empty() {
        return Err("pack has no fonts".into());
    }
    let game: serde_json::Value = serde_json::from_slice(&pak.read("game.json").unwrap_or_default()).unwrap_or_default();
    let title = game["title"].as_str().unwrap_or("Utage").to_string();
    let id: String = game["project"].as_str().unwrap_or("game").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let save_dir = PathBuf::from(sdl2::filesystem::pref_path("LMPort", &id).map_err(|e| e.to_string())?);
    let mut app = App::new(Box::new(pak))?;
    if let Ok(s) = std::fs::read_to_string(save_dir.join("system.json")) {
        app.load_system_json(&s);
    }
    for i in 0..=200 {
        if let Ok(s) = std::fs::read_to_string(save_dir.join(format!("slot{i}.json"))) {
            app.load_slot_json(i, &s);
        }
    }
    let (gw, gh) = (app.ui.width, app.ui.height);

    let mixer: audio::Shared = Arc::new(std::sync::Mutex::new(audio::MixerState { master: 1.0, ..Default::default() }));
    let audio_sub = sdl.audio()?;
    let spec = sdl2::audio::AudioSpecDesired { freq: Some(44100), channels: Some(2), samples: Some(2048) };
    let device = audio_sub
        .open_playback(None, &spec, |got| {
            mixer.lock().unwrap().out_rate = got.freq as u32;
            audio::Mixer { state: mixer.clone() }
        })
        .ok();
    if let Some(d) = &device {
        d.resume();
    }

    let (mut ww, mut wh) = (1280u32, 720u32);
    if let Ok(dm) = video.desktop_display_mode(0) {
        let s = ((dm.w as f32 * 0.85) / gw).min((dm.h as f32 * 0.85) / gh).min(1.0);
        ww = (gw * s) as u32;
        wh = (gh * s) as u32;
    }
    let mut wb = video.window(&title, ww, wh);
    wb.position_centered().resizable().allow_highdpi();
    if cfg!(target_os = "android") {
        wb.fullscreen_desktop();
    }
    let window = wb.build().map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().accelerated().present_vsync().build().map_err(|e| e.to_string())?;
    let tc = canvas.texture_creator();
    let budget = if cfg!(target_os = "android") { 160 << 20 } else { 512 << 20 };
    let info = canvas.info();
    let max_tex = match (info.max_texture_width, info.max_texture_height) {
        (0, _) | (_, 0) => 2048,
        (a, b) => a.min(b),
    };
    let mut gfx = Gfx { tc, imgs: HashMap::new(), bytes: 0, budget, frame: 0, glyphs: HashMap::new(), atlases: HashMap::new(), max_tex };
    let mut sounds: HashMap<String, Arc<Vec<u8>>> = HashMap::new();
    let mut events = sdl.event_pump()?;
    let timer = sdl.timer()?;
    let mut last = timer.ticks64();
    let mut press: Option<(f32, f32)> = None;
    let mut editing: Option<(String, String)> = None;
    let text_util = video.text_input();
    let mut paused = false;
    let mut script: Option<std::collections::VecDeque<String>> =
        std::env::var("UT_SCRIPT").ok().map(|s| s.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect());
    let mut sc_wait = 0u32;
    let mut shot_to: Option<String> = None;

    'main: loop {
        let (ow, oh) = canvas.output_size()?;
        let scale = (ow as f32 / gw).min(oh as f32 / gh);
        let off = ((ow as f32 - gw * scale) / 2.0, (oh as f32 - gh * scale) / 2.0);
        let to_ui = |x: i32, y: i32| -> (f32, f32) {
            // Mouse coordinates are in window points; output may be in pixels.
            ((x as f32 - off.0) / scale, (y as f32 - off.1) / scale)
        };
        let (winw, _) = canvas.window().size();
        let dpi = ow as f32 / winw.max(1) as f32;
        let evs: Vec<Event> = events.poll_iter().collect();
        for ev in evs {
            match ev {
                Event::Quit { .. } => break 'main,
                Event::Window { win_event: WindowEvent::FocusLost, .. } if cfg!(target_os = "android") => paused = true,
                Event::Window { win_event: WindowEvent::FocusGained, .. } => paused = false,
                Event::AppWillEnterBackground { .. } => {
                    let _ = std::fs::write(save_dir.join("system.json"), app.system_json());
                    paused = true;
                }
                Event::AppDidEnterForeground { .. } => paused = false,
                Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } => {
                    let (ux, uy) = to_ui((x as f32 * dpi) as i32, (y as f32 * dpi) as i32);
                    if let Some((p, cur)) = editing.take() {
                        text_util.stop();
                        app.text_entered(&p, &cur);
                        continue;
                    }
                    press = Some((ux, uy));
                    app.press(ux, uy);
                }
                Event::MouseMotion { x, y, mousestate, .. } if mousestate.left() => {
                    let (ux, uy) = to_ui((x as f32 * dpi) as i32, (y as f32 * dpi) as i32);
                    app.motion(ux, uy);
                }
                Event::MouseButtonUp { mouse_btn: MouseButton::Left, x, y, .. } => {
                    let (ux, uy) = to_ui((x as f32 * dpi) as i32, (y as f32 * dpi) as i32);
                    if press.take().is_some() {
                        app.click(ux, uy);
                    }
                }
                Event::MouseButtonUp { mouse_btn: MouseButton::Right, .. } => app.back(),
                Event::MouseWheel { y, .. } => {
                    let ms = events.mouse_state();
                    let (ux, uy) = to_ui((ms.x() as f32 * dpi) as i32, (ms.y() as f32 * dpi) as i32);
                    app.wheel(ux, uy, y as f32);
                }
                Event::TextInput { text, .. } => {
                    if let Some((_, cur)) = editing.as_mut() {
                        if cur.chars().count() < 12 {
                            cur.push_str(&text);
                        }
                    }
                }
                Event::KeyDown { keycode: Some(k), repeat, .. } => {
                    if let Some((p, cur)) = editing.as_mut() {
                        match k {
                            Keycode::Backspace => {
                                cur.pop();
                            }
                            Keycode::Return | Keycode::KpEnter => {
                                let (p, cur) = (p.clone(), cur.clone());
                                editing = None;
                                text_util.stop();
                                app.text_entered(&p, &cur);
                            }
                            _ => {}
                        }
                        continue;
                    }
                    match k {
                        Keycode::Escape | Keycode::AcBack => app.back(),
                        Keycode::Return | Keycode::Space | Keycode::KpEnter | Keycode::Down if !repeat => {
                            if app.in_game() {
                                app.e.tap();
                            }
                        }
                        Keycode::LCtrl | Keycode::RCtrl => app.e.skip = true,
                        _ => {}
                    }
                }
                Event::KeyUp { keycode: Some(Keycode::LCtrl | Keycode::RCtrl), .. } => app.e.skip = false,
                _ => {}
            }
        }
        // Test driver: UT_SCRIPT="wait 90; shot a.png; click 960 540; key back; quit".
        if let Some(sc) = script.as_mut() {
            if sc_wait > 0 {
                sc_wait -= 1;
            } else if let Some(cmd) = sc.pop_front() {
                let w: Vec<&str> = cmd.split_whitespace().collect();
                match w.as_slice() {
                    ["wait", n] => sc_wait = n.parse().unwrap_or(1),
                    ["click", x, y] => {
                        let (x, y) = (x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                        app.press(x, y);
                        app.click(x, y);
                    }
                    ["tap"] => app.e.tap(),
                    ["name", v] => {
                        if let Some((p, _)) = editing.take() {
                            text_util.stop();
                            app.text_entered(&p, v);
                        }
                    }
                    ["back"] => app.back(),
                    ["skip", on] => app.e.skip = *on == "1",
                    ["shot", f] => shot_to = Some(f.to_string()),
                    ["dump"] => {
                        let st = app.e.stage();
                        let row = app.e.scen.rows.get(app.e.pc).map(|r| format!("{}:{} {} {:?}", r.sheet, r.line, r.cmd, r.args)).unwrap_or_default();
                        eprintln!(
                            "skip={} typing={} shown={} gl={} view={} wait={:?} pc={} row={} win={}/{} fade_ui={} fade_stage={} stage={:?} msg={:?}",
                            app.e.skip, app.e.typing, app.e.shown, app.e.glyphs.len(), app.view, app.e.wait, app.e.pc, row, app.e.window, app.e.window_on, app.e.fade_ui.alpha, app.e.fade_stage.alpha,
                            st.iter().map(|i| (i.key.clone(), i.alpha)).collect::<Vec<_>>(), app.message_text
                        );
                    }
                    ["canvases"] => {
                        for (o, _, r) in canvases(&app) {
                            let ns = canvas_nodes(&app, r);
                            eprintln!("canvas {} order={o} nodes={}", app.ui.nodes[r].name, ns.len());
                            for n in ns.iter().take(60) {
                                let nd = &app.ui.nodes[*n];
                                eprintln!("   {} {:?} a={} kinds={:?}", nd.name, nd.world, nd.alpha, nd.comps.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>());
                            }
                        }
                    }
                    ["quit"] => break 'main,
                    _ => {}
                }
            }
        }
        let now = timer.ticks64();
        let dt = ((now - last) as f32 / 1000.0).min(0.1);
        last = now;
        if paused {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        app.update(dt);
        for r in std::mem::take(&mut app.requests) {
            match r {
                Request::Quit => break 'main,
                Request::SaveSystem => {
                    let _ = std::fs::write(save_dir.join("system.json"), app.system_json());
                }
                Request::SaveSlot(i) => {
                    app.set_slot_date(i, &now_string());
                    if let Some(s) = app.slot_json(i) {
                        let _ = std::fs::write(save_dir.join(format!("slot{i}.json")), s);
                    }
                    let _ = std::fs::write(save_dir.join("system.json"), app.system_json());
                }
                Request::TextInput { param, current } => {
                    text_util.start();
                    editing = Some((param, current));
                }
                Request::Screenshot => {
                    if let Ok(px) = canvas.read_pixels(None, PixelFormatEnum::ABGR8888) {
                        let dir = save_dir.join("ScreenShot");
                        let _ = std::fs::create_dir_all(&dir);
                        let path = dir.join(format!("{}.png", now_string().replace(['/', ' ', ':'], "")));
                        if let Ok(f) = std::fs::File::create(&path) {
                            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), ow, oh);
                            enc.set_color(png::ColorType::Rgba);
                            if let Ok(mut w) = enc.write_header() {
                                let _ = w.write_image_data(&px);
                            }
                        }
                    }
                }
            }
        }
        // The name entry box shows what is being typed.
        if let Some(field) = app.ui.find("InputField_Name") {
            app.ui.nodes[field].active = editing.is_some();
            if let Some((_, cur)) = &editing {
                let shown = if cur.is_empty() { "_".to_string() } else { format!("{cur}_") };
                if let Some(t) = app.ui.find_in(field, "Text") {
                    app.ui.set_text(t, &shown);
                }
                if let Some(p) = app.ui.find_in(field, "Placeholder") {
                    app.ui.nodes[p].active = false;
                }
                app.ui.layout();
            }
        }
        play_audio(&mut app, &mixer, &mut sounds);
        audio::gc(&mixer);
        gfx.frame += 1;
        let mut cx = Ctx { canvas: &mut canvas, gfx: &mut gfx, fonts: &fonts, scale, off };
        draw(&mut cx, &mut app);
        if let Some(f) = shot_to.take() {
            if let Ok(px) = canvas.read_pixels(None, PixelFormatEnum::ABGR8888) {
                if let Ok(file) = std::fs::File::create(&f) {
                    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), ow, oh);
                    enc.set_color(png::ColorType::Rgba);
                    if let Ok(mut w) = enc.write_header() {
                        let _ = w.write_image_data(&px);
                    }
                }
            }
        }
        canvas.present();
        if app.e.wait == Wait::Idle && !app.in_game() && !app.dialog_open() {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    let _ = std::fs::write(save_dir.join("system.json"), app.system_json());
    let _ = &mut fonts;
    Ok(())
}
