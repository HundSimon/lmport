// SPDX-License-Identifier: GPL-3.0-or-later
//! The scenario player: runs rows, keeps the stage, message and sound state.
//!
//! The engine has no platform code. The frontend calls `update` with the
//! elapsed time, forwards taps and keys, draws `stage()` and the UI tree, and
//! plays the `AudioCmd`s it drains from `audio`.

use crate::expr::{self, Params, Val};
use crate::scenario::{file_key, Row, Scenario};
use crate::text::{self, Glyph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// Read access to the game pack.
pub trait Res {
    fn read(&mut self, name: &str) -> Option<Vec<u8>>;
    fn names(&self) -> Vec<String>;
}

impl Res for lmcore::Pak {
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        lmcore::Pak::read(self, name)
    }
    fn names(&self) -> Vec<String> {
        lmcore::Pak::names(self).cloned().collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioCmd {
    /// Play on a channel ("bgm", "se", "ambience", "voice"); loops if `looped`. Music that is playing
    /// fades out over `fade_out` seconds before the new track starts.
    Play { ch: String, file: String, volume: f32, looped: bool, fade_in: f32, fade_out: f32 },
    Stop { ch: String, fade: f32 },
}

/// An image on the stage, in screen units (top left origin).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pic {
    /// "img/...png" or "dice/...json#pattern".
    pub key: String,
    /// Centre position relative to the screen centre, y up (Utage units).
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    /// Where the picture's anchor sits: "BottomCenter" etc. ("" = centre).
    pub align: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slot {
    pub pic: Pic,
    pub label: String,
    #[serde(skip)]
    pub alpha: f32,
    #[serde(skip)]
    pub fade: f32,
    #[serde(skip)]
    pub fade_len: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LayerState {
    pub cur: Option<Slot>,
    #[serde(skip)]
    pub old: Option<Slot>,
}

/// What the stage looks like: drawn bottom to top.
#[derive(Debug, Clone)]
pub struct StageItem {
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub align: String,
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wait {
    None,
    Time(f32),
    /// A message page is shown; waiting for a tap.
    Page,
    /// A `Next` row is typing out; the script goes on by itself once it has.
    Typing,
    Choice,
    Fade,
    NameInput,
    /// Not running (title screen, galleries).
    Idle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    pub text: String,
    pub prefab: String,
    pub x: Option<f32>,
    pub y: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Fade {
    pub alpha: f32,
    pub from: f32,
    pub to: f32,
    pub t: f32,
    pub len: f32,
    pub color: [u8; 3],
}

impl Fade {
    fn step(&mut self, dt: f32) -> bool {
        if self.len <= 0.0 || self.t >= self.len {
            self.alpha = self.to;
            return false;
        }
        self.t = (self.t + dt).min(self.len);
        self.alpha = self.from + (self.to - self.from) * (self.t / self.len);
        self.t < self.len
    }
}

/// Saved per slot: enough to rebuild the scene at a page start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub row: usize,
    pub params: Params,
    pub layers: BTreeMap<String, LayerState>,
    pub bgm: Option<(String, f32)>,
    pub window: String,
    pub window_on: bool,
    pub menu_on: bool,
    pub gui: BTreeMap<String, GuiMod>,
    pub sepia: bool,
    pub text: String,
    pub name: String,
    pub date: String,
    #[serde(default)]
    pub sheet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GuiMod {
    pub active: Option<bool>,
    pub size: Option<[f32; 2]>,
    pub pos: Option<[f32; 2]>,
}

/// Settings and unlocks shared by every save (Utage's "system save").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct System {
    pub read: BTreeSet<usize>,
    pub cg: BTreeSet<String>,
    pub scenes: BTreeSet<String>,
    pub params: Params,
    pub lang: String,
    pub master: f32,
    pub bgm: f32,
    pub se: f32,
    pub ambience: f32,
    pub voice: f32,
    pub msg_speed: f32,
    pub auto_speed: f32,
    pub window_alpha: f32,
    pub skip_unread: bool,
    pub stop_skip_choice: bool,
    #[serde(default)]
    pub first_run_done: bool,
    /// Desktop only: full screen, and the mouse wheel for backlog/next page.
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default = "yes")]
    pub mouse_wheel: bool,
}

fn yes() -> bool {
    true
}

impl Default for System {
    fn default() -> Self {
        System {
            read: BTreeSet::new(),
            cg: BTreeSet::new(),
            scenes: BTreeSet::new(),
            params: Params::new(),
            lang: "English".into(),
            master: 0.25,
            bgm: 0.5,
            se: 0.5,
            ambience: 0.5,
            voice: 0.5,
            msg_speed: 0.5,
            auto_speed: 0.5,
            window_alpha: 0.0,
            skip_unread: true,
            stop_skip_choice: true,
            first_run_done: false,
            fullscreen: false,
            mouse_wheel: true,
        }
    }
}

pub struct Log {
    pub name: String,
    pub text: String,
}

pub struct Engine {
    pub scen: Scenario,
    pub res: Box<dyn Res>,
    pub lang: usize,
    pub params: Params,
    pub sys: System,
    pub pc: usize,
    pub wait: Wait,
    pub layers: BTreeMap<String, LayerState>,
    pub bg_layer: String,
    pub fade_ui: Fade,
    pub fade_stage: Fade,
    pub shake: f32,
    pub sepia: bool,
    pub window: String,
    pub window_on: bool,
    pub menu_on: bool,
    pub name: String,
    pub face: Option<String>,
    pub glyphs: Vec<Glyph>,
    /// Characters of `glyphs` shown so far.
    pub shown: f32,
    pub typing: bool,
    pub(crate) clear_next: bool,
    /// The rows behind the page text and behind the speaker's name, so both can be
    /// re-read when the language changes.
    page_rows: Vec<Row>,
    speaker_row: Option<Row>,
    /// The window was changed or hidden since the last text: show it empty-less (hidden).
    pub stale: bool,
    pub choices: Vec<Choice>,
    if_stack: Vec<(bool, bool)>,
    pub audio: Vec<AudioCmd>,
    pub bgm: Option<(String, f32)>,
    pub backlog: VecDeque<Log>,
    pub gui: BTreeMap<String, GuiMod>,
    pub skip: bool,
    pub auto: bool,
    auto_t: f32,
    pub page_snap: Option<Snapshot>,
    /// Set while a scene from the scene gallery is replaying.
    pub replay: bool,
    pub ended: bool,
    pub messages: Vec<(String, String, String)>,
    pub start_label: String,
    keys: HashMap<String, Vec<String>>,
    dice: HashMap<String, serde_json::Value>,
    pub sizes: HashMap<String, (f32, f32)>,
    pub unknown: BTreeSet<String>,
    /// When set, every executed row is appended as (index, line, command); for tracing.
    pub trace_rows: Option<Vec<(usize, u32, String)>>,
    pub max_log: usize,
}

const SECS_PER_CHAR_MAX: f32 = 0.1;
/// How long a Shake lasts and how far it throws the picture (screen pixels).
pub const SHAKE_SECS: f32 = 1.0;
pub const SHAKE_PIXELS: f32 = 30.0;

impl Engine {
    pub fn new(mut res: Box<dyn Res>) -> Result<Engine, String> {
        let raw = res.read("scenario.json").ok_or("pack has no scenario.json")?;
        let j: serde_json::Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        let scen = Scenario::load(&j);
        // Index the pack by file stem for the graphic and sound tables.
        let mut keys: HashMap<String, Vec<String>> = HashMap::new();
        for n in res.names() {
            let (stem, ok) = if let Some(s) = n.strip_suffix(".png").filter(|_| n.starts_with("img/")) {
                (s, true)
            } else if let Some(s) = n.strip_suffix(".json").filter(|_| n.starts_with("dice/")) {
                (s, true)
            } else if let Some(s) = n.strip_suffix(".ogg").filter(|_| n.starts_with("snd/")) {
                (s, true)
            } else {
                ("", false)
            };
            if ok {
                let base = stem.rsplit('/').next().unwrap_or(stem).to_string();
                keys.entry(base).or_default().push(n.clone());
                // Also index "folder/name" for event pictures in sub folders.
                let mut parts = stem.rsplit('/');
                if let (Some(b), Some(d)) = (parts.next(), parts.next()) {
                    keys.entry(format!("{d}/{b}")).or_default().push(n.clone());
                }
            }
        }
        let bg_layer = scen
            .layers
            .iter()
            .find(|l| l.kind.eq_ignore_ascii_case("Bg"))
            .map(|l| l.name.clone())
            .unwrap_or_else(|| "BG".into());
        let mut e = Engine {
            scen,
            res,
            lang: 1,
            params: Params::new(),
            sys: System::default(),
            pc: 0,
            wait: Wait::Idle,
            layers: BTreeMap::new(),
            bg_layer,
            fade_ui: Fade::default(),
            fade_stage: Fade::default(),
            shake: 0.0,
            sepia: false,
            window: "MessageWindow".into(),
            window_on: false,
            menu_on: true,
            name: String::new(),
            face: None,
            glyphs: Vec::new(),
            shown: 0.0,
            typing: false,
            clear_next: true,
            page_rows: Vec::new(),
            speaker_row: None,
            stale: true,
            choices: Vec::new(),
            if_stack: Vec::new(),
            audio: Vec::new(),
            bgm: None,
            backlog: VecDeque::new(),
            gui: BTreeMap::new(),
            skip: false,
            auto: false,
            auto_t: 0.0,
            page_snap: None,
            replay: false,
            ended: false,
            messages: Vec::new(),
            start_label: "Start".into(),
            keys,
            dice: HashMap::new(),
            sizes: HashMap::new(),
            unknown: BTreeSet::new(),
            trace_rows: None,
            max_log: 100,
        };
        e.reset_params();
        Ok(e)
    }

    /// Parameters at the start of a new game (system ones are kept).
    pub fn reset_params(&mut self) {
        self.params.clear();
        for p in &self.scen.params {
            let v = Val::parse_typed(&p.kind, &p.value);
            if p.scope.eq_ignore_ascii_case("System") {
                let cur = self.sys.params.get(&p.name).cloned().unwrap_or(v);
                self.sys.params.insert(p.name.clone(), cur.clone());
                self.params.insert(p.name.clone(), cur);
            } else {
                self.params.insert(p.name.clone(), v);
            }
        }
        self.params.insert("paramLanguage".into(), Val::Str(self.sys.lang.clone()));
    }

    pub fn set_language(&mut self, name: &str) {
        if let Some(i) = crate::scenario::lang_index(name) {
            self.lang = i;
            self.sys.lang = crate::scenario::LANGS[i].to_string();
            self.params.insert("paramLanguage".into(), Val::Str(self.sys.lang.clone()));
            self.remake_page();
        }
    }

    /// Re-read the page and speaker on screen in the current language. The backlog
    /// and choices keep the text they were made with, as in the original.
    fn remake_page(&mut self) {
        if let Some(row) = self.speaker_row.clone() {
            self.speak(&row);
        }
        if self.page_rows.is_empty() {
            return;
        }
        let all = self.shown as usize >= self.glyphs.len();
        self.glyphs.clear();
        for row in &self.page_rows {
            self.glyphs.extend(text::parse(row.text_in(self.lang), &self.params));
            if row.page.eq_ignore_ascii_case("br") {
                self.glyphs.push(Glyph { ch: '\n', style: Default::default() });
            }
        }
        let len = self.glyphs.len() as f32;
        self.shown = if all { len } else { self.shown.min(len) };
    }

    // ---- resources ----

    /// Find a pack entry for a file named in a setting sheet.
    pub fn find(&self, file: &str, folders: &[&str]) -> Option<String> {
        let key = file_key(file);
        let base = key.rsplit('/').next().unwrap_or(&key).to_string();
        let cands = self.keys.get(&key).or_else(|| self.keys.get(&base))?;
        for f in folders {
            if let Some(c) = cands.iter().find(|c| c.contains(f)) {
                return Some(c.clone());
            }
        }
        cands.first().cloned()
    }

    fn picture(&mut self, file: &str, sub: &str, file_type: &str, folders: &[&str]) -> Option<String> {
        let entry = self.find(file, folders)?;
        if entry.starts_with("dice/") || file_type.eq_ignore_ascii_case("Dicing") {
            let pat = if sub.is_empty() { self.first_pattern(&entry)? } else { sub.to_string() };
            if !self.dice_json(&entry)?["patterns"][&pat].is_object() {
                return None;
            }
            return Some(format!("{entry}#{pat}"));
        }
        Some(entry)
    }

    fn first_pattern(&mut self, entry: &str) -> Option<String> {
        self.dice_json(entry)?["patterns"].as_object()?.keys().next().cloned()
    }

    pub fn dice_json(&mut self, entry: &str) -> Option<&serde_json::Value> {
        if !self.dice.contains_key(entry) {
            let raw = self.res.read(entry)?;
            let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
            self.dice.insert(entry.to_string(), v);
        }
        self.dice.get(entry)
    }

    /// Pixel size of a picture key (PNG header or Dicing pattern size).
    pub fn pic_size(&mut self, key: &str) -> (f32, f32) {
        if let Some(s) = self.sizes.get(key) {
            return *s;
        }
        let s = if let Some((entry, pat)) = key.split_once('#') {
            let j = self.dice_json(entry).map(|j| j["patterns"][pat].clone()).unwrap_or_default();
            (j["w"].as_f64().unwrap_or(0.0) as f32, j["h"].as_f64().unwrap_or(0.0) as f32)
        } else {
            match self.res.read(key) {
                Some(d) if d.len() > 24 => (
                    u32::from_be_bytes([d[16], d[17], d[18], d[19]]) as f32,
                    u32::from_be_bytes([d[20], d[21], d[22], d[23]]) as f32,
                ),
                _ => (0.0, 0.0),
            }
        };
        self.sizes.insert(key.to_string(), s);
        s
    }

    fn sound(&self, label: &str) -> Option<(String, f32, String)> {
        let d = self.scen.sounds.get(label);
        let (file, vol, kind) = match d {
            Some(d) => (d.file.clone(), d.volume, d.kind.to_ascii_lowercase()),
            None => (label.to_string(), 1.0, String::new()),
        };
        let folder = match kind.as_str() {
            "bgm" => "sound/bgm/",
            "se" => "sound/se/",
            "ambience" => "sound/ambience/",
            "voice" => "sound/voice/",
            _ => "sound/",
        };
        Some((self.find(&file, &[folder, "sound/"])?, vol, kind))
    }

    // ---- running ----

    pub fn start(&mut self, label: &str) {
        self.reset_stage();
        self.reset_params();
        self.jump(label);
        self.wait = Wait::None;
        self.ended = false;
    }

    pub fn reset_stage(&mut self) {
        self.layers.clear();
        self.glyphs.clear();
        self.page_rows.clear();
        self.speaker_row = None;
        self.name.clear();
        self.face = None;
        self.choices.clear();
        self.if_stack.clear();
        self.window_on = false;
        self.menu_on = true;
        self.window = "MessageWindow".into();
        self.sepia = false;
        self.fade_ui = Fade::default();
        self.fade_stage = Fade::default();
        self.gui.clear();
        self.skip = false;
        self.auto = false;
        self.backlog.clear();
        self.replay = false;
        self.clear_next = true;
        self.stale = true;
        self.page_snap = None;
    }

    pub fn stop_sound(&mut self) {
        for ch in ["bgm", "se", "ambience", "voice"] {
            self.audio.push(AudioCmd::Stop { ch: ch.into(), fade: 0.0 });
        }
        self.bgm = None;
    }

    pub fn jump(&mut self, label: &str) {
        match self.scen.label(label) {
            Some(i) => self.pc = i,
            None => {
                self.unknown.insert(format!("label {label}"));
                self.pc = self.scen.rows.len();
            }
        }
        self.if_stack.clear();
    }

    /// Offset of the screen while a Shake runs: random per 1/60 s, fading out linearly.
    pub fn shake_offset(&self) -> (f32, f32) {
        if self.shake <= 0.0 {
            return (0.0, 0.0);
        }
        let k = ((SHAKE_SECS - self.shake) * 60.0).max(0.0) as u64;
        let noise = |i: u64| {
            let mut z = (k * 2 + i).wrapping_add(0x9E3779B97F4A7C15).wrapping_mul(0xBF58476D1CE4E5B9);
            z ^= z >> 31;
            z = z.wrapping_mul(0x94D049BB133111EB);
            z ^= z >> 29;
            (z >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
        };
        let a = SHAKE_PIXELS * (self.shake / SHAKE_SECS);
        (noise(0) * a, noise(1) * a)
    }

    pub fn running(&self) -> bool {
        !matches!(self.wait, Wait::Idle)
    }

    /// Advance time. Returns true while the scenario is running.
    pub fn update(&mut self, dt: f32) -> bool {
        let fast = self.skip_now();
        let dt_eff = if fast { dt.max(1.0 / 20.0) * 8.0 } else { dt };
        // Fades and picture transitions.
        let a = self.fade_ui.step(dt_eff);
        let b = self.fade_stage.step(dt_eff);
        for l in self.layers.values_mut() {
            for s in [&mut l.cur, &mut l.old].into_iter().flatten() {
                if s.fade_len > 0.0 {
                    s.fade = (s.fade + dt_eff).min(s.fade_len);
                }
            }
            if let Some(o) = &l.old {
                if o.fade >= o.fade_len {
                    l.old = None;
                }
            }
            if let Some(c) = &mut l.cur {
                if c.fade_len > 0.0 && c.fade >= c.fade_len {
                    c.fade_len = 0.0;
                }
            }
        }
        if self.shake > 0.0 {
            self.shake = (self.shake - dt).max(0.0);
        }
        match self.wait {
            Wait::Idle => return false,
            Wait::Fade => {
                if !(a || b) {
                    self.wait = Wait::None;
                }
            }
            Wait::Time(t) => {
                let t = t - dt_eff;
                self.wait = if t <= 0.0 { Wait::None } else { Wait::Time(t) };
            }
            Wait::Page | Wait::Typing => {
                if self.typing {
                    self.type_text(dt, fast);
                    if self.shown >= self.glyphs.len() as f32 {
                        self.shown = self.glyphs.len() as f32;
                        self.typing = false;
                        self.auto_t = 0.0;
                    }
                } else if self.wait == Wait::Typing {
                    self.wait = Wait::None;
                } else if fast {
                    self.end_page();
                } else if self.auto {
                    self.auto_t += dt;
                    let need = 0.5 + (1.0 - self.sys.auto_speed) * 2.5 + 0.02 * self.glyphs.len() as f32;
                    if self.auto_t >= need {
                        self.end_page();
                    }
                }
            }
            Wait::Choice => {
                if self.skip && self.sys.stop_skip_choice {
                    self.skip = false;
                }
            }
            Wait::NameInput | Wait::None => {}
        }
        let mut guard = 0;
        while self.wait == Wait::None && guard < 2000 {
            guard += 1;
            self.step();
        }
        true
    }

    /// Reveal more of the page. A <speed> tag gives its characters' seconds each, which neither the
    /// speed setting nor skipping changes (the original's `EnableSkipSpeedTag` is off).
    fn type_text(&mut self, dt: f32, fast: bool) {
        let normal = if fast { 0.0 } else { self.char_secs() };
        let mut left = dt;
        while (self.shown as usize) < self.glyphs.len() {
            let i = self.shown as usize;
            let secs = self.glyphs[i].style.speed.unwrap_or(normal);
            let need = ((i + 1) as f32 - self.shown) * secs;
            if need > left {
                self.shown += left / secs;
                return;
            }
            left -= need;
            self.shown = (i + 1) as f32;
        }
    }

    fn char_secs(&self) -> f32 {
        SECS_PER_CHAR_MAX * (1.0 - self.sys.msg_speed)
    }

    pub fn skip_now(&self) -> bool {
        self.skip && (self.sys.skip_unread || self.sys.read.contains(&self.pc.saturating_sub(1)))
    }

    /// A tap on the stage or message window.
    pub fn tap(&mut self) {
        if self.skip {
            self.skip = false;
            return;
        }
        if matches!(self.wait, Wait::Page | Wait::Typing) {
            if self.typing && (self.shown as usize) < self.glyphs.len() {
                // A tap finishes the line, except inside <speed> text.
                if self.glyphs[self.shown as usize].style.speed.is_none() {
                    self.shown = self.glyphs.len() as f32;
                    self.typing = false;
                }
            } else if self.wait == Wait::Page {
                self.end_page();
            }
        }
    }

    fn end_page(&mut self) {
        self.wait = Wait::None;
        self.auto_t = 0.0;
    }

    /// The player chose choice `i`.
    pub fn choose(&mut self, i: usize) {
        if self.wait != Wait::Choice {
            return;
        }
        if let Some(c) = self.choices.get(i).cloned() {
            self.choices.clear();
            self.jump(&c.label);
            self.wait = Wait::None;
        }
    }

    pub fn name_entered(&mut self, param: &str, value: &str) {
        let v = value.trim();
        if !v.is_empty() {
            self.params.insert(param.to_string(), Val::Str(v.to_string()));
        }
        if self.wait == Wait::NameInput {
            self.wait = Wait::None;
        }
    }

    fn row(&self) -> Option<&Row> {
        self.scen.rows.get(self.pc)
    }

    fn cond_skip(&self) -> bool {
        self.if_stack.iter().any(|(on, _)| !on)
    }

    fn step(&mut self) {
        let Some(row) = self.row().cloned() else {
            self.ended = true;
            self.wait = Wait::Idle;
            return;
        };
        let cmd = row.cmd.as_str();
        crate::audit::note(|| format!("run {}", crate::audit::cmd_key(cmd)));
        crate::audit::note(|| format!("row {}", self.pc));
        // Conditional blocks.
        match cmd {
            "If" => {
                let parent_on = !self.cond_skip();
                let v = parent_on && expr::eval(row.arg(1), &self.params).truthy();
                self.if_stack.push((v, v));
                self.pc += 1;
                return;
            }
            "ElseIf" => {
                let parent_on = self.if_stack.len() < 2 || self.if_stack[..self.if_stack.len() - 1].iter().all(|x| x.0);
                if let Some(top) = self.if_stack.last_mut() {
                    let v = parent_on && !top.1 && expr::eval(row.arg(1), &self.params).truthy();
                    top.0 = v;
                    top.1 |= v;
                }
                self.pc += 1;
                return;
            }
            "Else" => {
                let parent_on = self.if_stack.len() < 2 || self.if_stack[..self.if_stack.len() - 1].iter().all(|x| x.0);
                if let Some(top) = self.if_stack.last_mut() {
                    top.0 = parent_on && !top.1;
                    top.1 = true;
                }
                self.pc += 1;
                return;
            }
            "EndIf" => {
                self.if_stack.pop();
                self.pc += 1;
                return;
            }
            _ => {}
        }
        if self.cond_skip() {
            self.pc += 1;
            return;
        }
        if let Some(t) = &mut self.trace_rows {
            t.push((self.pc, row.line, row.cmd.clone()));
        }
        // Pending choices are shown before the next non-choice row.
        if !self.choices.is_empty() && cmd != "Selection" {
            // The original empties the message window (name, icon, text) when choices appear.
            self.name.clear();
            self.face = None;
            self.glyphs.clear();
            self.page_rows.clear();
            self.speaker_row = None;
            self.shown = 0.0;
            self.typing = false;
            // What follows is a new page, so a save made there reloads after the choice.
            self.clear_next = true;
            self.wait = Wait::Choice;
            return;
        }
        self.pc += 1;
        let fade = row.argf(6).unwrap_or(0.0);
        let nowait = row.wait.eq_ignore_ascii_case("NoWait");
        match cmd {
            "" | "Character" | "Text" => self.text_row(&row),
            c if c.starts_with('*') => {
                let label = c.to_string();
                if self.scen.scenes.iter().any(|s| s.label == label) && !self.replay {
                    self.sys.scenes.insert(label);
                }
            }
            "Wait" => self.wait = Wait::Time(fade.max(row.argf(1).unwrap_or(0.0))),
            "Bg" | "BgEvent" => {
                let label = row.arg(1).to_string();
                if cmd == "BgEvent" {
                    self.sys.cg.insert(label.clone());
                }
                let layer = self.bg_layer.clone();
                self.show_texture(&label, &layer, fade);
            }
            "BgOff" | "BgEventOff" => {
                let layer = self.bg_layer.clone();
                self.hide_layer(&layer, fade);
            }
            "Sprite" => {
                let label = row.arg(1).to_string();
                let layer = if row.arg(3).is_empty() { self.default_sprite_layer() } else { row.arg(3).to_string() };
                let name = if row.arg(2).is_empty() { label.clone() } else { row.arg(2).to_string() };
                let _ = name;
                self.show_texture(&label, &layer, fade);
            }
            "SpriteOff" => {
                let target = row.arg(1).to_string();
                let names: Vec<String> = self
                    .layers
                    .iter()
                    .filter(|(n, l)| {
                        **n != self.bg_layer && l.cur.is_some() && (target.is_empty() || l.cur.as_ref().is_some_and(|s| s.label == target))
                    })
                    .map(|(n, _)| n.clone())
                    .collect();
                for n in names {
                    self.hide_layer(&n, fade);
                }
            }
            "LayerOff" => {
                let n = row.arg(1).to_string();
                self.hide_layer(&n, fade);
            }
            "FadeIn" | "FadeOut" => {
                let color = text::parse_color(row.arg(1)).map(|c| [c[0], c[1], c[2]]).unwrap_or([0, 0, 0]);
                let target = if row.arg(2).eq_ignore_ascii_case("SpriteCamera") { &mut self.fade_stage } else { &mut self.fade_ui };
                let to = if cmd == "FadeOut" { 1.0 } else { 0.0 };
                *target = Fade { alpha: target.alpha, from: target.alpha, to, t: 0.0, len: fade, color };
                if cmd == "FadeOut" && target.alpha == 0.0 {
                    target.from = 0.0;
                }
                if fade <= 0.0 {
                    target.alpha = to;
                }
                if !nowait && fade > 0.0 {
                    self.wait = Wait::Fade;
                }
            }
            "Bgm" => {
                let label = row.arg(1).to_string();
                if let Some((file, vol, _)) = self.sound(&label) {
                    let looped = !row.arg(2).eq_ignore_ascii_case("FALSE");
                    // As Utage reads them: Arg5 fades the old track out (0.2 s if empty), Arg6 fades in.
                    let (fade_in, fade_out) = (row.argf(6).unwrap_or(0.0), row.argf(5).unwrap_or(0.2));
                    self.audio.push(AudioCmd::Play { ch: "bgm".into(), file: file.clone(), volume: vol, looped, fade_in, fade_out });
                    self.bgm = Some((file, vol));
                } else {
                    self.unknown.insert(format!("sound {label}"));
                }
            }
            "StopBgm" => {
                self.audio.push(AudioCmd::Stop { ch: "bgm".into(), fade });
                self.bgm = None;
            }
            "Se" | "Ambience" | "Voice" => {
                let label = row.arg(1).to_string();
                if self.skip_now() && cmd == "Se" {
                    return;
                }
                if let Some((file, vol, _)) = self.sound(&label) {
                    let ch = cmd.to_ascii_lowercase();
                    let looped = cmd == "Ambience" && !row.arg(2).eq_ignore_ascii_case("FALSE");
                    self.audio.push(AudioCmd::Play { ch, file, volume: vol, looped, fade_in: 0.0, fade_out: 0.0 });
                } else {
                    self.unknown.insert(format!("sound {label}"));
                }
            }
            "StopSe" => self.audio.push(AudioCmd::Stop { ch: "se".into(), fade }),
            "StopAmbience" => self.audio.push(AudioCmd::Stop { ch: "ambience".into(), fade }),
            "StopVoice" => self.audio.push(AudioCmd::Stop { ch: "voice".into(), fade }),
            "StopSound" => {
                for ch in ["bgm", "se", "ambience", "voice"] {
                    self.audio.push(AudioCmd::Stop { ch: ch.into(), fade });
                }
                self.bgm = None;
            }
            "ShowMessageWindow" => self.window_on = true,
            "HideMessageWindow" => {
                self.window_on = false;
                self.clear_next = true;
                self.stale = true;
            }
            "ChangeMessageWindow" => {
                self.window = row.arg(1).to_string();
                self.clear_next = true;
                self.stale = true;
            }
            "ShowMenuButton" => self.menu_on = true,
            "HideMenuButton" => self.menu_on = false,
            "Selection" => {
                let cond = row.arg(2);
                if !cond.is_empty() && !expr::eval(cond, &self.params).truthy() {
                    return;
                }
                let txt = text::subst_params(row.text_in(self.lang), &self.params);
                self.choices.push(Choice {
                    label: row.arg(1).to_string(),
                    text: txt,
                    prefab: row.arg(4).to_string(),
                    x: row.argf(5),
                    y: row.argf(6),
                });
            }
            "Jump" => {
                let cond = row.arg(2);
                if cond.is_empty() || expr::eval(cond, &self.params).truthy() {
                    let l = row.arg(1).to_string();
                    self.jump(&l);
                }
            }
            "Param" => {
                let src = row.arg(1).to_string();
                expr::assign(&src, &mut self.params);
                self.sync_system_params();
            }
            "GuiActive" => {
                let on = !row.arg(2).eq_ignore_ascii_case("FALSE");
                self.gui.entry(row.arg(1).to_string()).or_default().active = Some(on);
            }
            "GuiSize" => {
                if let (Some(w), Some(h)) = (row.argf(2), row.argf(3)) {
                    self.gui.entry(row.arg(1).to_string()).or_default().size = Some([w, h]);
                }
            }
            "GuiPosition" => {
                if let (Some(x), Some(y)) = (row.argf(2), row.argf(3)) {
                    self.gui.entry(row.arg(1).to_string()).or_default().pos = Some([x, y]);
                }
            }
            "GuiReset" => {
                let n = row.arg(1);
                if n.is_empty() {
                    self.gui.clear();
                } else {
                    self.gui.remove(n);
                }
            }
            // Utage's Shake runs one second and moves x, y by up to 30 pixels, fading
            // out. The games put numbers in Arg2, which Shake does not read.
            "Shake" => {
                self.shake = SHAKE_SECS;
                // A tween's wait type comes from WaitType or Arg6, so the scripts'
                // "NoWait" in PageCtrl does nothing and the shake is waited out.
                if !nowait && !row.arg(6).eq_ignore_ascii_case("NoWait") {
                    self.wait = Wait::Time(SHAKE_SECS);
                }
            }
            "ImageEffect" => {
                if row.arg(2).eq_ignore_ascii_case("Sepia") {
                    self.sepia = true;
                }
            }
            "ImageEffectOff" => {
                if row.arg(2).eq_ignore_ascii_case("Sepia") || row.arg(2).is_empty() {
                    self.sepia = false;
                }
            }
            "SendMessage" | "SendMessageByName" => {
                self.messages.push((row.arg(1).to_string(), row.arg(2).to_string(), row.arg(3).to_string()));
                if cmd == "SendMessage" && row.arg(1).starts_with("InputField") {
                    self.wait = Wait::NameInput;
                }
            }
            "EndSceneGallery" => {
                if self.replay {
                    self.ended = true;
                    self.wait = Wait::Idle;
                }
            }
            "EndScenario" => {
                self.ended = true;
                self.wait = Wait::Idle;
            }
            other => {
                self.unknown.insert(format!("command {other}"));
            }
        }
    }

    fn sync_system_params(&mut self) {
        for p in &self.scen.params {
            if p.scope.eq_ignore_ascii_case("System") {
                if let Some(v) = self.params.get(&p.name) {
                    self.sys.params.insert(p.name.clone(), v.clone());
                }
            }
        }
    }

    fn default_sprite_layer(&self) -> String {
        self.scen
            .layers
            .iter()
            .find(|l| l.kind.eq_ignore_ascii_case("Sprite"))
            .map(|l| l.name.clone())
            .unwrap_or_else(|| "Sprite".into())
    }

    fn show_texture(&mut self, label: &str, layer: &str, fade: f32) {
        let def = self.scen.textures.get(label).cloned();
        let (file, sub, ft, x, y, scale, kind) = match &def {
            Some(d) => (d.file.clone(), d.sub.clone(), d.file_type.clone(), d.x, d.y, d.scale, d.kind.to_ascii_lowercase()),
            None => (label.to_string(), String::new(), String::new(), 0.0, 0.0, 1.0, String::new()),
        };
        let folders: &[&str] = match kind.as_str() {
            "bg" => &["texture/bg/", "texture/"],
            "event" => &["texture/event/", "texture/"],
            "sprite" => &["texture/sprite/", "texture/"],
            _ => &["texture/"],
        };
        let Some(key) = self.picture(&file, &sub, &ft, folders) else {
            self.unknown.insert(format!("texture {label}"));
            return;
        };
        let ld = self.scen.layers.iter().find(|l| l.name == layer).cloned();
        let (lx, ly, align) = ld.map(|l| (l.x, l.y, l.align)).unwrap_or((0.0, 0.0, String::new()));
        let pic = Pic { key, x: lx + x, y: ly + y, scale: if scale == 0.0 { 1.0 } else { scale }, align };
        let fast = self.skip_now();
        let st = self.layers.entry(layer.to_string()).or_default();
        if st.cur.as_ref().is_some_and(|c| c.pic == pic) {
            return;
        }
        let f = if fast { 0.0 } else { fade };
        st.old = st.cur.take().map(|mut o| {
            o.fade = 0.0;
            o.fade_len = f;
            o
        });
        if f <= 0.0 {
            st.old = None;
        }
        st.cur = Some(Slot { pic, label: label.to_string(), alpha: 1.0, fade: 0.0, fade_len: f });
    }

    fn hide_layer(&mut self, layer: &str, fade: f32) {
        let fast = self.skip_now();
        if let Some(st) = self.layers.get_mut(layer) {
            let f = if fast { 0.0 } else { fade };
            st.old = st.cur.take().map(|mut o| {
                o.fade = 0.0;
                o.fade_len = f;
                o
            });
            if f <= 0.0 {
                st.old = None;
            }
        }
    }

    /// Name and face icon of a row's speaker: a Character row, or a name in Arg1
    /// of a text row.
    fn speak(&mut self, row: &Row) {
        let who = row.arg(1).to_string();
        let mut pattern = row.arg(2).to_string();
        let mut char_name = who.clone();
        if let Some(rest) = pattern.strip_prefix("<Character=") {
            if let Some((c, p)) = rest.split_once('>') {
                char_name = c.to_string();
                pattern = p.to_string();
            }
        }
        if let Some(def) = self.scen.char_pattern(&char_name, &pattern).cloned() {
            let shown = if who != char_name || def.name_text.is_empty() { who.clone() } else { def.name_text.clone() };
            // Parameters are filled in first, then the result is localized
            // (the Localize sheet maps the default player name per language).
            let name = text::subst_params(self.scen.loc(&shown, self.lang), &self.params);
            let name = self.scen.loc(&name, self.lang).to_string();
            self.name = text::plain(&text::parse(&name, &self.params));
            self.face = if def.icon_file.is_empty() {
                None
            } else {
                self.picture(&def.icon_file, &def.icon_sub, "Dicing", &["texture/character/", "texture/"])
            };
        } else {
            let name = text::subst_params(self.scen.loc(&who, self.lang), &self.params);
            self.name = self.scen.loc(&name, self.lang).to_string();
            self.face = None;
        }
    }

    fn text_row(&mut self, row: &Row) {
        let raw = row.text_in(self.lang).to_string();
        if !row.arg(1).is_empty() {
            self.speak(row);
            self.speaker_row = Some(row.clone());
        } else if row.cmd.is_empty() && !raw.is_empty() {
            self.name.clear();
            self.face = None;
            self.speaker_row = None;
        }
        if raw.is_empty() {
            if row.page.eq_ignore_ascii_case("Next") {
                self.clear_next = true;
            }
            return;
        }
        if self.clear_next {
            self.glyphs.clear();
            self.page_rows.clear();
            self.shown = 0.0;
            self.page_snap = Some(self.snapshot(self.pc - 1));
        }
        self.page_rows.push(row.clone());
        let g = text::parse(&raw, &self.params);
        let start = self.glyphs.len();
        self.glyphs.extend(g);
        let page_text = text::plain(&self.glyphs[start..]);
        if self.clear_next || self.backlog.is_empty() {
            self.backlog.push_back(Log { name: self.name.clone(), text: page_text });
            while self.backlog.len() > self.max_log {
                self.backlog.pop_front();
            }
        } else if let Some(last) = self.backlog.back_mut() {
            last.text.push_str(&page_text);
        }
        self.window_on = true;
        self.stale = false;
        self.typing = true;
        let page = row.page.to_ascii_lowercase();
        match page.as_str() {
            "br" => {
                self.glyphs.push(Glyph { ch: '\n', style: Default::default() });
                self.clear_next = false;
                self.wait = Wait::None;
                self.shown = self.glyphs.len() as f32;
                self.typing = false;
            }
            "input" => {
                self.clear_next = false;
                self.wait = Wait::Page;
            }
            "next" => {
                self.clear_next = true;
                self.wait = Wait::Typing;
            }
            _ => {
                self.clear_next = true;
                self.wait = Wait::Page;
            }
        }
        self.sys.read.insert(self.pc - 1);
    }

    // ---- stage ----

    /// Everything to draw on the stage, bottom to top.
    pub fn stage(&mut self) -> Vec<StageItem> {
        let mut order: Vec<(i32, String)> = self
            .layers
            .keys()
            .map(|n| {
                let o = if *n == self.bg_layer {
                    i32::MIN
                } else {
                    self.scen.layers.iter().find(|l| &l.name == n).map(|l| l.order).unwrap_or(0)
                };
                (o, n.clone())
            })
            .collect();
        order.sort();
        let mut out = Vec::new();
        for (_, n) in order {
            let l = &self.layers[&n];
            for (s, old) in [(&l.old, true), (&l.cur, false)] {
                if let Some(s) = s {
                    let a = if s.fade_len > 0.0 {
                        let t = s.fade / s.fade_len;
                        if old {
                            1.0 - t
                        } else {
                            t
                        }
                    } else if old {
                        0.0
                    } else {
                        1.0
                    };
                    if a > 0.0 {
                        out.push(StageItem { key: s.pic.key.clone(), x: s.pic.x, y: s.pic.y, scale: s.pic.scale, align: s.pic.align.clone(), alpha: a });
                    }
                }
            }
        }
        out
    }

    // ---- save ----

    pub fn snapshot(&self, row: usize) -> Snapshot {
        let mut layers = self.layers.clone();
        for l in layers.values_mut() {
            l.old = None;
        }
        Snapshot {
            row,
            params: self.params.clone(),
            layers,
            bgm: self.bgm.clone(),
            window: self.window.clone(),
            window_on: self.window_on,
            menu_on: self.menu_on,
            gui: self.gui.clone(),
            sepia: self.sepia,
            text: text::plain(&self.glyphs),
            name: self.name.clone(),
            date: String::new(),
            sheet: self.scen.rows.get(row).map(|r| r.sheet.clone()).unwrap_or_default(),
        }
    }

    /// The state to save now: the start of the current page.
    pub fn save_state(&self) -> Option<Snapshot> {
        let mut s = self.page_snap.clone()?;
        let mut preview = (self.name.clone(), text::plain(&self.glyphs));
        // The window is empty on a choice screen; the slot shows the line before it.
        if preview.1.is_empty() {
            if let Some(last) = self.backlog.back() {
                preview = (last.name.clone(), last.text.clone());
            }
        }
        s.text = preview.1;
        s.name = preview.0;
        Some(s)
    }

    pub fn restore(&mut self, s: &Snapshot) {
        self.reset_stage();
        self.params = s.params.clone();
        self.layers = s.layers.clone();
        for l in self.layers.values_mut() {
            if let Some(c) = &mut l.cur {
                c.alpha = 1.0;
                c.fade_len = 0.0;
            }
        }
        self.window = s.window.clone();
        self.window_on = s.window_on;
        self.menu_on = s.menu_on;
        self.gui = s.gui.clone();
        self.sepia = s.sepia;
        self.stop_sound();
        if let Some((file, vol)) = &s.bgm {
            self.audio.push(AudioCmd::Play { ch: "bgm".into(), file: file.clone(), volume: *vol, looped: true, fade_in: 0.5, fade_out: 0.2 });
            self.bgm = Some((file.clone(), *vol));
        }
        self.pc = s.row;
        self.rebuild_if_stack();
        self.wait = Wait::None;
        self.ended = false;
    }

    /// Recreate the If nesting at `pc` after a load (scan from the sheet start).
    fn rebuild_if_stack(&mut self) {
        self.if_stack.clear();
        let sheet = match self.scen.rows.get(self.pc) {
            Some(r) => r.sheet.clone(),
            None => return,
        };
        let mut i = self.pc;
        while i > 0 && self.scen.rows[i - 1].sheet == sheet {
            i -= 1;
        }
        let mut depth = 0i32;
        for r in &self.scen.rows[i..self.pc] {
            match r.cmd.as_str() {
                "If" => depth += 1,
                "EndIf" => depth -= 1,
                _ => {}
            }
        }
        for _ in 0..depth.max(0) {
            self.if_stack.push((true, true));
        }
    }
}
