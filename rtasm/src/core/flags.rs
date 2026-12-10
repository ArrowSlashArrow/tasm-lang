use std::collections::HashMap;

use gdlib::cclocallevels::gdobj::structs::{Op, RoundMode, SignMode};

use crate::core::structs::{SymbolPath, SymbolValue, TasmValue, split_at_str_once};

#[derive(Debug, Clone)]
pub struct Flag {
    pub ident: String,
    pub value: FlagValue,
    pub _ftype: FlagValueType,
}

impl Flag {
    pub fn from(
        ident: String,
        val: &str,
        t: FlagValueType,
        gm: &HashMap<String, i16>,
        aliases: &HashMap<String, String>,
    ) -> Result<Self, String> {
        Ok(Self {
            value: FlagValue::try_from(val, &t, gm, aliases)?,
            ident,
            _ftype: t,
        })
    }
}

#[derive(Debug, Clone)]
pub enum FlagValue {
    RoundSign((RoundMode, SignMode)),
    Float(f32),
    Op(Op),
    Dict(Vec<(i32, i32)>),
    Bool(bool),
    // parse this to a dict again when we resolve the external references
    ExternRefsDict(Vec<(UnparsedDictFlagEntry, UnparsedDictFlagEntry)>),
}

#[derive(Debug, Clone)]
pub enum FlagValueType {
    RoundSign,
    Float,
    Op,
    Dict,
    Bool,
}

fn string_to_roundsign(s: &str) -> Option<FlagValue> {
    use FlagValue::RoundSign as f;
    use RoundMode as r;
    use SignMode as s;
    if s.is_empty() {
        return Some(f((r::None, s::None)));
    }

    match s
        .replace("round", "r")
        .replace("floor", "f")
        .replace("ceil", "c")
        .trim()
    {
        "r+" => Some(f((r::Nearest, s::Absolute))),
        "r-" => Some(f((r::Nearest, s::Negative))),
        "r" => Some(f((r::Nearest, s::None))),
        "f+" => Some(f((r::Floor, s::Absolute))),
        "f-" => Some(f((r::Floor, s::Negative))),
        "f" => Some(f((r::Floor, s::None))),
        "c+" => Some(f((r::Ceiling, s::Absolute))),
        "c-" => Some(f((r::Ceiling, s::Negative))),
        "c" => Some(f((r::Ceiling, s::None))),
        "+" => Some(f((r::None, s::Absolute))),
        "-" => Some(f((r::None, s::Negative))),
        _ => None,
    }
    /* values have to be formatted like {round}{sign}:
     * round+   r+
     * round-   r-
     * round    r
     * floor+   f+
     * floor-   f-
     * floor    f
     * ceil+    c+
     * ceil-    c-
     * ceil     c
     * +        +
     * -        -
     */
}

impl From<FlagValue> for f32 {
    fn from(val: FlagValue) -> Self {
        val.to_float().unwrap()
    }
}
impl From<FlagValue> for bool {
    fn from(val: FlagValue) -> Self {
        val.to_bool().unwrap()
    }
}
impl From<FlagValue> for Op {
    fn from(val: FlagValue) -> Self {
        val.to_op().unwrap()
    }
}
impl From<FlagValue> for Vec<(i32, i32)> {
    fn from(val: FlagValue) -> Self {
        val.to_cloned_dict().unwrap()
    }
}
impl From<FlagValue> for (RoundMode, SignMode) {
    fn from(val: FlagValue) -> Self {
        val.to_roundsign().unwrap()
    }
}

pub fn resolve_flag_int(s: &str) -> Option<i32> {
    if s.starts_with("0x") {
        i32::from_str_radix(&s[2..], 16).ok()
    } else if let Ok(n) = s.parse::<i32>() {
        Some(n)
    } else {
        match TasmValue::to_value(s) {
            Ok(v) => match v {
                TasmValue::CollBlock(b) => b.get_id(),
                TasmValue::Counter(c) => Some(c),
                TasmValue::GDItem(i) => Some(i.id()),
                TasmValue::Group(g) => Some(g),
                TasmValue::Timer(t) => Some(t),
                _ => None,
            }
            .and_then(|a| Some(a as i32)),
            Err(_) => None,
        }
    }
}

impl FlagValue {
    fn try_from(
        value: &str,
        t: &FlagValueType,
        group_map: &HashMap<String, i16>,
        aliases: &HashMap<String, String>,
    ) -> Result<Self, String> {
        match t {
            FlagValueType::RoundSign => {
                string_to_roundsign(value).ok_or(format!("{value} is not a valid round/sign mode"))
            }
            FlagValueType::Float => value
                .parse::<f32>()
                .map(|f| Self::Float(f))
                .map_err(|e| e.to_string()),
            FlagValueType::Op => match value {
                "+" => Ok(Self::Op(Op::Add)),
                "-" => Ok(Self::Op(Op::Sub)),
                "*" => Ok(Self::Op(Op::Mul)),
                "/" => Ok(Self::Op(Op::Div)),
                invalid => Err(format!("Invalid arithmetic operator: {invalid}")),
            },
            FlagValueType::Dict => {
                // empty: not invalid
                let mut invalid_dict = String::new();

                let parse_int = |s: &str, invalid_dict: &mut String| -> i32 {
                    resolve_flag_int(s)
                        .or_else(|| aliases.get(s).and_then(|a| resolve_flag_int(a)))
                        .unwrap_or_else(|| {
                            *invalid_dict = format!("{s} is not a valid integer or ID");
                            0
                        })
                };

                let resolve_unparsed_entry =
                    |s: &str, invalid_dict: &mut String| -> UnparsedDictFlagEntry {
                        match split_at_str_once(s, "::") {
                            Some((left, right)) => {
                                UnparsedDictFlagEntry::Path(SymbolPath {
                                    root: Some(left.to_owned()),
                                    ident: right.to_owned(),
                                    assigned_value: SymbolValue::NotFound, // this will get filled in during post-linking
                                })
                            }
                            None => match group_map.get(s) {
                                Some(routine) => UnparsedDictFlagEntry::Path(SymbolPath {
                                    root: None, // this is a local routine
                                    ident: s.to_owned(),
                                    assigned_value: SymbolValue::Group(*routine),
                                }),
                                None => {
                                    let id = parse_int(s, invalid_dict);
                                    let written_as_item = is_item_literal(s)
                                        || aliases.get(s).is_some_and(|a| is_item_literal(a));
                                    if written_as_item {
                                        UnparsedDictFlagEntry::Item(id)
                                    } else {
                                        UnparsedDictFlagEntry::Int(id)
                                    }
                                }
                            },
                        }
                    };

                let unparsed_pairs: Vec<(UnparsedDictFlagEntry, UnparsedDictFlagEntry)> = value
                    .trim_start_matches("{")
                    .trim_end_matches("}")
                    .split(',')
                    .map(|kv| {
                        let (key, v) = match split_at_str_once(kv, "=") {
                            Some(p) => p,
                            None => {
                                invalid_dict =
                                    format!("couldn't parse invalid key-value pair: {kv}");
                                ("", "")
                            }
                        };

                        (
                            resolve_unparsed_entry(key, &mut invalid_dict),
                            resolve_unparsed_entry(v, &mut invalid_dict),
                        )
                    })
                    .collect::<Vec<_>>();

                if invalid_dict.is_empty() {
                    Ok(Self::ExternRefsDict(unparsed_pairs))
                } else {
                    Err(invalid_dict)
                }
            }
            FlagValueType::Bool => match value {
                "true" => Ok(Self::Bool(true)),
                "false" => Ok(Self::Bool(false)),
                what => Err(format!(
                    "idk what planet you live on but `{what}` is not a valid boolean value (true or false)"
                )),
            },
        }
    }

    pub fn get_type(&self) -> FlagValueType {
        match self {
            Self::Bool(_) => FlagValueType::Bool,
            Self::Dict(_) => FlagValueType::Dict,
            Self::Op(_) => FlagValueType::Op,
            Self::Float(_) => FlagValueType::Float,
            Self::RoundSign(_) => FlagValueType::RoundSign,
            Self::ExternRefsDict(_) => FlagValueType::Dict,
        }
    }

    pub fn to_float(&self) -> Option<f32> {
        match self {
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }
    pub fn to_dict(&self) -> Option<&Vec<(i32, i32)>> {
        match self {
            Self::Dict(d) => Some(d),
            _ => None,
        }
    }
    pub fn to_cloned_dict(&self) -> Option<Vec<(i32, i32)>> {
        match self {
            Self::Dict(d) => Some(d.clone()),
            _ => None,
        }
    }
    pub fn to_owned_dict(self) -> Option<Vec<(i32, i32)>> {
        match self {
            Self::Dict(d) => Some(d),
            _ => None,
        }
    }
    pub fn to_roundsign(&self) -> Option<(RoundMode, SignMode)> {
        match self {
            Self::RoundSign(f) => Some(*f),
            _ => None,
        }
    }
    pub fn to_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(f) => Some(*f),
            _ => None,
        }
    }
    pub fn to_op(&self) -> Option<Op> {
        match self {
            Self::Op(f) => Some(*f),
            _ => None,
        }
    }
}

pub fn get_flag_type(ident: &str) -> Option<FlagValueType> {
    Some(match ident {
        "resmode" => FlagValueType::RoundSign,
        "finmode" => FlagValueType::RoundSign,
        "itemmod" => FlagValueType::Float,
        "divmod" => FlagValueType::Bool,
        "iter" => FlagValueType::Op,
        "op" => FlagValueType::Op,
        "delay" => FlagValueType::Float,
        "remap" => FlagValueType::Dict,
        "ordered" => FlagValueType::Bool,
        "noremap" => FlagValueType::Bool,
        "lmodop" => FlagValueType::Op,
        "lmod" => FlagValueType::Float,
        "lmode" => FlagValueType::RoundSign,
        "rmodop" => FlagValueType::Op,
        "rmod" => FlagValueType::Float,
        "rmode" => FlagValueType::RoundSign,
        "lnoremap" => FlagValueType::Bool,
        "rnoremap" => FlagValueType::Bool,
        // fork compares: t = branch for a true comparison, f = for a false one
        "tordered" => FlagValueType::Bool,
        "fordered" => FlagValueType::Bool,
        "tnoremap" => FlagValueType::Bool,
        "fnoremap" => FlagValueType::Bool,
        "tdelay" => FlagValueType::Float,
        "fdelay" => FlagValueType::Float,
        // FRAND: l = first routine, r = second routine
        "lordered" => FlagValueType::Bool,
        "rordered" => FlagValueType::Bool,
        "ldelay" => FlagValueType::Float,
        "rdelay" => FlagValueType::Float,
        "tpaused" => FlagValueType::Bool,
        "tmod" => FlagValueType::Float,
        "tstop" => FlagValueType::Bool,
        "nover" => FlagValueType::Bool,
        "extra1" => FlagValueType::Float,
        "extra2" => FlagValueType::Float,
        "nospawn" => FlagValueType::Bool,
        "onexit" => FlagValueType::Bool,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub enum UnparsedDictFlagEntry {
    Int(i32),
    /// An ID written as an item (`c1`, `t3`, or an alias of one). GD remaps every ID type, so
    /// the linker warns when it would also remap a group (E0049).
    Item(i32),
    Path(SymbolPath),
}

/// Whether `s` is written as an item (counter, timer or built-in item).
fn is_item_literal(s: &str) -> bool {
    matches!(
        TasmValue::to_value(s),
        Ok(TasmValue::Counter(_) | TasmValue::Timer(_) | TasmValue::GDItem(_))
    )
}
