// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless runner: plays a pack with scripted input and logs problems.
//! Usage: lmheadless <game.pak> [seconds] [click-interval-ms]

use lmcore::{Engine, Host, Pak};
use std::collections::HashMap;

struct H {
    pak: Pak,
    saves: HashMap<String, Vec<u8>>,
}

impl Host for H {
    fn measure(&mut self, size: i32, ch: char) -> (i32, i32) {
        let w = if ch.is_ascii() { size / 2 } else { size };
        (w.max(1), size)
    }
    fn sound_state(&self, _name: &str) -> (bool, i64, i64) {
        (false, 0, 0)
    }
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        self.pak.read(name)
    }
    fn exists(&mut self, name: &str) -> bool {
        self.pak.contains(name)
    }
    fn save_write(&mut self, slot: &str, data: &[u8]) {
        self.saves.insert(slot.to_string(), data.to_vec());
    }
    fn save_read(&mut self, slot: &str) -> Option<Vec<u8>> {
        self.saves.get(slot).cloned()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pak = Pak::open_file(&args[1]).expect("open pak");
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let click: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(500);
    let mut e = Engine::new(Box::new(H { pak, saves: HashMap::new() })).expect("engine");
    let dt = 16;
    let frames = secs * 1000 / dt;
    let t0 = std::time::Instant::now();
    let mut last_report = 0;
    let mut sticky_clicks = 0u32;
    for f in 0..frames {
        let now = f * dt;
        if click > 0 && now % click < dt {
            let act = e.active_compo.to_string();
            if e.compos.get(&act).map(|c| c.kind == lmcore::compo::CompoKind::Edit && c.prop_str(lmcore::props::PR_TEXT).is_empty()).unwrap_or(false) {
                e.input.text = "Kai".into();
                e.tick(0);
            }
            let (mx, my, sticky) = pick_target(&e, f as usize);
            // Menus without AUTOSCRAP (system, save, load) stay open after a
            // pick, as in LiveMaker; a player leaves them with a right-click.
            sticky_clicks = if sticky { sticky_clicks + 1 } else { 0 };
            e.input.mouse_x = mx;
            e.input.mouse_y = my;
            e.tick(0);
            if sticky_clicks > 2 {
                sticky_clicks = 0;
                e.input.r_pressed = true;
                e.input.r_released = true;
            } else {
                e.input.l_pressed = true;
                e.input.l_released = true;
            }
        }
        e.tick(dt);
        e.audio.clear();
        if e.quit {
            println!("quit at {now} ms");
            break;
        }
        if now - last_report >= 10_000 {
            last_report = now;
            if std::env::var("LM_DUMP").is_ok() {
                let mut v: Vec<_> = e.compos.map.values().collect();
                v.sort_by_key(|c| c.seq);
                for c in v {
                    let (x, y) = e.compos.abs_pos(&c.name);
                    println!("   {:?} {} parent={:?} shown={} pos=({x},{y}) cab={:?} ign={} items={:?}", c.kind, c.name, c.parent(), e.compos.shown(&c.name), c.cabinet, c.flag(lmcore::props::PR_IGNOREMOUSE), c.menu.as_ref().map(|m| m.items.iter().map(|i| (i.text.clone(), i.x, i.y, i.w, i.h, i.enabled)).collect::<Vec<_>>()));
                }
                println!("   target={:?}", pick_target(&e, 0));
                for t in &e.threads {
                    println!("   thread {} main={} block={:?} origin={:?} stack={:?}", t.id, t.main, t.block, t.origin, t.frames.iter().map(|f| format!("{}:{}", f.script.name, f.pc)).collect::<Vec<_>>());
                }
                if let Some(tb) = e.compos.get("メッセージボックス").and_then(|c| c.text.as_ref()) {
                    println!("   textbox playing={} pb={} idx={} pages={} queue={:?} handler={:?} paused={}", tb.playing, tb.at_page_break, tb.index, tb.pages.len(), tb.queue.iter().take(6).collect::<Vec<_>>(), tb.handler, e.compos.get("メッセージボックス").unwrap().int(lmcore::props::PR_TEXTPAUSED));
                }
            }
            let main = e.threads.iter().find(|t| t.main).and_then(|t| t.frames.first()).map(|f| format!("{}:{}", f.script.name, f.pc));
            let top = e.threads.iter().find(|t| t.main).and_then(|t| t.frames.last()).map(|f| format!("{}:{}", f.script.name, f.pc));
            println!(
                "[{:>4}s] threads={} compos={} hist={} read={} main={:?} top={:?}",
                now / 1000,
                e.threads.len(),
                e.compos.map.len(),
                e.history.len(),
                e.read_text.len(),
                main,
                top
            );
        }
    }
    let _ = e.display_list();
    println!("ran {} simulated s in {:?}", secs, t0.elapsed());
    for h in e.history.iter().rev().take(3) {
        println!("hist: {}", h.text.chars().take(120).collect::<String>());
    }
}

/// Click the first enabled item of the newest open menu, else the centre.
/// The flag says the target is a menu that stays open after a pick.
fn pick_target(e: &Engine, _f: usize) -> (i32, i32, bool) {
    // Dialog buttons first: the OK button, else the oldest one.
    let mut btns: Vec<_> = e
        .compos
        .map
        .values()
        .filter(|c| c.kind == lmcore::compo::CompoKind::Button && e.compos.shown(&c.name) && !e.compos.ignore_mouse(&c.name))
        .collect();
    btns.sort_by_key(|c| (!c.name.contains("OK"), c.seq));
    if let Some(b) = btns.first() {
        let (x, y) = e.compos.abs_pos(&b.name);
        let (w, h) = lmcore::compo::size_of(e, b);
        return (x as i32 + w as i32 / 2, y as i32 + h as i32 / 2, false);
    }
    let mut best: Option<(u64, i32, i32, bool)> = None;
    for c in e.compos.map.values() {
        if !matches!(c.kind, lmcore::compo::CompoKind::Menu | lmcore::compo::CompoKind::PrevMenu) || !e.compos.shown(&c.name) || c.name.contains("メッセージボックス") {
            continue;
        }
        let Some(m) = &c.menu else { continue };
        // LM_PICK=n picks the nth item; LM_PICK=rand:SEED picks pseudo-randomly.
        let items: Vec<_> = m.items.iter().filter(|i| i.enabled && i.visible && i.w > 0).collect();
        let pick = match std::env::var("LM_PICK").ok() {
            // Random only once the story has started: the title menu would
            // otherwise wander into CG/scene modes, which need a right-click.
            Some(p) if p.starts_with("rand") && e.read_text.len() > 8 => {
                let seed: u64 = p.trim_start_matches("rand").trim_start_matches(':').parse().unwrap_or(1);
                let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (e.now / 1000);
                x ^= x >> 31;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                x ^= x >> 29;
                (x % items.len().max(1) as u64) as usize
            }
            Some(p) if p.starts_with("rand") => 0,
            Some(p) => p.parse::<usize>().unwrap_or(0),
            None => 0,
        };
        let Some(it) = items.get(pick.min(items.len().saturating_sub(1))) else { continue };
        let (x, y) = e.compos.abs_pos(&c.name);
        let sticky = c.kind == lmcore::compo::CompoKind::Menu && !c.flag(lmcore::props::PR_AUTOSCRAP) && e.read_text.len() > 8;
        let cand = (c.seq, x as i32 + it.x + it.w / 2, y as i32 + it.y + it.h / 2, sticky);
        if best.map(|b| cand.0 > b.0).unwrap_or(true) {
            best = Some(cand);
        }
    }
    best.map(|b| (b.1, b.2, b.3)).unwrap_or((e.game.width / 2, e.game.height / 2, false))
}
