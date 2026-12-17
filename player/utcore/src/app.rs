// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's screens on top of the engine: title, message windows, menu,
//! choices, backlog, config, save/load, galleries and dialogs.
//!
//! Screens are the nodes of the UI scene. Buttons call methods by name (the
//! scene's persistent calls); `call` implements the ones the games use.

use crate::engine::{Engine, Res, Snapshot, Wait};
use crate::scenario::{lang_index, LANGS};
use crate::ui::{fnum, NodeId, Ui};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub const SLOTS_PER_PAGE: usize = 10;
pub const PAGES: usize = 10;

/// What the frontend must do for the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Quit,
    Screenshot,
    /// Capture the frame being drawn as the save thumbnail (`App::thumb`).
    Thumb,
    /// Show the on-screen keyboard and report with `App::text_entered`.
    TextInput { param: String, current: String },
    SaveSystem,
    SaveSlot(usize),
    /// Desktop: switch full screen on or off.
    Fullscreen(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Dialog {
    ExitGame,
    BackToTitle,
    Overwrite(usize),
    LoadSlot(usize),
}

#[derive(Debug, Clone, PartialEq)]
enum Pending {
    None,
    Choices(usize),
}

pub struct App {
    /// Set by the frontend: desktop-only options (full screen, mouse wheel) are shown.
    pub desktop: bool,
    pub e: Engine,
    pub ui: Ui,
    loc: HashMap<String, Vec<String>>,
    pub views: HashMap<String, NodeId>,
    pub view: String,
    prev_view: String,
    pub windows: Vec<(String, NodeId)>,
    pub message_text: Option<NodeId>,
    /// Where the renderer's last frame of message text ended (x, baseline).
    pub text_end: Option<(f32, f32)>,
    pub requests: Vec<Request>,
    pub slots: BTreeMap<usize, Snapshot>,
    /// The latest captured game frame (PNG), used for the next save.
    pub thumb: Option<Vec<u8>>,
    /// Per-slot thumbnails (PNG) with a version for the image cache.
    pub thumbs: HashMap<usize, (u32, Vec<u8>)>,
    thumb_gen: u32,
    /// A view to open on the next update, after the thumbnail capture.
    pending_view: Option<(&'static str, bool)>,
    save_mode: bool,
    save_page: usize,
    dialog: Option<(Dialog, NodeId)>,
    pending: Pending,
    choice_nodes: Vec<NodeId>,
    gui_orig: HashMap<NodeId, (bool, [f32; 2], [f32; 2])>,
    hide_ui: bool,
    backlog_open: bool,
    pub start_label: String,
    pub game_id: String,
    drag: Option<Drag>,
    pub cg_view: Vec<String>,
    cg_index: usize,
    gallery_tab: usize,
    pub blink: f32,
    lang_order: Vec<String>,
    pub title_fade: f32,
}

#[derive(Debug, Clone, Copy)]
enum Drag {
    Slider(NodeId),
    Scroll { node: NodeId, last_y: f32, moved: f32 },
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

impl App {
    pub fn new(mut res: Box<dyn Res>) -> Result<App, String> {
        let uij: Value = serde_json::from_slice(&res.read("ui.json").ok_or("pack has no ui.json")?).map_err(|e| e.to_string())?;
        let game: Value = serde_json::from_slice(&res.read("game.json").ok_or("no game.json")?).map_err(|e| e.to_string())?;
        let w = game["width"].as_f64().unwrap_or(1920.0) as f32;
        let h = game["height"].as_f64().unwrap_or(1080.0) as f32;
        // UI string tables (Key, Japanese, English ...).
        let mut loc: HashMap<String, Vec<String>> = HashMap::new();
        for n in res.names() {
            if n.starts_with("loc/") && n.ends_with(".tsv") {
                if let Some(d) = res.read(&n) {
                    let t = String::from_utf8_lossy(&d).trim_start_matches('\u{feff}').to_string();
                    let mut lines = t.lines();
                    let head: Vec<String> = lines.next().unwrap_or("").split('\t').map(|x| x.trim().to_string()).collect();
                    for l in lines {
                        let cells: Vec<&str> = l.split('\t').collect();
                        if cells.len() < 2 {
                            continue;
                        }
                        let mut v = vec![String::new(); LANGS.len()];
                        for (i, c) in cells.iter().enumerate().skip(1) {
                            if let Some(li) = head.get(i).and_then(|h| lang_index(h)) {
                                v[li] = c.replace("\\n", "\n");
                            }
                        }
                        loc.entry(cells[0].trim().to_string()).or_insert(v);
                    }
                }
            }
        }
        let ui = Ui::load(&uij, w, h);
        let e = Engine::new(res)?;
        let mut app = App {
            e,
            ui,
            loc,
            views: HashMap::new(),
            view: String::new(),
            prev_view: String::new(),
            windows: Vec::new(),
            message_text: None,
            text_end: None,
            requests: Vec::new(),
            thumb: None,
            thumbs: HashMap::new(),
            thumb_gen: 0,
            pending_view: None,
            slots: BTreeMap::new(),
            save_mode: false,
            save_page: 0,
            dialog: None,
            pending: Pending::None,
            choice_nodes: Vec::new(),
            gui_orig: HashMap::new(),
            hide_ui: false,
            backlog_open: false,
            desktop: false,
            start_label: "Start".into(),
            game_id: game["project"].as_str().unwrap_or("game").to_string(),
            drag: None,
            cg_view: Vec::new(),
            cg_index: 0,
            gallery_tab: 0,
            blink: 0.0,
            lang_order: vec![
                "English".into(),
                "Japanese".into(),
                "ChineseSimplified".into(),
                "ChineseTraditional".into(),
                "Korean".into(),
                "Thai".into(),
                "Spanish".into(),
                "Swedish".into(),
            ],
            title_fade: 0.0,
        };
        app.setup();
        Ok(app)
    }

    fn setup(&mut self) {
        for kind in [
            "UtageUguiTitle",
            "UtageUguiMainGame",
            "UtageUguiConfig",
            "UtageUguiSaveLoad",
            "UtageUguiGallery",
            "UtageUguiCgGalleryViewer",
            "UtageUguiLoadWaitTMP",
            "UtageUguiBoot",
        ] {
            if let Some(n) = self.ui.find_comp(kind) {
                self.views.insert(kind.to_string(), n);
            }
        }
        for (_, &n) in &self.views {
            self.ui.nodes[n].active = false;
        }
        // The scenario to start from, as the engine starter says.
        let mut stack = self.ui.roots.clone();
        while let Some(n) = stack.pop() {
            for c in &self.ui.nodes[n].comps {
                if c.kind == "AdvEngineStarter" {
                    let l = s(&c.data["startScenario"]);
                    if !l.is_empty() {
                        self.start_label = l;
                    }
                }
                if c.kind == "AdvBacklogManager" {
                    if let Some(m) = c.data["maxLog"].as_u64() {
                        self.e.max_log = (m as usize).max(10);
                    }
                }
                if c.kind == "AdvConfig" {
                    let d = &c.data["defaultData"];
                    let sy = &mut self.e.sys;
                    sy.master = fnum(&d["soundMasterVolume"]);
                    sy.bgm = fnum(&d["bgmVolume"]);
                    sy.se = fnum(&d["seVolume"]);
                    sy.ambience = fnum(&d["ambienceVolume"]);
                    sy.voice = fnum(&d["voiceVolume"]);
                    sy.msg_speed = fnum(&d["messageSpeed"]);
                    sy.auto_speed = fnum(&d["autoBrPageSpeed"]);
                    sy.window_alpha = fnum(&d["messageWindowTransparency"]);
                    sy.skip_unread = d["isSkipUnread"].as_i64() != Some(0);
                    sy.stop_skip_choice = d["isStopSkipInSelection"].as_i64() != Some(0);
                }
            }
            stack.extend(self.ui.nodes[n].children.clone());
        }
        // Message windows.
        let mut stack = self.ui.roots.clone();
        while let Some(n) = stack.pop() {
            if self.ui.has(n, "AdvUguiMessageWindowTMP") || self.ui.has(n, "AdvUguiMessageWindow") {
                self.windows.push((self.ui.nodes[n].name.clone(), n));
            }
            stack.extend(self.ui.nodes[n].children.clone());
        }
        // Things that only make sense on the desktop original.
        for name in [
            "UpdateGame",
            "DebugMenu",
            "InputField (Legacy)",
            "InputField_Name",
            "Indicator",
            "GuideMessage",
            "PlayerPrefsDelete",
            "Quit",
            "TitleFadeImage",
            "RecieveMessageSample_TMP",
        ] {
            while let Some(n) = self.find_live(name) {
                self.ui.nodes[n].active = false;
                if !self.ui.nodes[n].active {
                    break;
                }
            }
        }
        if let Some(b) = self.backlog_root() {
            self.ui.nodes[b].active = false;
        }
        for name in ["Dialog1Button", "Dialog2Button", "Dialog3Button", "DialogGameExit"] {
            if let Some(n) = self.ui.find(name) {
                self.ui.nodes[n].active = false;
            }
        }
        // Template items that live in the scene: hidden; copies are made.
        if let Some(sel) = self.ui.find_comp("AdvUguiSelectionManager") {
            for n in self.ui.descendants_with(sel, "AdvUguiSelection") {
                self.ui.nodes[n].active = false;
            }
        }
        if let Some(bl) = self.backlog_root() {
            for n in self.ui.descendants_with(bl, "AdvUguiBacklogTMP") {
                self.ui.nodes[n].active = false;
            }
        }
        self.apply_language();
        self.open_view("UtageUguiTitle");
        self.title_fade = 1.0;
    }

    /// The backlog panel (not the menu button of the same name).
    fn backlog_root(&self) -> Option<NodeId> {
        (0..self.ui.nodes.len()).find(|&n| {
            let nd = &self.ui.nodes[n];
            !nd.dead && nd.name == "BackLog" && !self.ui.has(n, "Button") && !self.ui.descendants_with(n, "AdvUguiBacklogTMP").is_empty()
        })
    }

    /// A live copy of a prefab or template under `parent`.
    fn spawn(&mut self, src: NodeId, parent: NodeId) -> NodeId {
        let n = self.ui.instantiate(src, parent);
        self.ui.nodes[n].active = true;
        n
    }

    /// Save slots on one page: as many grid cells as fit.
    fn slots_per_page(&self) -> usize {
        let Some(v) = self.views.get("UtageUguiSaveLoad").copied() else { return SLOTS_PER_PAGE };
        let grid = self
            .ui
            .comp(v, "UtageUguiSaveLoad")
            .and_then(|c| self.ui.ref_node(&c.data["gridPage"]))
            .and_then(|gp| self.ui.comp(gp, "UguiGridPage"))
            .and_then(|g| self.ui.ref_node(&g.data["grid"]));
        let Some(g) = grid else { return SLOTS_PER_PAGE };
        let Some(c) = self.ui.comp(g, "GridLayoutGroup") else { return SLOTS_PER_PAGE };
        let d = &c.data;
        let h = self.ui.nodes[g].world.h.max(self.ui.nodes[g].rect.size[1]);
        let pad = fnum(&d["m_Padding"]["m_Top"]) + fnum(&d["m_Padding"]["m_Bottom"]);
        let (cy, sy) = (fnum(&d["m_CellSize"]["y"]), fnum(&d["m_Spacing"]["y"]));
        let rows = (((h - pad + sy) / (cy + sy).max(1.0)).floor() as usize).max(1);
        let cols = d["m_ConstraintCount"].as_u64().unwrap_or(2).max(1) as usize;
        rows * cols
    }

    fn find_live(&self, name: &str) -> Option<NodeId> {
        let mut stack: Vec<NodeId> = self.ui.roots.clone();
        while let Some(n) = stack.pop() {
            if self.ui.nodes[n].name == name && self.ui.nodes[n].active {
                return Some(n);
            }
            stack.extend(self.ui.nodes[n].children.clone());
        }
        None
    }

    // ---- language ----

    pub fn lang_name(&self) -> &'static str {
        LANGS[self.e.lang]
    }

    pub fn tr(&self, key: &str) -> Option<String> {
        if self.e.scen.localize.contains_key(key) {
            return Some(self.e.scen.loc(key, self.e.lang).to_string());
        }
        let v = self.loc.get(key)?;
        for i in [self.e.lang, 1, 0] {
            if !v[i].is_empty() {
                return Some(v[i].clone());
            }
        }
        None
    }

    pub fn set_language(&mut self, name: &str) {
        self.e.set_language(name);
        self.apply_language();
        self.requests.push(Request::SaveSystem);
    }

    fn apply_language(&mut self) {
        let mut stack = self.ui.roots.clone();
        let mut sets = Vec::new();
        while let Some(n) = stack.pop() {
            for c in &self.ui.nodes[n].comps {
                if c.kind == "UguiLocalize" {
                    let key = s(&c.data["key"]);
                    if let Some(t) = self.tr(&key) {
                        sets.push((n, t));
                    }
                }
                if c.kind == "DisplayLanguage" {
                    if let Some(t) = self.ui.ref_node(&c.data["languageText"]) {
                        sets.push((t, self.language_label()));
                    }
                }
            }
            stack.extend(self.ui.nodes[n].children.clone());
        }
        for (n, t) in sets {
            self.ui.set_text(n, &t);
        }
        // Per-language sprites.
        let lang = self.lang_name().to_string();
        let mut stack = self.ui.roots.clone();
        while let Some(n) = stack.pop() {
            stack.extend(self.ui.nodes[n].children.clone());
            if let Some(c) = self.ui.comp(n, "UguiLocalizeImage") {
                let pick = c.data["localizeSprites"].as_array().and_then(|l| {
                    l.iter().find(|e| e["language"].as_str() == Some(&lang)).and_then(|e| e["sprite"]["sprite"].as_str()).map(|s| format!("ui/{s}.png"))
                });
                self.ui.nodes[n].image = pick;
            }
        }
        self.ui.layout();
        // LangCheck toggles (LL1): one per language, named Toggle_<Lang>.
        let mut stack = self.ui.roots.clone();
        let cur = self.lang_name().to_ascii_lowercase();
        while let Some(n) = stack.pop() {
            if self.ui.has(n, "Toggle") && self.ui.nodes[n].name.starts_with("Toggle_") {
                let on = self.ui.nodes[n].name[7..].to_ascii_lowercase().replace('-', "") == cur;
                self.set_toggle(n, on);
            }
            stack.extend(self.ui.nodes[n].children.clone());
        }
    }

    fn language_label(&self) -> String {
        match self.lang_name() {
            "Spanish" => "Spain-Spanish".into(),
            "Swedish" => "Latin-Spanish".into(),
            l => l.to_string(),
        }
    }

    // ---- views ----

    pub fn open_view(&mut self, kind: &str) {
        if !self.view.is_empty() && self.view != kind {
            if let Some(&n) = self.views.get(&self.view) {
                self.ui.nodes[n].active = false;
            }
            self.prev_view = self.view.clone();
        }
        self.view = kind.to_string();
        if let Some(&n) = self.views.get(kind) {
            self.ui.nodes[n].active = true;
        }
        match kind {
            "UtageUguiConfig" => self.refresh_config(),
            "UtageUguiSaveLoad" => self.refresh_saveload(),
            "UtageUguiGallery" => self.refresh_gallery(),
            "UtageUguiTitle" => {
                if let Some(t) = self.ui.find_comp("UtageUguiTitle") {
                    let bgm = self.ui.nodes[t].comps.iter().find(|c| c.kind == "UtageUguiTitle").map(|c| c.data["bgm"].clone());
                    if let Some(Value::Object(m)) = bgm {
                        if let Some(Value::String(clip)) = m.get("clip") {
                            self.e.audio.push(crate::AudioCmd::Play {
                                ch: "bgm".into(),
                                file: format!("ui/{clip}.ogg"),
                                volume: 1.0,
                                looped: true,
                                fade_in: 0.5,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn back_view(&mut self) {
        let p = if self.prev_view.is_empty() || self.prev_view == self.view {
            if self.e.running() { "UtageUguiMainGame".to_string() } else { "UtageUguiTitle".to_string() }
        } else {
            self.prev_view.clone()
        };
        let p = if p == "UtageUguiMainGame" && !self.e.running() { "UtageUguiTitle".to_string() } else { p };
        self.open_view(&p);
    }

    pub fn in_game(&self) -> bool {
        self.view == "UtageUguiMainGame"
    }

    pub fn start_game(&mut self, label: &str) {
        self.e.stop_sound();
        self.e.start(label);
        self.reset_game_ui();
        self.open_view("UtageUguiMainGame");
    }

    fn reset_game_ui(&mut self) {
        self.clear_choices();
        self.hide_ui = false;
        self.backlog_open = false;
        if let Some(b) = self.backlog_root() {
            self.ui.nodes[b].active = false;
        }
    }

    /// Write the auto save slot (slot 0) if a game is in progress.
    pub fn auto_save(&mut self) {
        if self.e.running() && !self.e.replay && self.e.page_snap.is_some() {
            self.save_to(0);
        }
    }

    /// Pick choice `i` as a click on its button would.
    pub fn pick_choice(&mut self, i: usize) {
        self.clear_choices();
        self.auto_save();
        self.e.choose(i);
    }

    pub fn to_title(&mut self) {
        self.auto_save();
        self.e.wait = Wait::Idle;
        self.e.stop_sound();
        self.e.reset_stage();
        self.reset_game_ui();
        self.open_view("UtageUguiTitle");
        self.title_fade = 1.0;
        self.requests.push(Request::SaveSystem);
    }

    // ---- per frame ----

    pub fn update(&mut self, dt: f32) {
        // Wait until the frontend has captured the thumbnail frame.
        let capturing = self.requests.iter().any(|r| matches!(r, Request::Thumb));
        if let Some((v, save)) = if capturing { None } else { self.pending_view.take() } {
            self.save_mode = save;
            // Opening save/load in game refreshes the auto save.
            self.auto_save();
            self.open_view(v);
        }
        self.blink = (self.blink + dt) % 1.0;
        self.title_fade = (self.title_fade - dt).max(0.0);
        if self.in_game() && self.dialog.is_none() && !self.backlog_open {
            self.e.update(dt);
            if self.e.ended {
                self.e.ended = false;
                if self.e.replay {
                    self.e.replay = false;
                    self.e.wait = Wait::Idle;
                    self.e.stop_sound();
                    self.e.reset_stage();
                    self.open_view("UtageUguiGallery");
                } else {
                    self.to_title();
                }
            }
            if self.e.wait == Wait::NameInput && !self.requests.iter().any(|r| matches!(r, Request::TextInput { .. })) {
                // The field starts empty; an empty entry keeps the default name.
                self.requests.push(Request::TextInput { param: "player_name".into(), current: String::new() });
            }
        } else if !self.in_game() {
            self.e.update(dt);
        }
        self.sync();
        self.ui.layout();
    }

    pub fn text_entered(&mut self, param: &str, value: &str) {
        self.e.name_entered(param, value);
    }

    fn sync(&mut self) {
        let in_game = self.in_game();
        // Toggle labels that change colour with their toggle (tab buttons).
        for n in 0..self.ui.nodes.len() {
            if self.ui.nodes[n].dead {
                continue;
            }
            let Some(c) = self.ui.comp(n, "UguiToggleTextColor").cloned() else { continue };
            let on = self.ui.ref_comp(&c.data["toggle"]).map(|(t, i)| self.ui.nodes[t].comps[i].data["m_IsOn"].as_i64().unwrap_or(0) != 0 || self.ui.nodes[t].comps[i].data["m_IsOn"].as_bool() == Some(true));
            let Some(on) = on else { continue };
            let col = if on { c.data["onColor"].clone() } else { c.data["offColor"].clone() };
            if let Some((t, i)) = self.ui.ref_comp(&c.data["text"]) {
                let key = if self.ui.nodes[t].comps[i].kind == "TextMeshProUGUI" { "m_fontColor" } else { "m_Color" };
                self.ui.nodes[t].comps[i].data[key] = col;
            }
        }
        // Message windows.
        self.message_text = None;
        let windows = self.windows.clone();
        for (name, n) in windows {
            let on = in_game && self.e.window_on && !self.e.stale && name == self.e.window && !self.hide_ui && !self.backlog_open;
            self.ui.nodes[n].active = on;
            if !on {
                continue;
            }
            let comp = self.ui.nodes[n].comps.iter().find(|c| c.kind.starts_with("AdvUguiMessageWindow")).cloned();
            let Some(comp) = comp else { continue };
            if let Some(t) = self.ui.ref_node(&comp.data["textPro"]).or_else(|| self.ui.ref_node(&comp.data["text"])) {
                self.message_text = Some(t);
            }
            let name_root = self.ui.ref_node(&comp.data["characterNameRoot"]);
            if let Some(nr) = name_root {
                self.ui.nodes[nr].active = !self.e.name.is_empty();
                if let Some(nt) = self.ui.descendants_with(nr, "TextMeshProUGUI").first().copied() {
                    let nm = self.e.name.clone();
                    self.ui.set_text(nt, &nm);
                }
            }
            for fi in self.ui.descendants_with(n, "AdvUguiMessageWindowFaceIcon") {
                self.ui.nodes[fi].image = self.e.face.clone();
            }
            let waiting = self.e.wait == Wait::Page && !self.e.typing;
            // A page break shows the page icon; an input wait inside a page
            // (PageCtrl Input) shows the wait icon.
            let br = self.e.clear_next;
            for (icon, on) in [(&comp.data["iconBrPage"], br), (&comp.data["iconWaitInput"], !br)] {
                if let Some(i) = self.ui.ref_node(icon) {
                    self.ui.nodes[i].active = waiting && on;
                }
            }
            // Window transparency setting.
            if let Some(mc) = self.ui.find_in(n, "MessageWindowCanvas") {
                self.ui.nodes[mc].tint = Some([1.0, 1.0, 1.0, 1.0 - self.e.sys.window_alpha]);
            }
        }
        // Menu buttons.
        if let Some(m) = self.ui.find_comp("UtageUguiMenuButtons") {
            self.ui.nodes[m].active = in_game && self.e.menu_on && !self.hide_ui && !self.backlog_open;
            let c = self.ui.nodes[m].comps.iter().find(|c| c.kind == "UtageUguiMenuButtons").cloned();
            if let Some(c) = c {
                let (auto, skip) = (self.e.auto, self.e.skip);
                if let Some(t) = self.ui.ref_node(&c.data["checkAuto"]) {
                    self.set_toggle(t, auto);
                }
                if let Some(t) = self.ui.ref_node(&c.data["checkSkip"]) {
                    self.set_toggle(t, skip);
                }
            }
        }
        self.apply_gui_mods();
        // Choices.
        if in_game && self.e.wait == Wait::Choice {
            if self.pending != Pending::Choices(self.e.choices.len()) || self.choice_nodes.is_empty() {
                self.build_choices();
            }
        } else if !self.choice_nodes.is_empty() {
            self.clear_choices();
        }
        if let Some(sel) = self.ui.find_comp("AdvUguiSelectionManager") {
            self.ui.nodes[sel].active = in_game && !self.choice_nodes.is_empty() && !self.hide_ui && !self.backlog_open;
        }
    }

    fn apply_gui_mods(&mut self) {
        for (&n, &(a, size, pos)) in &self.gui_orig {
            self.ui.nodes[n].active = a;
            self.ui.nodes[n].rect.size = size;
            self.ui.nodes[n].rect.apos = pos;
            self.ui.nodes[n].screen_pos = None;
        }
        self.gui_orig.clear();
        if !self.in_game() {
            return;
        }
        let mods = self.e.gui.clone();
        let roots: Vec<NodeId> = ["UtageUguiMenuButtons", "UtageUguiMainGame"].iter().filter_map(|k| self.ui.find_comp(k)).collect();
        for (name, m) in mods {
            let mut targets = Vec::new();
            for &r in &roots {
                if let Some(n) = self.ui.find_in(r, &name) {
                    targets.push(n);
                }
            }
            if targets.is_empty() {
                if let Some(n) = self.ui.find(&name) {
                    targets.push(n);
                }
            }
            for n in targets {
                let node = &self.ui.nodes[n];
                self.gui_orig.entry(n).or_insert((node.active, node.rect.size, node.rect.apos));
                if let Some(a) = m.active {
                    self.ui.nodes[n].active = a;
                }
                if let Some(sz) = m.size {
                    self.ui.nodes[n].rect.size = sz;
                }
                if let Some(p) = m.pos {
                    // Positions are given from the screen centre.
                    self.ui.nodes[n].screen_pos = Some(p);
                }
            }
        }
    }

    fn prefab(&self, name: &str) -> Option<NodeId> {
        let sel = self.ui.find_comp("AdvUguiSelectionManager")?;
        let c = self.ui.comp(sel, "AdvUguiSelectionManager")?;
        let list: Vec<NodeId> = c.data["prefabList"].as_array()?.iter().filter_map(|p| self.ui.ref_node(p)).collect();
        if name.is_empty() {
            let lv = self.ui.comp(sel, "UguiListView").and_then(|l| self.ui.ref_node(&l.data["itemPrefab"]));
            return lv.or_else(|| list.first().copied());
        }
        list.into_iter().find(|&p| self.ui.nodes[p].name == name)
    }

    fn build_choices(&mut self) {
        self.clear_choices();
        let Some(sel) = self.ui.find_comp("AdvUguiSelectionManager") else { return };
        let content = self.ui.find_in(sel, "Content").unwrap_or(sel);
        let choices = self.e.choices.clone();
        for ch in &choices {
            let Some(p) = self.prefab(&ch.prefab) else { continue };
            let positioned = ch.x.is_some() || ch.y.is_some();
            let parent = if positioned { sel } else { content };
            let n = self.spawn(p, parent);
            if positioned {
                // Anchored position, with the prefab's own anchors.
                self.ui.nodes[n].rect.apos = [ch.x.unwrap_or(0.0), ch.y.unwrap_or(0.0)];
            }
            let text_node = self
                .ui
                .descendants_with(n, "TextMeshProUGUI")
                .first()
                .copied()
                .or_else(|| self.ui.descendants_with(n, "UguiNovelText").first().copied())
                .or_else(|| self.ui.descendants_with(n, "Text").first().copied());
            if let Some(t) = text_node {
                let plain = crate::text::plain(&crate::text::parse(&ch.text, &self.e.params));
                self.ui.set_text(t, &plain);
            }
            self.choice_nodes.push(n);
        }
        self.pending = Pending::Choices(choices.len());
    }

    fn clear_choices(&mut self) {
        for n in std::mem::take(&mut self.choice_nodes) {
            self.ui.remove(n);
        }
        self.pending = Pending::None;
    }

    fn set_toggle(&mut self, n: NodeId, on: bool) {
        let Some(i) = self.ui.nodes[n].comps.iter().position(|c| c.kind == "Toggle") else { return };
        let graphic = self.ui.nodes[n].comps[i].data["graphic"].clone();
        if let Some(obj) = self.ui.nodes[n].comps[i].data.as_object_mut() {
            obj.insert("m_IsOn".into(), Value::from(on as i64));
        }
        if let Some(g) = self.ui.ref_node(&graphic) {
            if g != n {
                self.ui.nodes[g].active = on;
            }
        }
    }

    fn toggle_on(&self, n: NodeId) -> bool {
        self.ui.comp(n, "Toggle").is_some_and(|c| c.data["m_IsOn"].as_i64() == Some(1))
    }

    fn set_slider(&mut self, n: NodeId, v: f32) {
        if let Some(i) = self.ui.nodes[n].comps.iter().position(|c| c.kind == "Slider") {
            let d = &mut self.ui.nodes[n].comps[i].data;
            let (lo, hi) = (fnum(&d["m_MinValue"]), fnum(&d["m_MaxValue"]).max(fnum(&d["m_MinValue"]) + 1e-6));
            let v = v.clamp(lo, hi);
            d["m_Value"] = Value::from(v as f64);
            let t = (v - lo) / (hi - lo);
            let fill = d["m_FillRect"].clone();
            let handle = d["m_HandleRect"].clone();
            if let Some(f) = self.ui.ref_node(&fill) {
                // A Filled image shows the value by its fill amount; others by their anchors.
                let filled = self.ui.nodes[f].comps.iter().position(|c| c.kind == "Image" && c.data["m_Type"].as_i64() == Some(3));
                match filled {
                    Some(i) => self.ui.nodes[f].comps[i].data["m_FillAmount"] = Value::from(t as f64),
                    None => {
                        self.ui.nodes[f].rect.amin = [0.0, 0.0];
                        self.ui.nodes[f].rect.amax = [t, 1.0];
                    }
                }
            }
            if let Some(h) = self.ui.ref_node(&handle) {
                self.ui.nodes[h].rect.amin[0] = t;
                self.ui.nodes[h].rect.amax[0] = t;
            }
        }
    }

    // ---- input ----

    const CLICKABLE: [&'static str; 6] = ["Button", "Toggle", "Slider", "Scrollbar", "TMP_InputField", "InputField"];

    pub fn press(&mut self, x: f32, y: f32) {
        self.drag = None;
        if let Some(n) = self.ui.hit(x, y, &["Slider"]) {
            if self.interactable(n) {
                self.drag = Some(Drag::Slider(n));
                self.slide(n, x);
                return;
            }
        }
        if let Some(n) = self.ui.hit(x, y, &["ScrollRect"]) {
            self.drag = Some(Drag::Scroll { node: n, last_y: y, moved: 0.0 });
        }
    }

    pub fn motion(&mut self, x: f32, y: f32) {
        match self.drag {
            Some(Drag::Slider(n)) => self.slide(n, x),
            Some(Drag::Scroll { node, last_y, moved }) => {
                let dy = y - last_y;
                self.scroll(node, dy);
                self.drag = Some(Drag::Scroll { node, last_y: y, moved: moved + dy.abs() });
            }
            None => {}
        }
    }

    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) {
        if let Some(n) = self.ui.hit(x, y, &["ScrollRect"]) {
            self.scroll(n, dy * 60.0);
        } else if self.in_game() && self.e.sys.mouse_wheel && !self.backlog_open && self.dialog.is_none() {
            if dy > 0.0 {
                self.open_backlog();
            } else if dy < 0.0 && self.view == "UtageUguiMainGame" && !self.hide_ui {
                self.e.tap();
            }
        }
    }

    fn scroll(&mut self, n: NodeId, dy: f32) {
        let content = self.ui.comp(n, "ScrollRect").and_then(|c| self.ui.ref_node(&c.data["m_Content"]));
        let Some(c) = content else { return };
        let view = self.ui.nodes[n].world;
        let ext = self.ui.content_extent(c);
        let max = (ext[1] - view.h).max(0.0);
        let cur = -self.ui.nodes[c].scroll[1];
        let next = (cur - dy).clamp(0.0, max);
        self.ui.nodes[c].scroll[1] = -next;
    }

    fn slide(&mut self, n: NodeId, x: f32) {
        let r = self.ui.nodes[n].world;
        let (lo, hi) = self.ui.comp(n, "Slider").map(|c| (fnum(&c.data["m_MinValue"]), fnum(&c.data["m_MaxValue"]))).unwrap_or((0.0, 1.0));
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let v = lo + (hi - lo) * t;
        self.set_slider(n, v);
        let calls = self.ui.comp(n, "Slider").map(|c| c.data["m_OnValueChanged"].clone()).unwrap_or_default();
        self.run_calls(&calls, n, Value::from(v as f64));
    }

    fn interactable(&self, n: NodeId) -> bool {
        self.ui.nodes[n].comps.iter().all(|c| c.data["m_Interactable"].as_i64() != Some(0))
    }

    /// A tap (press and release without dragging).
    pub fn click(&mut self, x: f32, y: f32) {
        if let Some(Drag::Scroll { moved, .. }) = self.drag {
            if moved > 12.0 {
                self.drag = None;
                return;
            }
        }
        let was_slider = matches!(self.drag, Some(Drag::Slider(_)));
        self.drag = None;
        if was_slider {
            return;
        }
        if self.hide_ui {
            self.hide_ui = false;
            return;
        }
        if self.view == "UtageUguiCgGalleryViewer" {
            self.next_cg();
            return;
        }
        if let Some(n) = self.ui.hit(x, y, &Self::CLICKABLE) {
            if self.interactable(n) {
                self.activate(n);
                return;
            }
        }
        if self.in_game() && !self.backlog_open && self.dialog.is_none() {
            self.e.tap();
        }
    }

    /// The Android back key / Escape.
    pub fn back(&mut self) {
        if let Some((d, n)) = self.dialog.take() {
            self.ui.nodes[n].active = false;
            let _ = d;
            return;
        }
        if self.backlog_open {
            self.close_backlog();
            return;
        }
        if self.hide_ui {
            self.hide_ui = false;
            return;
        }
        match self.view.as_str() {
            "UtageUguiTitle" => self.open_dialog(Dialog::ExitGame),
            "UtageUguiMainGame" => self.open_view("UtageUguiConfig"),
            "UtageUguiCgGalleryViewer" => self.open_view("UtageUguiGallery"),
            _ => self.back_view(),
        }
    }

    fn activate(&mut self, n: NodeId) {
        let comps = self.ui.nodes[n].comps.clone();
        // Choice buttons.
        if let Some(i) = self.choice_nodes.iter().position(|&c| c == n) {
            self.clear_choices();
            self.auto_save();
            self.e.choose(i);
            return;
        }
        for c in &comps {
            match c.kind.as_str() {
                "Button" => {
                    let calls = c.data["m_OnClick"].clone();
                    self.run_calls(&calls, n, Value::Null);
                    self.item_click(n);
                }
                "Toggle" => {
                    let on = if c.data["m_Group"].is_null() { !self.toggle_on(n) } else { true };
                    self.set_toggle(n, on);
                    if let Some(g) = self.ui.ref_comp(&c.data["m_Group"]) {
                        let gid = self.ui.nodes[g.0].comps[g.1].id.clone();
                        self.untoggle_group(&gid, n);
                    }
                    let calls = c.data["onValueChanged"].clone();
                    self.run_calls(&calls, n, Value::from(on));
                    self.toggle_index_changed(n);
                }
                _ => {}
            }
        }
    }

    fn untoggle_group(&mut self, gid: &str, keep: NodeId) {
        let others: Vec<NodeId> = (0..self.ui.nodes.len())
            .filter(|&i| {
                i != keep
                    && !self.ui.nodes[i].dead
                    && self.ui.comp(i, "Toggle").is_some_and(|c| self.ui.ref_comp(&c.data["m_Group"]).is_some_and(|g| self.ui.nodes[g.0].comps[g.1].id == gid))
            })
            .collect();
        for o in others {
            self.set_toggle(o, false);
        }
    }

    /// Toggles that belong to a UguiToggleGroupIndexed report their index.
    fn toggle_index_changed(&mut self, n: NodeId) {
        let groups: Vec<(NodeId, Value)> = (0..self.ui.nodes.len())
            .filter(|&i| !self.ui.nodes[i].dead)
            .filter_map(|i| self.ui.comp(i, "UguiToggleGroupIndexed").map(|c| (i, c.data.clone())))
            .collect();
        for (g, d) in groups {
            let toggles: Vec<NodeId> = d["toggles"].as_array().map(|a| a.iter().filter_map(|t| self.ui.ref_node(t)).collect()).unwrap_or_default();
            if let Some(idx) = toggles.iter().position(|&t| t == n) {
                for (i, &t) in toggles.iter().enumerate() {
                    self.set_toggle(t, i == idx);
                }
                let calls = d["OnValueChanged"].clone();
                self.run_calls(&calls, g, Value::from(idx as i64));
            }
        }
    }

    fn run_calls(&mut self, calls: &Value, from: NodeId, value: Value) {
        let list = calls["m_PersistentCalls"]["m_Calls"].as_array().cloned().unwrap_or_default();
        for call in list {
            let method = s(&call["m_MethodName"]);
            let target = self.ui.ref_comp(&call["m_Target"]);
            let kind = target.map(|(tn, ti)| self.ui.nodes[tn].comps[ti].kind.clone()).unwrap_or_default();
            let tnode = target.map(|t| t.0).or_else(|| self.ui.ref_node(&call["m_Target"]));
            let a = &call["m_Arguments"];
            // Mode 1 = no argument (dynamic), 5 = string, 3 = int, 6 = bool, 4 = float.
            let arg = match call["m_Mode"].as_i64().unwrap_or(0) {
                5 => Value::from(s(&a["m_StringArgument"])),
                3 => a["m_IntArgument"].clone(),
                4 => a["m_FloatArgument"].clone(),
                6 => Value::from(a["m_BoolArgument"].as_i64() == Some(1)),
                _ => value.clone(),
            };
            self.call(&kind, &method, arg, tnode.unwrap_or(from));
        }
    }

    /// One persistent call from the UI scene.
    pub fn call(&mut self, kind: &str, method: &str, arg: Value, node: NodeId) {
        let f = arg.as_f64().unwrap_or(0.0) as f32;
        let b = arg.as_bool().unwrap_or(f != 0.0);
        match (kind, method) {
            ("UtageUguiTitle", "OnTapStart") => {
                let l = self.start_label.clone();
                self.start_game(&l);
            }
            ("UtageUguiTitle", "OnTapStartLabel") => {
                let l = arg.as_str().unwrap_or("").to_string();
                self.start_game(&l);
            }
            (_, "OnTapLoad") if !self.in_game() => {
                self.save_mode = false;
                self.open_view("UtageUguiSaveLoad");
            }
            // In game: capture this frame for the thumbnail first.
            (_, "OnTapLoad") => {
                self.requests.push(Request::Thumb);
                self.pending_view = Some(("UtageUguiSaveLoad", false));
            }
            ("UtageUguiMainGame", "OnTapSave") => {
                self.requests.push(Request::Thumb);
                self.pending_view = Some(("UtageUguiSaveLoad", true));
            }
            (_, "OnTapConfig") => self.open_view("UtageUguiConfig"),
            (_, "OnTapGallery") => self.open_view("UtageUguiGallery"),
            ("UtageUguiMainGame", "OnTapQSave") => self.save_to(0),
            ("UtageUguiMainGame", "OnTapQLoad") => self.load_from(0),
            ("UtageUguiMenuButtons", "OnTapAuto") => {
                self.e.auto = b || !self.e.auto && arg.is_null();
                if self.e.auto {
                    self.e.skip = false;
                }
            }
            ("UtageUguiMenuButtons", "OnTapSkip") => {
                self.e.skip = b || !self.e.skip && arg.is_null();
                if self.e.skip {
                    self.e.auto = false;
                }
            }
            ("UtageUguiMenuButtons", "OnTapBackLog") => self.open_backlog(),
            (_, "OnTapCloseWindow") => self.hide_ui = true,
            ("AdvUguiManager", "OnPointerDown") => {
                if self.in_game() {
                    self.e.tap();
                }
            }
            ("UtageUguiConfig", m) => self.config_call(m, f, b),
            ("UtageUguiConfigTabPanels", "OnChangedTabIndex") => {
                let panels: Vec<NodeId> = self
                    .ui
                    .comp(node, "UtageUguiConfigTabPanels")
                    .and_then(|c| c.data["tabPanels"].as_array().cloned())
                    .map(|a| a.iter().filter_map(|p| self.ui.ref_node(p)).collect())
                    .unwrap_or_default();
                let idx = arg.as_i64().unwrap_or(0) as usize;
                for (i, p) in panels.into_iter().enumerate() {
                    self.ui.nodes[p].active = i == idx;
                }
            }
            ("UtageUguiGallery", "OnTabIndexChanged") => {
                self.gallery_tab = arg.as_i64().unwrap_or(0) as usize;
                self.refresh_gallery();
            }
            ("UtageUguiGallery", "OnTapBack") | ("UtageUguiSaveLoad", "OnTapBack") | ("0", "OnTapBack") => self.back_view(),
            (_, "OnTapBack") | (_, "Back") => {
                if self.backlog_open {
                    self.close_backlog();
                } else {
                    self.back_view();
                }
            }
            ("LanguageSwitch", "OnClickChangeLanguage") | ("SystemUiDebugMenuTMP", "OnClickChangeLanguage") => {
                let cur = self.lang_name().to_string();
                let i = self.lang_order.iter().position(|l| *l == cur).unwrap_or(0);
                let next = self.lang_order[(i + 1) % self.lang_order.len()].clone();
                self.set_language(&next);
            }
            ("LangCheck", "ChangeToggle") | ("?", "ChangeToggle") => {
                let name = self.ui.nodes[node].name.clone();
                if let Some(l) = name.strip_prefix("Toggle_") {
                    if let Some(i) = LANGS.iter().position(|x| x.eq_ignore_ascii_case(&l.replace('-', ""))) {
                        self.set_language(LANGS[i]);
                    }
                }
            }
            ("CaptureScreen", "Capture") => self.requests.push(Request::Screenshot),
            ("Media", "OpenMedia") => {}
            ("PlayerPrefsDelete", "OnClick") => {
                self.e.sys = Default::default();
                self.apply_language();
            }
            ("SystemUi", "OnOpenDialogExitGame") => self.open_dialog(Dialog::ExitGame),
            (k, "OnClickButton1Sub") if k.starts_with("SystemUiDialog") => self.dialog_answer(true),
            (k, "OnClickButton2Sub") if k.starts_with("SystemUiDialog") => self.dialog_answer(false),
            (k, "OnClickButton3Sub") if k.starts_with("SystemUiDialog") => self.dialog_answer(false),
            _ => {}
        }
    }

    // ---- dialogs ----

    fn open_dialog(&mut self, d: Dialog) {
        let (name, title) = match d {
            Dialog::ExitGame => ("DialogGameExit", self.tr("QuitGame").unwrap_or_else(|| "Quit the game?".into())),
            Dialog::BackToTitle => ("Dialog2Button", self.tr("BackTitle").unwrap_or_else(|| "Back to the title?".into())),
            Dialog::Overwrite(_) => ("Dialog2Button", self.tr("Overwrite").unwrap_or_else(|| "Overwrite this save?".into())),
            Dialog::LoadSlot(_) => ("Dialog2Button", self.tr("LoadConfirm").unwrap_or_else(|| "Load this save?".into())),
        };
        let Some(n) = self.ui.find(name) else {
            // No dialog in the scene: act as if confirmed.
            self.dialog = Some((d, 0));
            self.dialog_answer(true);
            return;
        };
        self.ui.nodes[n].active = true;
        let comp = self.ui.nodes[n].comps.iter().find(|c| c.kind.starts_with("SystemUiDialog")).cloned();
        if let Some(c) = comp {
            if let Some(t) = self.ui.ref_node(&c.data["titleTextTmp"]).or_else(|| self.ui.ref_node(&c.data["titleText"])) {
                self.ui.set_text(t, &title);
            }
            let yes = self.tr("Yes").unwrap_or_else(|| "Yes".into());
            let no = self.tr("No").unwrap_or_else(|| "No".into());
            if let Some(t) = self.ui.ref_node(&c.data["button1TextTmp"]) {
                self.ui.set_text(t, &yes);
            }
            if let Some(t) = self.ui.ref_node(&c.data["button2TextTmp"]) {
                self.ui.set_text(t, &no);
            }
        }
        self.dialog = Some((d, n));
    }

    fn dialog_answer(&mut self, yes: bool) {
        let Some((d, n)) = self.dialog.take() else { return };
        if n != 0 || self.ui.nodes.get(n).is_some_and(|x| x.name.starts_with("Dialog")) {
            self.ui.nodes[n].active = false;
        }
        if !yes {
            return;
        }
        match d {
            Dialog::ExitGame => self.requests.push(Request::Quit),
            Dialog::BackToTitle => self.to_title(),
            Dialog::Overwrite(i) => self.save_to(i),
            Dialog::LoadSlot(i) => self.load_from(i),
        }
    }

    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    // ---- config ----

    fn config_call(&mut self, m: &str, f: f32, b: bool) {
        let sy = &mut self.e.sys;
        match m {
            "set_SoundMasterVolume" => sy.master = f,
            "set_BgmVolume" => sy.bgm = f,
            "set_SeVolume" => sy.se = f,
            "set_AmbienceVolume" => sy.ambience = f,
            "set_VoiceVolume" => sy.voice = f,
            "set_MessageSpeed" => sy.msg_speed = f,
            "set_AutoBrPageSpeed" => sy.auto_speed = f,
            "set_MessageWindowTransparency" => sy.window_alpha = f,
            "set_IsSkipUnread" => sy.skip_unread = b,
            "set_IsStopSkipInSelection" => sy.stop_skip_choice = b,
            "set_IsFullScreen" => {
                sy.fullscreen = b;
                self.requests.push(Request::Fullscreen(b));
            }
            "set_IsMouseWheel" => sy.mouse_wheel = b,
            "OnTapBackTitle" => {
                if self.e.running() {
                    self.open_dialog(Dialog::BackToTitle);
                } else {
                    self.open_view("UtageUguiTitle");
                }
                return;
            }
            "OnTapInitDefaultAll" => {
                let keep = (sy.read.clone(), sy.cg.clone(), sy.scenes.clone(), sy.params.clone(), sy.lang.clone());
                *sy = Default::default();
                (sy.read, sy.cg, sy.scenes, sy.params, sy.lang) = keep;
                self.refresh_config();
            }
            "OnTapBack" | "Back" => {
                self.requests.push(Request::SaveSystem);
                self.back_view();
                return;
            }
            _ => return,
        }
        self.requests.push(Request::SaveSystem);
    }

    fn refresh_config(&mut self) {
        let Some(n) = self.views.get("UtageUguiConfig").copied() else { return };
        let Some(c) = self.ui.comp(n, "UtageUguiConfig").cloned() else { return };
        let sy = self.e.sys.clone();
        let sliders = [
            ("sliderMessageSpeed", sy.msg_speed),
            ("sliderAutoBrPageSpeed", sy.auto_speed),
            ("sliderMessageWindowTransparency", sy.window_alpha),
            ("sliderSoundMasterVolume", sy.master),
            ("sliderBgmVolume", sy.bgm),
            ("sliderSeVolume", sy.se),
            ("sliderAmbienceVolume", sy.ambience),
            ("sliderVoiceVolume", sy.voice),
        ];
        for (k, v) in sliders {
            if let Some(s) = self.ui.ref_node(&c.data[k]) {
                self.set_slider(s, v);
            }
        }
        for (k, v) in [("checkSkipUnread", sy.skip_unread), ("checkStopSkipInSelection", sy.stop_skip_choice)] {
            if let Some(t) = self.ui.ref_node(&c.data[k]) {
                self.set_toggle(t, v);
            }
        }
        // Desktop-only options.
        for (k, t, v) in [("checkFullscreenRoot", "checkFullscreen", sy.fullscreen), ("checkMouseWheelRoot", "checkMouseWheel", sy.mouse_wheel)] {
            if let Some(r) = self.ui.ref_node(&c.data[k]) {
                self.ui.nodes[r].active = self.desktop;
            }
            if let Some(t) = self.ui.ref_node(&c.data[t]) {
                self.set_toggle(t, v);
            }
        }
        // Language toggles reflect the current language.
        self.apply_language();
        // Open on the first tab.
        let groups = self.ui.descendants_with(n, "UguiToggleGroupIndexed");
        for g in groups {
            let first = self.ui.comp(g, "UguiToggleGroupIndexed").and_then(|c| c.data["toggles"].as_array().and_then(|a| a.first().cloned()));
            if let Some(t) = first.and_then(|t| self.ui.ref_node(&t)) {
                self.toggle_index_changed(t);
            }
        }
    }

    // ---- backlog ----

    fn open_backlog(&mut self) {
        let Some(bl) = self.backlog_root() else { return };
        if self.e.backlog.is_empty() {
            return;
        }
        self.backlog_open = true;
        self.ui.nodes[bl].active = true;
        let Some(tpl) = self.ui.descendants_with(bl, "AdvUguiBacklogTMP").first().copied() else { return };
        let Some(content) = self.ui.nodes[tpl].parent else { return };
        // Remove earlier copies (keep the template).
        let old: Vec<NodeId> = self.ui.nodes[content].children.iter().copied().filter(|&c| c != tpl).collect();
        for o in old {
            self.ui.remove(o);
        }
        self.ui.nodes[tpl].active = false;
        // Newest first: the list's align group stacks from the bottom
        // (direction 1), so the newest entry ends up at the bottom.
        let logs: Vec<(String, String)> = self.e.backlog.iter().rev().map(|l| (l.name.clone(), l.text.clone())).collect();
        for (name, text) in logs {
            let n = self.spawn(tpl, content);
            let c = self.ui.comp(n, "AdvUguiBacklogTMP").cloned();
            if let Some(c) = c {
                if let Some(t) = self.ui.ref_node(&c.data["textMeshProLogText"]) {
                    self.ui.set_text(t, &text);
                }
                if let Some(r) = self.ui.ref_node(&c.data["characterNameRoot"]) {
                    self.ui.nodes[r].active = !name.is_empty();
                }
                if let Some(t) = self.ui.ref_node(&c.data["textMeshProCharacterName"]) {
                    self.ui.set_text(t, &name);
                }
                if let Some(s) = self.ui.ref_node(&c.data["soundIcon"]) {
                    self.ui.nodes[s].active = false;
                }
            }
        }
        // Newest at the bottom: scroll to the end after layout.
        self.ui.layout();
        let view = self.ui.nodes[content].parent.map(|p| self.ui.nodes[p].world.h).unwrap_or(0.0);
        let ext = self.ui.content_extent(content);
        self.ui.nodes[content].scroll[1] = -(ext[1] - view).max(0.0);
    }

    fn close_backlog(&mut self) {
        self.backlog_open = false;
        if let Some(bl) = self.backlog_root() {
            self.ui.nodes[bl].active = false;
        }
    }

    // ---- save / load ----

    fn save_to(&mut self, slot: usize) {
        if let Some(mut s) = self.e.save_state() {
            s.date = String::new();
            match &self.thumb {
                Some(t) => {
                    self.thumb_gen += 1;
                    self.thumbs.insert(slot, (self.thumb_gen, t.clone()));
                }
                None => {
                    self.thumbs.remove(&slot);
                }
            }
            self.slots.insert(slot, s);
            self.requests.push(Request::SaveSlot(slot));
            if self.view == "UtageUguiSaveLoad" {
                self.refresh_saveload();
            }
        }
    }

    fn load_from(&mut self, slot: usize) {
        if let Some(s) = self.slots.get(&slot).cloned() {
            self.reset_game_ui();
            self.e.restore(&s);
            self.open_view("UtageUguiMainGame");
            self.prev_view.clear();
        }
    }

    fn refresh_saveload(&mut self) {
        let Some(v) = self.views.get("UtageUguiSaveLoad").copied() else { return };
        let Some(c) = self.ui.comp(v, "UtageUguiSaveLoad").cloned() else { return };
        if let Some(r) = self.ui.ref_node(&c.data["saveRoot"]) {
            self.ui.nodes[r].active = self.save_mode;
        }
        if let Some(r) = self.ui.ref_node(&c.data["loadRoot"]) {
            self.ui.nodes[r].active = !self.save_mode;
        }
        let Some(gp) = self.ui.ref_node(&c.data["gridPage"]) else { return };
        let Some(g) = self.ui.comp(gp, "UguiGridPage").cloned() else { return };
        let Some(grid) = self.ui.ref_node(&g.data["grid"]) else { return };
        let Some(item) = self.ui.ref_node(&g.data["itemPrefab"]) else { return };
        self.ui.clear_children(grid);
        let per = self.slots_per_page();
        // Slot 0 is the auto save, shown first on page 1.
        let first = self.save_page * per;
        for slot in first..first + per {
            let n = self.spawn(item, grid);
            self.ui.nodes[n].name = format!("slot:{slot}");
            let ic = self.ui.comp(n, "UtageUguiSaveLoadItemTMP").cloned();
            if let Some(ic) = ic {
                let snap = self.slots.get(&slot).cloned();
                if let Some(t) = self.ui.ref_node(&ic.data["noTmp"]) {
                    let label = if slot == 0 { s(&ic.data["formatNoAuto"]) } else { s(&ic.data["formatNo"]).replace("{0}", &slot.to_string()) };
                    self.ui.set_text(t, &label);
                }
                if let Some(t) = self.ui.ref_node(&ic.data["textTmp"]) {
                    let txt = snap.as_ref().map(|s| s.text.clone()).unwrap_or_else(|| s(&ic.data["textEmpty"]));
                    self.ui.set_text(t, &txt);
                }
                if let Some(t) = self.ui.ref_node(&ic.data["dateTmp"]) {
                    let d = snap.as_ref().map(|s| s.date.clone()).unwrap_or_default();
                    self.ui.set_text(t, &d);
                }
                if let Some(t) = self.ui.ref_node(&ic.data["captureImage"]) {
                    // The captured frame; older saves fall back to their background.
                    let bg = match self.thumbs.get(&slot) {
                        Some((g, _)) if snap.is_some() => Some(format!("thumb:{slot}:{g}")),
                        _ => snap.as_ref().and_then(|s| s.layers.get(&self.e.bg_layer).and_then(|l| l.cur.as_ref().map(|c| c.pic.key.clone()))),
                    };
                    // Empty slots keep the prefab's (black) placeholder texture.
                    self.ui.nodes[t].image = bg;
                }
            }
        }
        // Page buttons.
        if let (Some(row), Some(btn)) = (self.ui.ref_node(&g.data["pageCarouselAlignGroup"]), self.ui.ref_node(&g.data["pageCarouselPrefab"])) {
            self.ui.clear_children(row);
            for p in 0..PAGES {
                let b = self.spawn(btn, row);
                self.ui.nodes[b].name = format!("page:{p}");
                for t in self.ui.descendants_with(b, "TextMeshProUGUI") {
                    self.ui.set_text(t, &format!("{}", p + 1));
                }
                self.set_toggle(b, p == self.save_page);
            }
        }
    }

    /// Clicks on generated items (save slots, page buttons, gallery items).
    fn item_click(&mut self, n: NodeId) {
        let mut cur = Some(n);
        while let Some(c) = cur {
            let name = self.ui.nodes[c].name.clone();
            if let Some(i) = name.strip_prefix("slot:").and_then(|x| x.parse::<usize>().ok()) {
                if self.save_mode && i == 0 {
                    // The auto save slot is written by the game, not the player.
                } else if self.save_mode {
                    if self.slots.contains_key(&i) {
                        self.open_dialog(Dialog::Overwrite(i));
                    } else {
                        self.save_to(i);
                    }
                } else if self.slots.contains_key(&i) {
                    if self.e.running() {
                        self.open_dialog(Dialog::LoadSlot(i));
                    } else {
                        self.load_from(i);
                    }
                }
                return;
            }
            if let Some(p) = name.strip_prefix("page:").and_then(|x| x.parse::<usize>().ok()) {
                self.save_page = p;
                self.refresh_saveload();
                return;
            }
            if let Some(label) = name.strip_prefix("cg:") {
                self.open_cg(label);
                return;
            }
            if let Some(label) = name.strip_prefix("scene:") {
                let l = label.to_string();
                self.start_game(&l);
                self.e.replay = true;
                self.e.params.insert("scene_gallery".into(), crate::expr::Val::Bool(true));
                return;
            }
            if let Some(file) = name.strip_prefix("sound:") {
                self.e.audio.push(crate::AudioCmd::Play { ch: "bgm".into(), file: file.to_string(), volume: 1.0, looped: true, fade_in: 0.0 });
                return;
            }
            cur = self.ui.nodes[c].parent;
        }
    }

    // ---- gallery ----

    fn refresh_gallery(&mut self) {
        let Some(g) = self.views.get("UtageUguiGallery").copied() else { return };
        let Some(c) = self.ui.comp(g, "UtageUguiGallery").cloned() else { return };
        let views: Vec<NodeId> = c.data["views"].as_array().map(|a| a.iter().filter_map(|v| self.ui.ref_node(v)).collect()).unwrap_or_default();
        for (i, &v) in views.iter().enumerate() {
            self.ui.nodes[v].active = i == self.gallery_tab;
        }
        let Some(&v) = views.get(self.gallery_tab) else { return };
        if self.ui.has(v, "UtageUguiCgGallery") {
            self.fill_cg(v);
        } else if self.ui.has(v, "UtageUguiSceneGallery") {
            self.fill_scenes(v);
        } else if self.ui.has(v, "UtageUguiSoundRoom") {
            self.fill_sounds(v);
        }
        // Tab toggles.
        if let Some(tabs) = self.ui.find_in(g, "TabButtons") {
            let toggles: Vec<NodeId> = self
                .ui
                .comp(tabs, "UguiToggleGroupIndexed")
                .and_then(|c| c.data["toggles"].as_array().cloned())
                .map(|a| a.iter().filter_map(|t| self.ui.ref_node(t)).collect())
                .unwrap_or_default();
            for (i, t) in toggles.into_iter().enumerate() {
                self.set_toggle(t, i == self.gallery_tab);
            }
        }
    }

    fn category_items(&mut self, panel: NodeId) -> Option<(NodeId, NodeId)> {
        let c = self.ui.comp(panel, "UguiCategoryPanel")?.clone();
        // One category: hide the category tabs.
        if let Some(rc) = self.ui.ref_node(&c.data["rootCategory"]) {
            self.ui.clear_children(rc);
        }
        let root = self.ui.ref_node(&c.data["rootItems"])?;
        let prefab = self.ui.ref_node(&c.data["gridItemPrefab"])?;
        self.ui.clear_children(root);
        Some((root, prefab))
    }

    fn thumb(&self, file: &str) -> Option<String> {
        if file.is_empty() {
            return None;
        }
        self.e.find(file, &["texture/thumbnail/", "texture/"])
    }

    fn fill_cg(&mut self, v: NodeId) {
        let Some((root, prefab)) = self.category_items(v) else { return };
        let unknown = self.ui.nodes[prefab].comps.iter().find_map(|c| if c.kind == "RawImage" { c.data["m_Texture"]["image"].as_str().map(|s| format!("ui/{s}.png")) } else { None });
        // CG entries: Event textures, grouped by thumbnail.
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for label in self.e.scen.texture_order.clone() {
            let d = &self.e.scen.textures[&label];
            if !d.kind.eq_ignore_ascii_case("Event") {
                continue;
            }
            let key = if d.thumbnail.is_empty() { label.clone() } else { d.thumbnail.clone() };
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(label),
                None => groups.push((key, vec![label])),
            }
        }
        for (thumb, labels) in groups {
            let open = labels.iter().filter(|l| self.e.sys.cg.contains(*l)).count();
            let n = self.spawn(prefab, root);
            let first = labels.iter().find(|l| self.e.sys.cg.contains(*l)).cloned().unwrap_or_default();
            self.ui.nodes[n].name = if open > 0 { format!("cg:{first}") } else { "cg-locked".into() };
            let comp = self.ui.comp(n, "UtageUguiCgGalleryItemTMP").cloned();
            if let Some(c) = comp {
                if let Some(t) = self.ui.ref_node(&c.data["texture"]) {
                    let img = if open > 0 { self.thumb(&thumb) } else { unknown.clone() };
                    self.ui.nodes[t].image = img;
                }
                if let Some(t) = self.ui.ref_node(&c.data["countTmp"]) {
                    self.ui.set_text(t, &format!("{open}/{}", labels.len()));
                }
            }
        }
    }

    fn open_cg(&mut self, first: &str) {
        let Some(d) = self.e.scen.textures.get(first).cloned() else { return };
        let group: Vec<String> = self
            .e
            .scen
            .texture_order
            .iter()
            .filter(|l| self.e.scen.textures[*l].thumbnail == d.thumbnail && self.e.sys.cg.contains(*l))
            .cloned()
            .collect();
        self.cg_view = group.iter().filter_map(|l| {
            let t = &self.e.scen.textures[l];
            self.e.find(&t.file, &["texture/event/", "texture/"])
        }).collect();
        self.cg_index = 0;
        self.open_view("UtageUguiCgGalleryViewer");
        self.show_cg();
    }

    fn show_cg(&mut self) {
        let Some(v) = self.views.get("UtageUguiCgGalleryViewer").copied() else { return };
        let Some(c) = self.ui.comp(v, "UtageUguiCgGalleryViewer").cloned() else { return };
        if let Some(t) = self.ui.ref_node(&c.data["texture"]) {
            self.ui.nodes[t].image = self.cg_view.get(self.cg_index).cloned();
        }
    }

    fn next_cg(&mut self) {
        self.cg_index += 1;
        if self.cg_index >= self.cg_view.len() {
            self.open_view("UtageUguiGallery");
        } else {
            self.show_cg();
        }
    }

    fn fill_scenes(&mut self, v: NodeId) {
        let Some((root, prefab)) = self.category_items(v) else { return };
        let unknown = self.ui.nodes.iter().find_map(|n| {
            n.comps.iter().find_map(|c| c.data["m_Texture"]["image"].as_str().filter(|s| s.starts_with("ui_unknown_scene")).map(|s| format!("ui/{s}.png")))
        });
        for sc in self.e.scen.scenes.clone() {
            let open = self.e.sys.scenes.contains(&sc.label);
            let n = self.spawn(prefab, root);
            self.ui.nodes[n].name = if open { format!("scene:{}", sc.label) } else { "scene-locked".into() };
            let comp = self.ui.comp(n, "UtageUguiSceneGalleryItemTMP").cloned();
            if let Some(c) = comp {
                if let Some(t) = self.ui.ref_node(&c.data["texture"]) {
                    let img = if open { self.thumb(&sc.thumbnail) } else { unknown.clone() };
                    self.ui.nodes[t].image = img;
                }
                if let Some(t) = self.ui.ref_node(&c.data["titleTmp"]) {
                    let title = sc.title.get(self.e.lang).filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| sc.title[0].clone());
                    self.ui.set_text(t, if open { &title } else { "？？？" });
                }
            }
        }
    }

    fn fill_sounds(&mut self, v: NodeId) {
        let Some(c) = self.ui.comp(v, "UtageUguiSoundRoom").cloned() else { return };
        let Some(root) = self.ui.ref_node(&c.data["rootItems"]) else { return };
        let Some(prefab) = self.ui.ref_node(&c.data["itemPrefab"]) else { return };
        self.ui.clear_children(root);
        for label in self.e.scen.sound_order.clone() {
            let d = self.e.scen.sounds[&label].clone();
            if !d.kind.eq_ignore_ascii_case("Bgm") || d.title.is_empty() {
                continue;
            }
            let Some(file) = self.e.find(&d.file, &["sound/bgm/", "sound/"]) else { continue };
            let n = self.spawn(prefab, root);
            self.ui.nodes[n].name = format!("sound:{file}");
            let comp = self.ui.comp(n, "UtageUguiSoundRoomItem").cloned();
            if let Some(c) = comp {
                if let Some(t) = self.ui.ref_node(&c.data["titleTmp"]).or_else(|| self.ui.ref_node(&c.data["title"])) {
                    self.ui.set_text(t, &d.title);
                }
            }
        }
    }

    // ---- persistence (JSON blobs the frontend stores) ----

    pub fn system_json(&self) -> String {
        serde_json::to_string(&self.e.sys).unwrap_or_default()
    }

    pub fn load_system_json(&mut self, s: &str) {
        if let Ok(sys) = serde_json::from_str(s) {
            self.e.sys = sys;
            let l = self.e.sys.lang.clone();
            self.e.set_language(&l);
            self.e.reset_params();
            self.apply_language();
        }
    }

    pub fn slot_json(&self, i: usize) -> Option<String> {
        self.slots.get(&i).and_then(|s| serde_json::to_string(s).ok())
    }

    pub fn load_slot_json(&mut self, i: usize, s: &str) {
        if let Ok(snap) = serde_json::from_str(s) {
            self.slots.insert(i, snap);
        }
    }

    /// Set the date shown for a slot (the frontend knows the clock).
    pub fn set_slot_date(&mut self, i: usize, date: &str) {
        if let Some(s) = self.slots.get_mut(&i) {
            s.date = date.to_string();
        }
        if self.view == "UtageUguiSaveLoad" {
            self.refresh_saveload();
        }
    }

    /// A slot thumbnail read back from disk.
    pub fn load_thumb(&mut self, i: usize, png: Vec<u8>) {
        self.thumb_gen += 1;
        self.thumbs.insert(i, (self.thumb_gen, png));
    }
}
