// SPDX-License-Identifier: GPL-3.0-or-later
//! Message boxes: LiveNovel text playback, pages, inline events, history.

use crate::compo::{size_of, text_line, CompoKind};
use crate::engine::{key, DrawItem, DrawKind, Engine};
use crate::props::*;
use crate::script::{Cmd, Glyph, Novel};
use crate::value::Value;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::rc::Rc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum QItem {
    Ch(char, i64),
    Ret(i64),
    Event(String),
    Var(String),
    /// Start of a TextIns block (read flag).
    Start(bool),
    /// Decorator change: font size (0 = the box's) and colour (TColor).
    Style(i32, Option<u32>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LGlyph {
    pub ch: char,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    /// Decorator font size (0 = the box's) and colour (TColor).
    #[serde(default)]
    pub size: i32,
    #[serde(default)]
    pub color: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub glyphs: Vec<LGlyph>,
    pub text: String,
    pub cx: i32,
    pub cy: i32,
    /// How far larger glyphs push the current line down.
    #[serde(default)]
    pub extra: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TextBox {
    pub pages: Vec<Page>,
    pub index: usize,
    pub queue: VecDeque<QItem>,
    pub acc: f64,
    pub playing: bool,
    pub at_page_break: bool,
    #[serde(skip)]
    pub handler: Option<u64>,
    pub read: bool,
    pub word_checked: bool,
    /// Pages already dropped from the front (INDEX/COUNT stay absolute).
    pub base: usize,
    /// Current decorator style, as in QItem::Style.
    #[serde(default)]
    pub style: (i32, Option<u32>),
}

/// Kept for save files that predate in-place serialization.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TextSave {}

impl TextBox {
    fn page(&mut self) -> &mut Page {
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        let i = self.index.min(self.pages.len() - 1);
        &mut self.pages[i]
    }
}

fn box_metrics(e: &Engine, name: &str) -> (i32, i32, i32, i32) {
    let c = e.compos.get(name).unwrap();
    let size = c.int(PR_FONTHEIGHT).max(6) as i32;
    let space = c.int(PR_LINESPACE) as i32;
    let (w, h) = size_of(e, c);
    let w = if w <= 0 { e.game.width as i64 } else { w };
    let h = if h <= 0 { e.game.height as i64 } else { h };
    (size, size + space, w as i32, h as i32)
}

/// Queue a TextIns block on a message box.
pub fn insert(e: &mut Engine, target: &str, novel: Rc<Novel>, hist: bool, read: bool) {
    if !e.compos.get(target).map(|c| c.kind == CompoKind::Message).unwrap_or(false) {
        e.warn(format!("TextIns into missing message box {target}"));
        return;
    }
    let mut items = vec![QItem::Start(read)];
    let mut plain = String::new();
    let mut cur = (0, None);
    let mut style = |items: &mut Vec<QItem>, d: i64| {
        let st = novel.decorators.get(d.max(0) as usize).map(|d| d.style()).unwrap_or((0, None));
        if st != cur {
            items.push(QItem::Style(st.0, st.1));
            cur = st;
        }
    };
    for g in &novel.body {
        match g {
            Glyph::Text { decorator, .. } | Glyph::Var { decorator, .. } => style(&mut items, *decorator),
            _ => {}
        }
        match g {
            Glyph::Text { text, speed, .. } => {
                for ch in text.chars() {
                    items.push(QItem::Ch(ch, *speed));
                }
                plain.push_str(text);
            }
            Glyph::Return(t) => {
                items.push(QItem::Ret(*t));
                plain.push_str("\r\n");
            }
            Glyph::Event(s) => items.push(QItem::Event(s.to_string())),
            Glyph::Var { name, .. } => {
                items.push(QItem::Var(name.to_string()));
                let v = e.get_var(None, name);
                plain.push_str(&v.to_str());
            }
            Glyph::Other => {}
        }
    }
    if hist && !plain.trim().is_empty() {
        let bn = target.to_string();
        e.history.push(crate::engine::HistEntry { box_name: Rc::from(bn.as_str()), text: plain });
        let max = e.history_max.max(1);
        if e.history.len() > max {
            let n = e.history.len() - max;
            e.history.drain(..n);
        }
    }
    let c = e.compos.get_mut(target).unwrap();
    let tb = c.text.get_or_insert_with(TextBox::default);
    tb.queue.extend(items);
    e.dirty = true;
}

pub fn clear(e: &mut Engine, target: &str) {
    if let Some(c) = e.compos.get_mut(target) {
        if let Some(tb) = c.text.as_mut() {
            tb.pages.clear();
            tb.index = 0;
            tb.base = 0;
            tb.at_page_break = false;
            tb.word_checked = false;
        }
    }
    e.dirty = true;
}

pub fn get_prop(e: &mut Engine, name: &str, p: u16) -> Value {
    let (size, lh, _, _) = box_metrics(e, name);
    let _ = size;
    let c = e.compos.get(name).unwrap();
    let Some(tb) = c.text.as_ref() else { return Value::Int(0) };
    let pg = tb.pages.get(tb.index);
    match p {
        PR_INDEX => Value::Int((tb.base + tb.index) as i64),
        PR_COUNT => Value::Int((tb.base + tb.pages.len().max(1)) as i64),
        PR_TEXT => Value::string(pg.map(|p| p.text.clone()).unwrap_or_default()),
        PR_CARETX => Value::Int(pg.map(|p| p.cx).unwrap_or(0) as i64),
        PR_CARETY => Value::Int(pg.map(|p| p.cy).unwrap_or(0) as i64),
        PR_CARETHEIGHT => Value::Int(lh as i64),
        _ => Value::Int(0),
    }
}

pub fn set_prop(e: &mut Engine, name: &str, p: u16, v: Value) {
    let Some(c) = e.compos.get_mut(name) else { return };
    let Some(tb) = c.text.as_mut() else { return };
    match p {
        PR_INDEX => {
            let i = (v.to_int().max(0) as usize).saturating_sub(tb.base);
            if i < tb.pages.len() {
                tb.index = i;
                if i == tb.pages.len() - 1 {
                    tb.at_page_break = false;
                }
                // Free pages the reader has moved past.
                if tb.index > 0 {
                    let n = tb.index;
                    tb.pages.drain(..n);
                    tb.base += n;
                    tb.index = 0;
                }
            }
        }
        PR_TEXT => {
            // Replace the box contents with plain text, shown at once.
            tb.pages.clear();
            tb.index = 0;
            tb.queue.clear();
            let s = v.to_str().replace("\r\n", "\n");
            for ch in s.chars() {
                if ch == '\n' {
                    tb.queue.push_back(QItem::Ret(0));
                } else if ch != '\r' {
                    tb.queue.push_back(QItem::Ch(ch, 0));
                }
            }
            c.props.insert(PR_TEXTDELAY, Value::Int(0));
        }
        _ => {}
    }
    e.dirty = true;
}

fn word_width(e: &mut Engine, q: &VecDeque<QItem>, size: i32) -> i32 {
    let mut w = 0;
    for it in q {
        match it {
            QItem::Ch(ch, _) if ch.is_ascii_alphanumeric() || matches!(ch, '\'' | '"' | ',' | '.' | '!' | '?' | '-' | ';' | ':' | ')' | '(') => {
                w += e.host.measure(size, *ch).0;
            }
            QItem::Event(_) | QItem::Var(_) => {}
            _ => break,
        }
    }
    w
}

fn newline(pg: &mut Page, lh: i32) {
    pg.cx = 0;
    pg.cy += lh + pg.extra;
    pg.extra = 0;
    pg.text.push_str("\r\n");
}

/// Advance a message box's playback.
pub fn update(e: &mut Engine, name: &str, dt: u64, fire: &mut Vec<(String, u16, Vec<Value>)>) {
    let (size, lh, bw, _bh) = box_metrics(e, name);
    let mut budget_ms = dt as f64;
    let mut steps = 0;
    loop {
        steps += 1;
        if steps > 4000 {
            break;
        }
        // Blocked by a running event handler?
        let handler = e.compos.get(name).and_then(|c| c.text.as_ref()).and_then(|t| t.handler);
        if let Some(h) = handler {
            if e.threads.iter().any(|t| t.id == h) {
                return;
            }
            if let Some(tb) = e.compos.get_mut(name).and_then(|c| c.text.as_mut()) {
                tb.handler = None;
            }
        }
        let Some(c) = e.compos.get(name) else { return };
        if c.flag(PR_TEXTPAUSED) || c.cabinet.is_some() {
            return;
        }
        let delay = c.int(PR_TEXTDELAY);
        let tb = c.text.as_ref().unwrap();
        if tb.at_page_break {
            return;
        }
        let Some(item) = tb.queue.front().cloned() else {
            if tb.playing {
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.playing = false;
                fire.push((name.to_string(), PR_ONPLAYEND, vec![]));
                e.dirty = true;
            }
            return;
        };
        if !tb.playing {
            let read = matches!(item, QItem::Start(true));
            let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
            tb.playing = true;
            tb.read = read;
            tb.acc = 0.0;
            // PLAYSTART must run before the first glyph appears.
            e.fire_sync(name, PR_ONPLAYSTART, vec![Value::Int(read as i64)]);
            continue;
        }
        match item {
            QItem::Start(read) => {
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.queue.pop_front();
                tb.read = read;
                tb.style = (0, None);
            }
            QItem::Style(sz, col) => {
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.queue.pop_front();
                tb.style = (sz, col);
            }
            QItem::Ch(ch, speed) => {
                let cost = if delay <= 0 { 0.0 } else { delay as f64 * speed.max(1) as f64 / 50.0 / 4.0 };
                {
                    let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                    if cost > 0.0 {
                        if tb.acc + budget_ms < cost {
                            tb.acc += budget_ms;
                            return;
                        }
                        budget_ms -= cost - tb.acc;
                        tb.acc = 0.0;
                    }
                }
                let style = e.compos.get(name).unwrap().text.as_ref().unwrap().style;
                let gsize = if style.0 > 0 { style.0 } else { size };
                let (aw, _) = e.host.measure(gsize, ch);
                // Word wrap for Latin text.
                let need_check = {
                    let tb = e.compos.get(name).unwrap().text.as_ref().unwrap();
                    ch.is_ascii_alphanumeric() && !tb.word_checked
                };
                let ww = if need_check {
                    let q = e.compos.get(name).unwrap().text.as_ref().unwrap().queue.clone();
                    word_width(e, &q, gsize)
                } else {
                    0
                };
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.queue.pop_front();
                if need_check {
                    tb.word_checked = true;
                }
                if !ch.is_ascii_alphanumeric() {
                    tb.word_checked = false;
                }
                let pg = tb.page();
                if pg.cx > 0 && (pg.cx + aw > bw || (need_check && pg.cx + ww > bw && ww <= bw)) {
                    newline(pg, lh);
                    if ch == ' ' {
                        continue;
                    }
                }
                // Larger glyphs push the line down; all glyphs on a line share
                // its bottom edge.
                let over = gsize - size;
                if over > pg.extra {
                    let d = over - pg.extra;
                    let top = pg.cy;
                    for g in pg.glyphs.iter_mut().filter(|g| g.y >= top) {
                        g.y += d;
                    }
                    pg.extra = over;
                }
                let gy = pg.cy + pg.extra - over;
                pg.glyphs.push(LGlyph { ch, x: pg.cx, y: gy, w: aw, size: style.0, color: style.1 });
                pg.text.push(ch);
                pg.cx += aw;
                e.dirty = true;
                if delay > 0 && !ch.is_whitespace() {
                    fire.push((name.to_string(), PR_ONPLAYING, vec![]));
                }
            }
            QItem::Ret(t) => {
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.queue.pop_front();
                tb.word_checked = false;
                if t == 1 {
                    // Page break: stop here; the script moves to the next page.
                    tb.pages.push(Page::default());
                    tb.at_page_break = true;
                    tb.playing = false;
                    let more = tb.queue.iter().any(|q| !matches!(q, QItem::Start(_)));
                    let _ = more;
                    fire.push((name.to_string(), PR_ONPLAYEND, vec![]));
                    e.dirty = true;
                    return;
                }
                let pg = tb.page();
                newline(pg, lh);
            }
            QItem::Var(v) => {
                let val = e.get_var(None, &v).to_str().to_string();
                let tb = e.compos.get_mut(name).unwrap().text.as_mut().unwrap();
                tb.queue.pop_front();
                for ch in val.chars().rev() {
                    tb.queue.push_front(QItem::Ch(ch, 50));
                }
            }
            QItem::Event(s) => {
                e.compos.get_mut(name).unwrap().text.as_mut().unwrap().queue.pop_front();
                let body = s.strip_prefix('\u{1}').unwrap_or(&s);
                let params: Vec<Value> = body.split("\r\n").map(Value::str).collect();
                if let Some(id) = e.fire_sync(name, PR_ONNOTIFY, params) {
                    if let Some(tb) = e.compos.get_mut(name).and_then(|c| c.text.as_mut()) {
                        tb.handler = Some(id);
                    }
                    return;
                }
            }
        }
    }
}

pub fn draw(e: &mut Engine, name: &str, base: &DrawItem, x: f32, y: f32, out: &mut Vec<DrawItem>) {
    let c = e.compos.get(name).unwrap().clone();
    let col = c.int(PR_COLOR);
    if col >= 0 {
        let (w, h) = size_of(e, &c);
        let mut d = base.clone();
        let cc = col as u32;
        d.kind = DrawKind::Rect { color: ((cc & 0xFF) << 16) | (cc & 0xFF00) | ((cc >> 16) & 0xFF) };
        d.w = w as f32;
        d.h = h as f32;
        out.push(d);
    }
    let Some(tb) = c.text.as_ref() else { return };
    let Some(pg) = tb.pages.get(tb.index) else { return };
    let size = c.int(PR_FONTHEIGHT).max(6) as i32;
    let tc = |v: i64| {
        let c = v as u32;
        ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
    };
    let color = tc(c.int(PR_FONTCOLOR));
    let border = if c.int(PR_FONTBORDER) > 0 { Some(tc(c.int(PR_FONTBORDERCOLOR))) } else { None };
    let shadow = if c.int(PR_FONTSHADOW) > 0 { Some(tc(c.int(PR_FONTSHADOWCOLOR))) } else { None };
    for g in &pg.glyphs {
        if g.ch.is_whitespace() {
            continue;
        }
        let gs = if g.size > 0 { g.size } else { size };
        let gc = g.color.map(|c| tc(c as i64)).unwrap_or(color);
        let mut d = base.clone();
        d.kind = DrawKind::Glyph { ch: g.ch, size: gs, color: gc, border, shadow };
        d.x = x + g.x as f32;
        d.y = y + g.y as f32;
        d.w = g.w as f32;
        d.h = gs as f32;
        d.src = None;
        out.push(d);
    }
}

/// Show the backlog in a message box (CallHist).
pub fn call_hist(e: &mut Engine, t: Option<usize>, c: &Cmd) {
    let target = e.eval_cmd(t, c, "Target").to_str().to_string();
    let index = e.eval_cmd(t, c, "Index").to_int().max(0);
    let count = e.eval_cmd(t, c, "Count").to_int().max(1);
    let fmt = e.eval_cmd(t, c, "FormatName").to_str().to_string();
    if !e.compos.exists(&target) {
        return;
    }
    let (_size, lh, _bw, _) = box_metrics(e, &target);
    let lines = hist_lines(e, &target, &fmt);
    let first = (index / lh.max(1) as i64) as usize;
    let n = (count / lh.max(1) as i64).max(1) as usize;
    let text: Vec<String> = lines.iter().skip(first).take(n).cloned().collect();
    let joined = text.join("\r\n");
    set_prop(e, &target, PR_TEXT, Value::string(joined));
}

/// Backlog as wrapped lines for the given history box.
pub fn hist_lines(e: &mut Engine, target: &str, fmt: &str) -> Vec<String> {
    let (size, _lh, bw, _) = box_metrics(e, target);
    let fk = key(fmt);
    let entries: Vec<String> = e
        .history
        .iter()
        .filter(|h| fk.is_empty() || key(&h.box_name) == fk || true)
        .map(|h| h.text.clone())
        .collect();
    let mut lines = Vec::new();
    for t in entries {
        for para in t.split("\r\n") {
            let mut cur = String::new();
            let mut w = 0;
            for word in para.split_inclusive(' ') {
                let ww: i32 = word.chars().map(|ch| e.host.measure(size, ch).0).sum();
                if w + ww > bw && !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                    w = 0;
                }
                cur.push_str(word);
                w += ww;
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        lines.push(String::new());
    }
    lines
}

/// History height in pixels as LiveMaker reports it (GetHistoryCount).
pub fn hist_count(e: &mut Engine, target: &str) -> i64 {
    if !e.compos.exists(target) {
        let n = e.history.iter().map(|h| h.text.split("\r\n").count() + 1).sum::<usize>();
        return n as i64 * 26;
    }
    let (_s, lh, _, _) = box_metrics(e, target);
    hist_lines(e, target, "").len() as i64 * lh as i64
}

#[allow(dead_code)]
fn _unused(e: &mut Engine, out: &mut Vec<DrawItem>, base: &DrawItem, c: &crate::compo::Compo) {
    text_line(e, out, base, c, "", 0.0, 0.0, 0.0, 0.0, false);
}
