// SPDX-License-Identifier: GPL-3.0-or-later
//! The scenario sheets and setting tables of a packed game (scenario.json).

use serde_json::Value;
use std::collections::HashMap;

/// Text columns, in the order the player indexes them. The Japanese text of
/// a scenario row is in its "Text" column.
pub const LANGS: [&str; 8] = [
    "Japanese",
    "English",
    "Spanish",
    "Swedish",
    "ChineseTraditional",
    "ChineseSimplified",
    "Korean",
    "Thai",
];

pub fn lang_index(name: &str) -> Option<usize> {
    LANGS.iter().position(|l| l.eq_ignore_ascii_case(name))
}

/// One scenario row.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub sheet: String,
    pub line: u32,
    pub cmd: String,
    pub args: [String; 6],
    pub wait: String,
    pub page: String,
    /// Text per language (LANGS order); empty when the sheet has no column.
    pub text: Vec<String>,
}

impl Row {
    pub fn arg(&self, i: usize) -> &str {
        crate::audit::note(|| format!("arg {}.{}", crate::audit::cmd_key(&self.cmd), i));
        self.args[i - 1].trim()
    }
    pub fn argf(&self, i: usize) -> Option<f32> {
        self.arg(i).parse().ok()
    }
    pub fn has_text(&self) -> bool {
        self.text.iter().any(|t| !t.is_empty())
    }
    /// The text in a language, falling back to Japanese, then English.
    pub fn text_in(&self, lang: usize) -> &str {
        for i in [lang, 0, 1] {
            if let Some(t) = self.text.get(i) {
                if !t.is_empty() {
                    return t;
                }
            }
        }
        ""
    }
}

#[derive(Debug, Clone, Default)]
pub struct CharPattern {
    pub name_text: String,
    pub file: String,
    pub sub: String,
    pub file_type: String,
    pub icon_file: String,
    pub icon_sub: String,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Default)]
pub struct TextureDef {
    pub kind: String,
    pub file: String,
    pub file_type: String,
    pub sub: String,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub thumbnail: String,
    pub cg_category: String,
}

#[derive(Debug, Clone, Default)]
pub struct SoundDef {
    pub kind: String,
    pub title: String,
    pub file: String,
    pub volume: f32,
    pub intro: f32,
}

#[derive(Debug, Clone, Default)]
pub struct LayerDef {
    pub name: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub order: i32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub align: String,
}

#[derive(Debug, Clone)]
pub struct ParamDef {
    pub name: String,
    pub kind: String,
    pub value: String,
    pub scope: String,
}

#[derive(Debug, Clone, Default)]
pub struct GalleryScene {
    pub label: String,
    pub title: Vec<String>,
    pub thumbnail: String,
}

#[derive(Default)]
pub struct Scenario {
    pub rows: Vec<Row>,
    pub labels: HashMap<String, usize>,
    /// Character name -> pattern -> definition. The pattern "" is the first one.
    pub chars: HashMap<String, HashMap<String, CharPattern>>,
    pub char_first: HashMap<String, String>,
    pub textures: HashMap<String, TextureDef>,
    pub texture_order: Vec<String>,
    pub sounds: HashMap<String, SoundDef>,
    pub sound_order: Vec<String>,
    pub layers: Vec<LayerDef>,
    pub params: Vec<ParamDef>,
    pub localize: HashMap<String, Vec<String>>,
    pub scenes: Vec<GalleryScene>,
}

struct Sheet<'a> {
    header: Vec<&'a str>,
    rows: Vec<(u32, bool, Vec<&'a str>)>,
}

impl<'a> Sheet<'a> {
    fn new(v: &'a Value) -> Sheet<'a> {
        let header = v["header"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("")).collect()).unwrap_or_default();
        let rows = v["rows"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|r| {
                        let cells = r[2].as_array().map(|c| c.iter().map(|x| x.as_str().unwrap_or("")).collect()).unwrap_or_default();
                        (r[0].as_u64().unwrap_or(0) as u32, r[1].as_i64().unwrap_or(0) != 0, cells)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Sheet { header, rows }
    }
    fn col(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|h| *h == name)
    }
    fn get<'b>(&self, cells: &'b [&'a str], name: &str) -> &'a str {
        match self.col(name) {
            Some(i) if i < cells.len() => cells[i],
            _ => "",
        }
    }
}

fn num(s: &str, def: f32) -> f32 {
    s.trim().parse().unwrap_or(def)
}

/// Strip a file name to the key the pack uses: no extension, lower case.
pub fn file_key(name: &str) -> String {
    let n = name.trim();
    let n = match n.rfind('.') {
        Some(i) if i > 0 && n.len() - i <= 6 => &n[..i],
        _ => n,
    };
    n.to_lowercase()
}

impl Scenario {
    pub fn load(json: &Value) -> Scenario {
        let mut s = Scenario::default();
        let sheets = match json["sheets"].as_object() {
            Some(m) => m,
            None => return s,
        };
        for (name, v) in sheets {
            let sh = Sheet::new(v);
            match name.as_str() {
                "Character" => s.load_chars(&sh),
                "Texture" => s.load_textures(&sh),
                "Sound" => s.load_sounds(&sh),
                "Layer" => s.load_layers(&sh),
                "Param" => s.load_params(&sh),
                "Localize" => s.load_localize(&sh),
                "SceneGallery" => s.load_scenes(&sh),
                _ if sh.col("Command").is_some() => {}
                _ => {}
            }
        }
        // Scenario sheets keep their order in the pack (book order).
        for (name, v) in sheets {
            let sh = Sheet::new(v);
            if sh.col("Command").is_some() {
                s.load_scenario(name, &sh);
            }
        }
        s
    }

    fn load_scenario(&mut self, name: &str, sh: &Sheet) {
        // A sheet name is a label of its own.
        self.labels.entry(format!("*{name}")).or_insert(self.rows.len());
        let text_cols: Vec<Option<usize>> =
            LANGS.iter().map(|l| if *l == "Japanese" { sh.col("Text") } else { sh.col(l) }).collect();
        for (line, comment, cells) in &sh.rows {
            if *comment {
                continue;
            }
            let cmd = sh.get(cells, "Command").trim();
            if cmd.starts_with("//") {
                continue;
            }
            let mut row = Row { sheet: name.to_string(), line: *line, cmd: cmd.to_string(), ..Default::default() };
            for i in 0..6 {
                row.args[i] = sh.get(cells, &format!("Arg{}", i + 1)).to_string();
            }
            row.wait = sh.get(cells, "WaitType").trim().to_string();
            row.page = sh.get(cells, "PageCtrl").trim().to_string();
            row.text = text_cols.iter().map(|c| c.and_then(|i| cells.get(i)).map(|t| t.to_string()).unwrap_or_default()).collect();
            if row.cmd.is_empty() && row.args.iter().all(|a| a.is_empty()) && !row.has_text() && row.page.is_empty() {
                continue;
            }
            if let Some(label) = cmd.strip_prefix('*') {
                self.labels.entry(format!("*{label}")).or_insert(self.rows.len());
            }
            self.rows.push(row);
        }
        self.rows.push(Row { sheet: name.to_string(), cmd: "EndScenario".into(), ..Default::default() });
    }

    fn load_chars(&mut self, sh: &Sheet) {
        let mut cur = String::new();
        for (_, comment, c) in &sh.rows {
            if *comment {
                continue;
            }
            let name = sh.get(c, "CharacterName").trim();
            if !name.is_empty() {
                cur = name.to_string();
            }
            if cur.is_empty() {
                continue;
            }
            let pat = sh.get(c, "Pattern").trim().to_string();
            let mut name_text = sh.get(c, "NameText").to_string();
            let map = self.chars.entry(cur.clone()).or_default();
            if name_text.is_empty() {
                name_text = map.values().next().map(|p| p.name_text.clone()).unwrap_or_default();
            }
            let def = CharPattern {
                name_text,
                file: sh.get(c, "FileName").trim().to_string(),
                sub: sh.get(c, "SubFileName").trim().to_string(),
                file_type: sh.get(c, "FileType").trim().to_string(),
                icon_file: sh.get(c, "Icon").trim().to_string(),
                icon_sub: sh.get(c, "IconSubFileName").trim().to_string(),
                x: num(sh.get(c, "X"), 0.0),
                y: num(sh.get(c, "Y"), 0.0),
                scale: num(sh.get(c, "Scale"), 1.0),
            };
            self.char_first.entry(cur.clone()).or_insert_with(|| pat.clone());
            map.insert(pat, def);
        }
    }

    fn load_textures(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let label = sh.get(c, "Label").trim();
            if *comment || label.is_empty() {
                continue;
            }
            self.texture_order.push(label.to_string());
            self.textures.insert(
                label.to_string(),
                TextureDef {
                    kind: sh.get(c, "Type").trim().to_string(),
                    file: sh.get(c, "FileName").trim().to_string(),
                    file_type: sh.get(c, "FileType").trim().to_string(),
                    sub: sh.get(c, "SubFileName").trim().to_string(),
                    x: num(sh.get(c, "X"), 0.0),
                    y: num(sh.get(c, "Y"), 0.0),
                    scale: num(sh.get(c, "Scale"), 1.0),
                    thumbnail: sh.get(c, "Thumbnail").trim().to_string(),
                    cg_category: sh.get(c, "CgCategolly").trim().to_string(),
                },
            );
        }
    }

    fn load_sounds(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let label = sh.get(c, "Label").trim();
            if *comment || label.is_empty() {
                continue;
            }
            self.sound_order.push(label.to_string());
            self.sounds.insert(
                label.to_string(),
                SoundDef {
                    kind: sh.get(c, "Type").trim().to_string(),
                    title: sh.get(c, "Title").trim().to_string(),
                    file: sh.get(c, "FileName").trim().to_string(),
                    volume: num(sh.get(c, "Volume"), 1.0),
                    intro: num(sh.get(c, "IntroTime"), 0.0),
                },
            );
        }
    }

    fn load_layers(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let name = sh.get(c, "LayerName").trim();
            if *comment || name.is_empty() {
                continue;
            }
            self.layers.push(LayerDef {
                name: name.to_string(),
                kind: sh.get(c, "Type").trim().to_string(),
                x: num(sh.get(c, "X"), 0.0),
                y: num(sh.get(c, "Y"), 0.0),
                order: num(sh.get(c, "Order"), 0.0) as i32,
                scale_x: num(sh.get(c, "ScaleX"), 1.0),
                scale_y: num(sh.get(c, "ScaleY"), 1.0),
                align: sh.get(c, "Align").trim().to_string(),
            });
        }
    }

    fn load_params(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let name = sh.get(c, "Label").trim();
            if *comment || name.is_empty() {
                continue;
            }
            self.params.push(ParamDef {
                name: name.to_string(),
                kind: sh.get(c, "Type").trim().to_string(),
                value: sh.get(c, "Value").to_string(),
                scope: sh.get(c, "FileType").trim().to_string(),
            });
        }
    }

    fn load_localize(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let key = sh.get(c, "Key").trim();
            if *comment || key.is_empty() {
                continue;
            }
            let vals = LANGS.iter().map(|l| sh.get(c, l).to_string()).collect();
            self.localize.insert(key.to_string(), vals);
        }
    }

    fn load_scenes(&mut self, sh: &Sheet) {
        for (_, comment, c) in &sh.rows {
            let label = sh.get(c, "ScenarioLabel").trim();
            if *comment || label.is_empty() {
                continue;
            }
            let mut title: Vec<String> = LANGS.iter().map(|l| sh.get(c, &format!("Title{l}")).to_string()).collect();
            title[0] = sh.get(c, "Title").to_string();
            self.scenes.push(GalleryScene { label: label.to_string(), title, thumbnail: sh.get(c, "Thumbnail").trim().to_string() });
        }
    }

    /// A localized string: the Localize sheet by key, else the key itself.
    pub fn loc<'a>(&'a self, key: &'a str, lang: usize) -> &'a str {
        match self.localize.get(key) {
            Some(v) => {
                for i in [lang, 1, 0] {
                    if let Some(t) = v.get(i) {
                        if !t.is_empty() {
                            return t;
                        }
                    }
                }
                key
            }
            None => key,
        }
    }

    pub fn label(&self, name: &str) -> Option<usize> {
        let n = name.trim();
        if n.starts_with('*') {
            self.labels.get(n).copied()
        } else {
            self.labels.get(&format!("*{n}")).copied()
        }
    }

    pub fn char_pattern(&self, name: &str, pattern: &str) -> Option<&CharPattern> {
        let m = self.chars.get(name)?;
        let first = || self.char_first.get(name).and_then(|f| m.get(f));
        if pattern.is_empty() {
            return first();
        }
        // A few rows name an expression the sheet lacks; the original shows the default one.
        m.get(pattern).or_else(|| if pattern == "Off" { None } else { first() })
    }
}
