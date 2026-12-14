// SPDX-License-Identifier: GPL-3.0-or-later
//! GameSave / GameLoad: the whole VM state as JSON.
//!
//! LiveMaker restores every component and script thread, then calls the
//! page/label given to GameSave inside the thread that saved, and that
//! thread carries on after its GameSave command.

use crate::compo::Compo;
use crate::engine::{Block, Engine, Frame, HistEntry, Thread};
use crate::script::{norm_page, Arg, Cmd};
use crate::value::{Value, Var, VType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Serialize, Deserialize)]
struct FrameSave {
    script: String,
    pc: usize,
    locals: HashMap<String, (Var, u8)>,
    params: Vec<Value>,
    result: Var,
    result_to: Option<String>,
    sender: String,
}

#[derive(Serialize, Deserialize)]
enum BlockSave {
    Run,
    Wait(Option<u64>),
    Yield,
    Until(u64),
}

#[derive(Serialize, Deserialize)]
struct ThreadSave {
    id: u64,
    frames: Vec<FrameSave>,
    block: BlockSave,
    main: bool,
    origin: Option<(String, u16)>,
}

#[derive(Serialize, Deserialize)]
struct SaveState {
    version: u32,
    now: u64,
    globals: HashMap<String, Var>,
    compos: Vec<Compo>,
    compo_seq: u64,
    cabinets: HashMap<String, Vec<String>>,
    threads: Vec<ThreadSave>,
    history: Vec<(String, String)>,
    next_thread: u64,
    /// Thread that executed GameSave and where to call after load.
    saver: u64,
    after: (String, usize),
}

fn frame_save(f: &Frame) -> FrameSave {
    FrameSave {
        script: norm_page(&f.script.name),
        pc: f.pc,
        locals: f.locals.clone(),
        params: f.params.clone(),
        result: f.result.clone(),
        result_to: f.result_to.as_ref().map(|s| s.to_string()),
        sender: f.sender.to_string(),
    }
}

pub fn game_save(e: &mut Engine, t: Option<usize>, c: &Cmd) {
    let no = e.eval_cmd(t, c, "No").to_str().to_string();
    let caption = e.eval_cmd(t, c, "Caption").to_str().to_string();
    if std::env::var("LM_HIT").is_ok() {
        let m = format!("[save] no={no} caption={caption:?}");
        e.host.log(&m);
        if let Some(ti) = t {
            for (i, f) in e.threads[ti].frames.iter().enumerate() {
                let m = format!("   frame{i} {} locals={:?}", f.script.name, f.locals.iter().map(|(k, (v, sc))| (k.clone(), v.value.to_str().to_string(), *sc)).collect::<Vec<_>>());
                e.host.log(&m);
            }
        }
    }
    let page = match c.arg("Page") {
        Some(Arg::Str(s)) => norm_page(s),
        Some(Arg::Label(p, _)) => p.to_string(),
        _ => String::new(),
    };
    let label = c.int("Label").unwrap_or(0) as usize;
    let Some(ti) = t else { return };
    let saver = e.threads[ti].id;
    let mut threads = Vec::new();
    for th in &e.threads {
        let mut frames: Vec<FrameSave> = th.frames.iter().map(frame_save).collect();
        if th.id == saver {
            // Resume after the GameSave command.
            if let Some(last) = frames.last_mut() {
                last.pc += 1;
            }
        }
        threads.push(ThreadSave {
            id: th.id,
            frames,
            block: match th.block {
                Block::Run => BlockSave::Run,
                Block::Wait { until } => BlockSave::Wait(until),
                Block::Yield => BlockSave::Yield,
                Block::Until(u) => BlockSave::Until(u),
            },
            main: th.main,
            origin: th.origin.as_ref().map(|(n, p)| (n.to_string(), *p)),
        });
    }
    let st = SaveState {
        version: 1,
        now: e.now,
        globals: e.globals.clone(),
        compos: e.compos.map.values().cloned().collect(),
        compo_seq: e.compos.seq,
        cabinets: e.cabinets.clone(),
        threads,
        history: e.history.iter().map(|h| (h.box_name.to_string(), h.text.clone())).collect(),
        next_thread: e.next_thread,
        saver,
        after: (page, label),
    };
    match serde_json::to_vec(&st) {
        Ok(d) => {
            e.host.save_write(&format!("save{no}"), &d);
            e.save_captions.insert(no.parse().unwrap_or(0), caption);
            e.save_persistent();
        }
        Err(err) => e.warn(format!("save failed: {err}")),
    }
}

pub fn load_slot(e: &mut Engine, no: &str) {
    let Some(d) = e.host.save_read(&format!("save{no}")) else {
        e.warn(format!("no save in slot {no}"));
        return;
    };
    let st: SaveState = match serde_json::from_slice(&d) {
        Ok(s) => s,
        Err(err) => {
            e.warn(format!("save {no} unreadable: {err}"));
            return;
        }
    };
    // Stop everything that is playing now.
    crate::compo::clear_all(e);
    e.audio.push(crate::engine::AudioCmd::Stop { ch: String::new(), fade_ms: 0 });
    e.now = st.now;
    // Persistent settings win over the saved copies.
    let keep: Vec<(String, Var)> = e.globals.iter().filter(|(k, _)| crate::engine::is_persistent(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    e.globals = st.globals;
    for (k, v) in keep {
        e.globals.insert(k, v);
    }
    e.compos.map.clear();
    for c in st.compos {
        e.compos.map.insert(crate::engine::key(&c.name), c);
    }
    e.compos.seq = st.compo_seq;
    e.cabinets = st.cabinets;
    e.history = st.history.into_iter().map(|(b, t)| HistEntry { box_name: Rc::from(b.as_str()), text: t }).collect();
    e.next_thread = st.next_thread;
    e.threads.clear();
    for ts in st.threads {
        let mut frames = Vec::new();
        for f in ts.frames {
            let Some(script) = e.scripts.get(&f.script).cloned() else {
                e.warn(format!("save refers to missing script {}", f.script));
                continue;
            };
            frames.push(Frame {
                script,
                pc: f.pc,
                locals: f.locals,
                params: f.params,
                result: f.result,
                result_to: f.result_to.map(|s| Rc::from(s.as_str())),
                sender: Rc::from(f.sender.as_str()),
            });
        }
        let block = match ts.block {
            BlockSave::Run => Block::Run,
            BlockSave::Wait(u) => Block::Wait { until: u },
            BlockSave::Yield => Block::Yield,
            BlockSave::Until(u) => Block::Until(u),
        };
        let block = if ts.id == st.saver { Block::Run } else { block };
        let mut th = Thread { id: ts.id, frames, block, main: ts.main, origin: ts.origin.map(|(n, p)| (Rc::from(n.as_str()), p)), loop_cmds: 0 };
        if ts.id == st.saver && !st.after.0.is_empty() {
            if let Some(s) = e.scripts.get(&st.after.0).cloned() {
                let sender = th.frames.last().map(|f| f.sender.clone()).unwrap_or_else(|| Rc::from(""));
                th.frames.push(Frame {
                    script: s,
                    pc: st.after.1,
                    locals: HashMap::new(),
                    params: Vec::new(),
                    result: Var::new(VType::Any, Value::str("")),
                    result_to: None,
                    sender,
                });
            }
        }
        e.threads.push(th);
    }
    // Restart audio that was playing when saved.
    let audio: Vec<String> = e
        .compos
        .map
        .values()
        .filter(|c| c.kind.is_audio() && c.rt.started && c.rt.playing && c.flag(crate::props::PR_REPEAT))
        .map(|c| c.name.clone())
        .collect();
    for n in audio {
        crate::compo::play_media(e, &n);
    }
    e.transition = None;
    e.flip_blocked = false;
    e.dirty = true;
}
