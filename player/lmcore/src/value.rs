// SPDX-License-Identifier: GPL-3.0-or-later
//! LiveMaker values and typed variables.
//!
//! LiveMaker is a Delphi program and its values behave like Delphi variants:
//! strings and numbers convert into each other freely, and a variable's
//! declared type decides what an assignment stores.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Rc<str>),
}

impl Default for Value {
    fn default() -> Self {
        Value::Int(0)
    }
}

/// Declared variable type (matches LiveMaker's ParamType numbering).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VType {
    Any = 0,
    Int = 1,
    Float = 2,
    Flag = 3,
    Str = 4,
}

impl VType {
    pub fn from_name(s: &str) -> VType {
        match s {
            "Int" => VType::Int,
            "Float" => VType::Float,
            "Flag" => VType::Flag,
            "Str" => VType::Str,
            _ => VType::Any,
        }
    }

    pub fn default_value(self) -> Value {
        match self {
            VType::Int | VType::Any => Value::Int(0),
            VType::Float => Value::Float(0.0),
            VType::Flag => Value::Bool(false),
            VType::Str => Value::str(""),
        }
    }

    pub fn coerce(self, v: Value) -> Value {
        match self {
            VType::Any => v,
            VType::Int => Value::Int(v.to_int()),
            VType::Float => Value::Float(v.to_float()),
            VType::Flag => Value::Bool(v.to_bool()),
            VType::Str => Value::Str(v.to_str()),
        }
    }
}

/// Delphi's variant float-to-integer conversion rounds half to even.
pub fn round_even(f: f64) -> i64 {
    if !f.is_finite() {
        return 0;
    }
    let r = f.round();
    if (f - f.trunc()).abs() == 0.5 {
        let t = f.trunc();
        if (t as i64) % 2 == 0 {
            t as i64
        } else {
            r as i64
        }
    } else {
        r as i64
    }
}

fn parse_num(s: &str) -> Option<Value> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(h) = t.strip_prefix('$') {
        return i64::from_str_radix(h, 16).ok().map(Value::Int);
    }
    if let Ok(i) = t.parse::<i64>() {
        return Some(Value::Int(i));
    }
    if t.chars().any(|c| c.is_ascii_digit()) {
        if let Ok(f) = t.parse::<f64>() {
            return Some(Value::Float(f));
        }
    }
    None
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(Rc::from(s))
    }

    pub fn string(s: String) -> Value {
        Value::Str(Rc::from(s))
    }

    pub fn is_str(&self) -> bool {
        matches!(self, Value::Str(_))
    }

    pub fn is_number_like(&self) -> bool {
        match self {
            Value::Str(s) => parse_num(s).is_some(),
            _ => true,
        }
    }

    pub fn to_int(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            Value::Float(f) => round_even(*f),
            Value::Bool(b) => *b as i64,
            Value::Str(s) => match parse_num(s) {
                Some(Value::Int(i)) => i,
                Some(Value::Float(f)) => round_even(f),
                _ => {
                    let t = s.trim();
                    if t.eq_ignore_ascii_case("true") {
                        1
                    } else {
                        0
                    }
                }
            },
        }
    }

    pub fn to_float(&self) -> f64 {
        match self {
            Value::Int(i) => *i as f64,
            Value::Float(f) => *f,
            Value::Bool(b) => *b as i64 as f64,
            Value::Str(s) => match parse_num(s) {
                Some(Value::Int(i)) => i as f64,
                Some(Value::Float(f)) => f,
                _ => 0.0,
            },
        }
    }

    pub fn to_bool(&self) -> bool {
        match self {
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Bool(b) => *b,
            Value::Str(s) => {
                let t = s.trim();
                if t.eq_ignore_ascii_case("true") {
                    return true;
                }
                if t.eq_ignore_ascii_case("false") || t.is_empty() {
                    return false;
                }
                match parse_num(t) {
                    Some(v) => v.to_float() != 0.0,
                    None => true,
                }
            }
        }
    }

    pub fn to_str(&self) -> Rc<str> {
        match self {
            Value::Str(s) => s.clone(),
            other => Rc::from(other.to_string()),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => {
                if x.fract() == 0.0 && x.abs() < 1e15 {
                    write!(f, "{}", *x as i64)
                } else {
                    write!(f, "{x}")
                }
            }
            Value::Bool(b) => write!(f, "{}", if *b { "1" } else { "0" }),
            Value::Str(s) => write!(f, "{s}"),
        }
    }
}

/// A script variable: a typed scalar or a one-dimensional array.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Var {
    pub ty: VType,
    pub value: Value,
    pub array: Option<Vec<Value>>,
}

impl Var {
    pub fn new(ty: VType, v: Value) -> Var {
        Var { ty, value: ty.coerce(v), array: None }
    }

    pub fn set(&mut self, v: Value) {
        self.value = self.ty.coerce(v);
    }

    pub fn get_index(&self, i: i64) -> Value {
        match &self.array {
            Some(a) if i >= 0 && (i as usize) < a.len() => a[i as usize].clone(),
            Some(_) => self.ty.default_value(),
            None => {
                // Indexing a scalar string gives its characters' array view in a
                // few scripts; otherwise index 0 is the scalar itself.
                if i == 0 {
                    self.value.clone()
                } else {
                    self.ty.default_value()
                }
            }
        }
    }

    pub fn set_index(&mut self, i: i64, v: Value) {
        if i < 0 {
            return;
        }
        let ty = self.ty;
        let a = self.array.get_or_insert_with(Vec::new);
        let i = i as usize;
        if i >= a.len() {
            a.resize(i + 1, ty.default_value());
        }
        a[i] = ty.coerce(v);
    }

    pub fn len(&self) -> usize {
        self.array.as_ref().map(|a| a.len()).unwrap_or(0)
    }

    pub fn arr_mut(&mut self) -> &mut Vec<Value> {
        self.array.get_or_insert_with(Vec::new)
    }
}
