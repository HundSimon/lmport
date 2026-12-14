// SPDX-License-Identifier: GPL-3.0-or-later
//! Compiled script IR, loaded from the pack's scripts.json.

use crate::value::{VType, Value};
use serde_json::Value as J;
use std::collections::HashMap;
use std::rc::Rc;

pub type Name = Rc<str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    None,
    To,
    Plus,
    Minus,
    Mul,
    Div,
    Mod,
    Or,
    And,
    Xor,
    DimTo,
    Func,
    Equal,
    Big,
    Small,
    EBig,
    ESmall,
    ShiftL,
    ShiftR,
    ComboStr,
    NEqual,
}

impl OpKind {
    fn parse(s: &str) -> OpKind {
        use OpKind::*;
        match s {
            "To" => To,
            "Plus" => Plus,
            "Minus" => Minus,
            "Mul" => Mul,
            "Div" => Div,
            "Mod" => Mod,
            "Or" => Or,
            "And" => And,
            "Xor" => Xor,
            "DimTo" => DimTo,
            "Func" => Func,
            "Equal" => Equal,
            "Big" => Big,
            "Small" => Small,
            "EBig" => EBig,
            "ESmall" => ESmall,
            "ShiftL" => ShiftL,
            "ShiftR" => ShiftR,
            "ComboStr" => ComboStr,
            "NEqual" => NEqual,
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Operand {
    Var(Name),
    Lit(Value),
}

#[derive(Clone, Debug)]
pub struct Op {
    pub kind: OpKind,
    pub dest: Name,
    pub func: Option<Name>,
    pub args: Vec<Operand>,
}

#[derive(Clone, Debug, Default)]
pub struct Expr {
    pub ops: Vec<Op>,
}

impl Expr {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// One element of compiled LiveNovel text.
#[derive(Clone, Debug)]
pub enum Glyph {
    Text { text: Rc<str>, speed: i64, decorator: i64, link: i64 },
    Return(i64),
    Event(Rc<str>),
    Var { name: Name, decorator: i64 },
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct Decorator {
    pub raw: J,
}

impl Decorator {
    /// Font size (0 = inherit) and colour (TColor, None = inherit).
    /// The serialized fields are unnamed: unk4 is the size, unk2 the colour,
    /// and 0xFFFFFFFF / 0 mean "not set".
    pub fn style(&self) -> (i32, Option<u32>) {
        let size = self.raw["unk4"].as_i64().unwrap_or(0);
        let color = self.raw["unk2"].as_u64().unwrap_or(0xFFFF_FFFF);
        (if (1..=400).contains(&size) { size as i32 } else { 0 }, if color >= 0x0100_0000 { None } else { Some(color as u32) })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Novel {
    pub body: Vec<Glyph>,
    pub decorators: Vec<Decorator>,
    pub links: Vec<J>,
}

#[derive(Clone, Debug)]
pub enum Arg {
    Expr(Expr),
    Exprs(Vec<Expr>),
    Label(Rc<str>, usize),
    Novel(Rc<Novel>),
    Str(Rc<str>),
    Int(i64),
    Raw(J),
}

#[derive(Clone, Debug)]
pub struct Cmd {
    pub t: Rc<str>,
    pub indent: u32,
    pub mute: bool,
    pub args: Vec<(Rc<str>, Arg)>,
}

impl Cmd {
    pub fn arg(&self, k: &str) -> Option<&Arg> {
        self.args.iter().find(|(n, _)| &**n == k).map(|(_, a)| a)
    }

    pub fn expr(&self, k: &str) -> Option<&Expr> {
        match self.arg(k) {
            Some(Arg::Expr(e)) => Some(e),
            _ => None,
        }
    }

    pub fn int(&self, k: &str) -> Option<i64> {
        match self.arg(k) {
            Some(Arg::Int(i)) => Some(*i),
            _ => None,
        }
    }

    pub fn string(&self, k: &str) -> Option<Rc<str>> {
        match self.arg(k) {
            Some(Arg::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }

    pub fn vtype(&self) -> VType {
        match self.arg("Type") {
            Some(Arg::Str(s)) => VType::from_name(s),
            Some(Arg::Int(i)) => match i {
                1 => VType::Int,
                2 => VType::Float,
                3 => VType::Flag,
                4 => VType::Str,
                _ => VType::Any,
            },
            _ => VType::Any,
        }
    }
}

#[derive(Debug)]
pub struct Script {
    pub name: Rc<str>,
    pub cmds: Vec<Cmd>,
}

/// Normalize a page reference: lower case, forward slashes, .lsc -> .lsb.
pub fn norm_page(p: &str) -> String {
    let mut s = p.replace('\\', "/").to_lowercase();
    if s.ends_with(".lsc") {
        s.truncate(s.len() - 4);
        s.push_str(".lsb");
    }
    s
}

pub struct Interner {
    map: HashMap<String, Name>,
}

impl Interner {
    pub fn new() -> Self {
        Interner { map: HashMap::new() }
    }
    pub fn get(&mut self, s: &str) -> Name {
        if let Some(n) = self.map.get(s) {
            return n.clone();
        }
        let n: Name = Rc::from(s);
        self.map.insert(s.to_string(), n.clone());
        n
    }
}

fn operand(j: &J, it: &mut Interner) -> Operand {
    let t = j[0].as_str().unwrap_or("");
    let v = &j[1];
    match t {
        "v" => Operand::Var(it.get(v.as_str().unwrap_or(""))),
        "i" => Operand::Lit(Value::Int(v.as_i64().unwrap_or(0))),
        "f" => Operand::Lit(Value::Float(v.as_f64().unwrap_or(0.0))),
        "b" => Operand::Lit(Value::Bool(v.as_i64().unwrap_or(0) != 0)),
        _ => Operand::Lit(Value::str(v.as_str().unwrap_or(""))),
    }
}

pub fn parse_expr(j: &J, it: &mut Interner) -> Expr {
    let mut ops = Vec::new();
    if let Some(arr) = j.as_array() {
        for o in arr {
            ops.push(Op {
                kind: OpKind::parse(o[0].as_str().unwrap_or("")),
                dest: it.get(o[1].as_str().unwrap_or("")),
                func: o[2].as_str().map(|f| it.get(f)),
                args: o[3].as_array().map(|a| a.iter().map(|x| operand(x, it)).collect()).unwrap_or_default(),
            });
        }
    }
    Expr { ops }
}

fn is_expr(j: &J) -> bool {
    // An expression is an array of 4-element op arrays (possibly empty).
    match j.as_array() {
        Some(a) => a.iter().all(|o| o.as_array().map(|x| x.len() == 4 && x[0].is_string()).unwrap_or(false)),
        None => false,
    }
}

fn parse_novel(j: &J, it: &mut Interner) -> Novel {
    let mut body = Vec::new();
    for g in j["body"].as_array().into_iter().flatten() {
        let k = g[0].as_str().unwrap_or("");
        body.push(match k {
            "t" => Glyph::Text {
                text: Rc::from(g[1].as_str().unwrap_or("")),
                speed: g[2].as_i64().unwrap_or(0),
                decorator: g[3].as_i64().unwrap_or(0),
                link: g[5].as_i64().unwrap_or(-1),
            },
            "r" => Glyph::Return(g[1].as_i64().unwrap_or(0)),
            "e" => Glyph::Event(Rc::from(g[1].as_str().unwrap_or(""))),
            "v" => Glyph::Var { name: it.get(g[1].as_str().unwrap_or("")), decorator: g[2].as_i64().unwrap_or(0) },
            _ => Glyph::Other,
        });
    }
    Novel {
        body,
        decorators: j["dec"].as_array().into_iter().flatten().map(|d| Decorator { raw: d.clone() }).collect(),
        links: j["links"].as_array().cloned().unwrap_or_default(),
    }
}

fn parse_arg(k: &str, j: &J, it: &mut Interner) -> Arg {
    if k == "Text" && j.is_object() && j.get("body").is_some() {
        return Arg::Novel(Rc::new(parse_novel(j, it)));
    }
    if (k == "Page" || k == "Page2") && j.is_array() && j.as_array().map(|a| a.len() == 2 && a[0].is_string()).unwrap_or(false) {
        return Arg::Label(Rc::from(norm_page(j[0].as_str().unwrap()).as_str()), j[1].as_u64().unwrap_or(0) as usize);
    }
    if k == "Page" && j.is_object() {
        if let Some(p) = j.get("Page").and_then(|p| p.as_str()) {
            return Arg::Label(Rc::from(norm_page(p).as_str()), j.get("Label").and_then(|l| l.as_u64()).unwrap_or(0) as usize);
        }
    }
    if let Some(s) = j.as_str() {
        return Arg::Str(Rc::from(s));
    }
    if let Some(i) = j.as_i64() {
        return Arg::Int(i);
    }
    if is_expr(j) {
        return Arg::Expr(parse_expr(j, it));
    }
    // Raw construct parser object ({"entries": [{type, name, func, operands}]}).
    if let Some(ents) = j.get("entries").and_then(|x| x.as_array()) {
        let conv: Vec<J> = ents
            .iter()
            .map(|o| {
                let ops: Vec<J> = o["operands"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| {
                        let t = match p["type"].as_str().unwrap_or("Str") {
                            "Var" => "v",
                            "Int" => "i",
                            "Float" => "f",
                            "Flag" => "b",
                            _ => "s",
                        };
                        J::Array(vec![J::from(t), p["value"].clone()])
                    })
                    .collect();
                let func = match &o["func"] {
                    J::String(s) => J::from(s.as_str()),
                    J::Object(m) => m.get("name").cloned().unwrap_or(J::Null),
                    _ => J::Null,
                };
                J::Array(vec![o["type"].clone(), o["name"].clone(), func, J::Array(ops)])
            })
            .collect();
        let arr = J::Array(conv);
        if is_expr(&arr) {
            return Arg::Expr(parse_expr(&arr, it));
        }
    }
    if let Some(a) = j.as_array() {
        if a.iter().all(|x| x.is_null() || is_expr(x)) {
            return Arg::Exprs(a.iter().map(|x| parse_expr(x, it)).collect());
        }
    }
    Arg::Raw(j.clone())
}

pub fn parse_script(name: &str, j: &J, it: &mut Interner) -> Script {
    let mut cmds = Vec::new();
    for c in j.as_array().into_iter().flatten() {
        let mut args = Vec::new();
        if let Some(m) = c["a"].as_object() {
            for (k, v) in m {
                args.push((it.get(k), parse_arg(k, v, it)));
            }
        }
        cmds.push(Cmd {
            t: it.get(c["t"].as_str().unwrap_or("")),
            indent: c["n"].as_u64().unwrap_or(0) as u32,
            mute: c.get("m").is_some(),
            args,
        });
    }
    Script { name: Rc::from(name), cmds }
}
