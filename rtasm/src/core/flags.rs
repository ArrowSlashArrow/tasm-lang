use std::collections::HashMap;

use gdlib::cclocallevels::gdobj::{
    GDObject,
    structs::{Op, RoundMode, SignMode},
};

use crate::core::structs::{SymbolPath, SymbolValue, TasmValue, split_at_str_once};

pub struct FlagParser<'a> {
    pub kv: HashMap<String, Flag>,
    pub key: String,
    pub value: String,
    pub in_key: bool,
    pub haystack: &'a str,
    pub gm: &'a HashMap<String, i16>,
    pub aliases: &'a HashMap<String, String>,
    pub line: usize,
    pub last_bracket: Option<char>,
}

impl<'a> FlagParser<'a> {
    pub fn init(
        line: usize,
        s: &'a str,
        gm: &'a HashMap<String, i16>,
        aliases: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            line,
            kv: HashMap::new(),
            key: String::new(),
            value: String::new(),
            in_key: true,
            haystack: s.trim(),
            gm,
            aliases,
            last_bracket: None,
        }
    }

    pub fn push_kv(&mut self) -> Result<(), (String, i32)> {
        let key = core::mem::take(&mut self.key);
        let key = key.trim();
        let value = core::mem::take(&mut self.value);
        self.key.clear();
        self.value.clear();
        self.in_key = true;

        let flag = Flag::from(
            key.to_string(),
            &value,
            get_flag_type(key).ok_or((format!("unknown flag `{key}`"), 31))?,
            self.gm,
            self.aliases,
            self.line,
        )
        .map_err(|e| (e, 32))?;

        if self.kv.insert(key.to_string(), flag).is_some() {
            Err((
                format!("flag `{key}` was already declared for this instruction"),
                9,
            ))
        } else {
            Ok(())
        }
    }

    pub fn parse_flags(&mut self) -> Result<Vec<Flag>, (String, i32)> {
        // assume we start at the beginning of the haystack
        for ch in self.haystack.chars() {
            if self.in_key {
                match ch {
                    ':' => self.in_key = false,
                    c => self.key.push(c),
                }
            } else {
                match (ch.is_whitespace(), self.value.is_empty()) {
                    (true, true) => continue,
                    (true, false) if self.last_bracket.is_none() => {
                        self.push_kv()?;
                        continue;
                    }
                    // in a bracketed value, push_kv when we get a matching closing bracket
                    (false, true) if self.detect_opening_bracket(ch) => {}
                    // now we can push kv
                    (false, _)
                        if self.last_bracket.is_some() && self.detect_closing_bracket(ch) => {}
                    _ => self.value.push(ch),
                }
            }
        }
        self.push_kv()?;

        Ok(self.kv.values().cloned().collect::<Vec<_>>())
    }

    fn detect_opening_bracket(&mut self, ch: char) -> bool {
        match ch {
            '{' => self.last_bracket = Some(ch),
            '[' => self.last_bracket = Some(ch),
            _ => return false,
        };
        true
    }

    fn detect_closing_bracket(&mut self, ch: char) -> bool {
        match ch {
            '}' if let Some(c) = self.last_bracket
                && c == '{' =>
            {
                self.last_bracket = None
            }
            ']' if let Some(c) = self.last_bracket
                && c == '[' =>
            {
                self.last_bracket = None
            }
            _ => return false,
        };
        true
    }
}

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
        line: usize,
    ) -> Result<Self, String> {
        Ok(Self {
            value: FlagValue::try_from(val, &t, gm, aliases, line)?,
            ident,
            _ftype: t,
        })
    }
}

#[derive(Debug, Clone)]
pub enum FlagValue {
    RoundSign((RoundMode, SignMode)),
    Float(f64),
    Op(Op),
    Dict(Vec<(i32, i32)>),
    List(Vec<i32>),
    Bool(bool),
    // parse this to a dict again when we resolve the external references
    ExternRefsDict(Vec<(UnparsedFlagInt, UnparsedFlagInt)>),
    ExternRefsList(Vec<UnparsedFlagInt>),
}

#[derive(Debug, Clone)]
pub enum FlagValueType {
    RoundSign,
    Float,
    Op,
    Dict,
    Bool,
    IntList,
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
        val.to_float().unwrap() as f32
    }
}
impl From<FlagValue> for f64 {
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
    if let Some(stripped) = s.strip_prefix("0x") {
        i32::from_str_radix(stripped, 16).ok()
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
            .map(|a| a as i32),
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
        line: usize,
    ) -> Result<Self, String> {
        let parse_int = |s: &str| -> Result<i32, String> {
            resolve_flag_int(s)
                .or_else(|| aliases.get(s).and_then(|a| resolve_flag_int(a)))
                .ok_or_else(|| format!("{s} is not a valid integer or ID"))
        };

        let resolve_unparsed_entry = |s: &str| -> Result<UnparsedFlagInt, String> {
            match split_at_str_once(s, "::") {
                Some((left, right)) => {
                    Ok(UnparsedFlagInt::Path(SymbolPath {
                        root: left.to_owned(),
                        is_local: false,
                        ident: right.to_owned(),
                        assigned_value: SymbolValue::NotFound, // this will get filled in during post-linking
                        line,
                        resolved_module: None,
                    }))
                }
                None if let Some(routine) = group_map.get(s) => {
                    Ok(UnparsedFlagInt::Path(SymbolPath {
                        root: "TODO >:)".into(), // this is a local routine
                        is_local: true,
                        ident: s.to_owned(),
                        assigned_value: SymbolValue::Group(*routine),
                        line,
                        resolved_module: None,
                    }))
                }
                None => {
                    let id = parse_int(s)?;
                    let written_as_item =
                        is_item_literal(s) || aliases.get(s).is_some_and(|a| is_item_literal(a));
                    if written_as_item {
                        Ok(UnparsedFlagInt::Item(id))
                    } else {
                        Ok(UnparsedFlagInt::Int(id))
                    }
                }
            }
        };

        match t {
            FlagValueType::RoundSign => {
                string_to_roundsign(value).ok_or(format!("{value} is not a valid round/sign mode"))
            }
            FlagValueType::Float => match aliases.get(value) {
                Some(x) => x,
                None => value,
            }
            .parse::<f64>()
            .map(Self::Float)
            .map_err(|e| e.to_string()),
            FlagValueType::Op => match value {
                "+" => Ok(Self::Op(Op::Add)),
                "-" => Ok(Self::Op(Op::Sub)),
                "*" => Ok(Self::Op(Op::Mul)),
                "/" => Ok(Self::Op(Op::Div)),
                invalid => Err(format!("Invalid arithmetic operator: {invalid}")),
            },
            FlagValueType::Dict => Ok(Self::ExternRefsDict(
                value
                    .trim_start_matches("{")
                    .trim_end_matches("}")
                    .split(',')
                    .map(|kv| {
                        let Some((key, v)) = split_at_str_once(kv, "=") else {
                            return Err(format!("couldn't parse invalid key-value pair: {kv}"));
                        };

                        Ok((
                            resolve_unparsed_entry(key.trim())?,
                            resolve_unparsed_entry(v.trim())?,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            )),
            FlagValueType::IntList => {
                // list format: [a, b, c, ...]

                Ok(Self::ExternRefsList(
                    value
                        .trim_start_matches("[")
                        .trim_end_matches("]")
                        .split(",")
                        .map(|maybe_int| resolve_unparsed_entry(maybe_int.trim()))
                        .collect::<Result<Vec<_>, String>>()?,
                ))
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
            Self::List(_) => FlagValueType::IntList,
            Self::ExternRefsList(_) => FlagValueType::IntList,
        }
    }

    pub fn to_float(&self) -> Option<f64> {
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
    pub fn to_list(&self) -> Option<&Vec<i32>> {
        match self {
            Self::List(f) => Some(f),
            _ => None,
        }
    }
}

pub fn get_flag_type(ident: &str) -> Option<FlagValueType> {
    Some(match ident {
        // universal
        "groups" => FlagValueType::IntList,
        // arithmetic
        "resmode" => FlagValueType::RoundSign,
        "finmode" => FlagValueType::RoundSign,
        "itemmod" => FlagValueType::Float,
        "divmod" => FlagValueType::Bool,
        "iter" => FlagValueType::Op,
        "op" => FlagValueType::Op,
        // spawn
        "delay" => FlagValueType::Float,
        "remap" => FlagValueType::Dict,
        "ordered" => FlagValueType::Bool,
        "noremap" => FlagValueType::Bool,
        // compare (all)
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
        "tol" => FlagValueType::Float,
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

pub fn get_universal_flag_handler(ident: &str) -> Option<fn(&mut [GDObject], FlagValue)> {
    match ident {
        "groups" => Some(universal_flag_groups),
        _ => None,
    }
}

pub fn universal_flag_groups(o: &mut [GDObject], f: FlagValue) {
    if o.is_empty() {
        return;
    }
    // only mutate the first object since that is the important one
    // auxiliary objects are never at index 0 by convention (they could produce side effects if mutated)
    // on everything i love im not lying
    let mut first_cfg = o[0].config.clone();
    first_cfg.add_groups(
        // SAFETY: at this stage, flag values have been validated by the lexer (or linker)
        // and are safe to .unwrap, as we are confident that they hold the correct type of data.
        f.to_list()
            .unwrap()
            .iter()
            .map(|g| *g as i16)
            .collect::<Vec<_>>(),
    );
    o[0].set_config(first_cfg);
}

#[derive(Debug, Clone)]
pub enum UnparsedFlagInt {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_with(
        s: &str,
        gm: &HashMap<String, i16>,
        aliases: &HashMap<String, String>,
    ) -> Result<HashMap<String, Flag>, (String, i32)> {
        FlagParser::init(0, s, gm, aliases)
            .parse_flags()
            .and_then(|f| {
                Ok(f.iter()
                    .map(|f| (f.ident.clone(), f.clone()))
                    .collect::<HashMap<_, _>>())
            })
    }

    fn parse(s: &str) -> Result<HashMap<String, Flag>, (String, i32)> {
        parse_with(s, &HashMap::new(), &HashMap::new())
    }

    fn parse_ok(s: &str) -> HashMap<String, Flag> {
        parse(s).unwrap_or_else(|(e, _)| panic!("`{s}` should parse, got error: {e}"))
    }

    fn assert_err(s: &str) {
        if let Ok(flags) = parse(s) {
            panic!(
                "`{s}` should fail, got {:?}",
                flags.keys().collect::<Vec<_>>()
            );
        }
    }

    fn value<'a>(flags: &'a HashMap<String, Flag>, key: &str) -> &'a FlagValue {
        match flags.get(key) {
            Some(f) => &f.value,
            None => panic!(
                "flag `{key}` missing, got {:?}",
                flags.keys().collect::<Vec<_>>()
            ),
        }
    }

    fn dict<'a>(
        flags: &'a HashMap<String, Flag>,
        key: &str,
    ) -> &'a Vec<(UnparsedFlagInt, UnparsedFlagInt)> {
        match value(flags, key) {
            FlagValue::ExternRefsDict(d) => d,
            other => panic!("flag `{key}` should be a dict, got {other:?}"),
        }
    }

    /* single flags, one per value type */

    #[test]
    fn single_bool() {
        let f = parse_ok("ordered:false");
        assert_eq!(f.len(), 1);
        assert!(matches!(value(&f, "ordered"), FlagValue::Bool(false)));
        assert!(matches!(
            value(&parse_ok("ordered:true"), "ordered"),
            FlagValue::Bool(true)
        ));
    }

    #[test]
    fn single_float() {
        let f = parse_ok("delay:0.5");
        assert!(matches!(value(&f, "delay"), FlagValue::Float(x) if *x == 0.5));
        let f = parse_ok("itemmod:-3");
        assert!(matches!(value(&f, "itemmod"), FlagValue::Float(x) if *x == -3.0));
    }

    #[test]
    fn single_op() {
        for (s, op) in [
            ("+", Op::Add),
            ("-", Op::Sub),
            ("*", Op::Mul),
            ("/", Op::Div),
        ] {
            let f = parse_ok(&format!("op:{s}"));
            assert!(
                matches!(value(&f, "op"), FlagValue::Op(o) if *o == op),
                "op:{s} parsed to the wrong operator"
            );
        }
    }

    #[test]
    fn single_roundsign() {
        use RoundMode as r;
        use SignMode as s;
        let cases = [
            ("r+", r::Nearest, s::Absolute),
            ("round-", r::Nearest, s::Negative),
            ("f", r::Floor, s::None),
            ("floor+", r::Floor, s::Absolute),
            ("c-", r::Ceiling, s::Negative),
            ("ceil", r::Ceiling, s::None),
            ("+", r::None, s::Absolute),
            ("-", r::None, s::Negative),
        ];
        for (text, round, sign) in cases {
            let f = parse_ok(&format!("resmode:{text}"));
            assert!(
                matches!(value(&f, "resmode"), FlagValue::RoundSign((a, b)) if *a == round && *b == sign),
                "resmode:{text} parsed to the wrong mode"
            );
        }
    }

    #[test]
    fn empty_roundsign_means_none() {
        let f = parse_ok("resmode:");
        assert!(matches!(
            value(&f, "resmode"),
            FlagValue::RoundSign((RoundMode::None, SignMode::None))
        ));
    }

    /* several flags and whitespace */

    #[test]
    fn two_flags() {
        let f = parse_ok("ordered:false delay:3");
        assert_eq!(f.len(), 2);
        assert!(matches!(value(&f, "ordered"), FlagValue::Bool(false)));
        assert!(matches!(value(&f, "delay"), FlagValue::Float(x) if *x == 3.0));
    }

    #[test]
    fn three_flags_of_different_types() {
        let f = parse_ok("op:* resmode:f+ noremap:true");
        assert_eq!(f.len(), 3);
        assert!(matches!(value(&f, "op"), FlagValue::Op(Op::Mul)));
        assert!(matches!(
            value(&f, "resmode"),
            FlagValue::RoundSign((RoundMode::Floor, SignMode::Absolute))
        ));
        assert!(matches!(value(&f, "noremap"), FlagValue::Bool(true)));
    }

    #[test]
    fn repeated_whitespace_between_flags() {
        let f = parse_ok("ordered:false   \t delay:3");
        assert_eq!(f.len(), 2);
    }

    #[test]
    fn leading_and_trailing_whitespace() {
        // the lexer hands over everything after `|`, which usually starts with a space
        let f = parse_ok(" ordered:false ");
        assert_eq!(f.len(), 1);
        assert!(matches!(value(&f, "ordered"), FlagValue::Bool(false)));
    }

    #[test]
    fn empty_roundsign_followed_by_flag() {
        let Err((f, _)) = parse("resmode: ordered:false") else {
            panic!("unexpected success");
        };
        assert!(f.contains("is not a valid round/sign mode"))
    }

    /* dicts */

    #[test]
    fn dict_of_ints() {
        let f = parse_ok("remap:{1=2,3=4}");
        let d = dict(&f, "remap");
        assert_eq!(d.len(), 2);
        assert!(matches!(
            d[0],
            (UnparsedFlagInt::Int(1), UnparsedFlagInt::Int(2))
        ));
        assert!(matches!(
            d[1],
            (UnparsedFlagInt::Int(3), UnparsedFlagInt::Int(4))
        ));
    }

    #[test]
    fn dict_with_spaces_then_another_flag() {
        let f = parse_ok("remap:{1=2, 3=4} ordered:false");
        assert_eq!(f.len(), 2);
        assert_eq!(dict(&f, "remap").len(), 2);
        assert!(matches!(value(&f, "ordered"), FlagValue::Bool(false)));
    }

    #[test]
    fn dict_hex_and_items() {
        let f = parse_ok("remap:{0x10=c1,t2=g3}");
        let d = dict(&f, "remap");
        assert!(matches!(
            d[0],
            (UnparsedFlagInt::Int(16), UnparsedFlagInt::Item(1))
        ));
        // groups are not items: only counters, timers and built-in items are
        assert!(matches!(
            d[1],
            (UnparsedFlagInt::Item(2), UnparsedFlagInt::Int(3))
        ));
    }

    #[test]
    fn dict_local_routine() {
        let gm = HashMap::from([("helper".to_string(), 5i16)]);
        let f = parse_with("remap:{helper=7}", &gm, &HashMap::new()).unwrap();
        let d = dict(&f, "remap");
        match &d[0].0 {
            UnparsedFlagInt::Path(p) => {
                assert!(p.is_local);
                assert_eq!(p.ident, "helper");
                assert!(matches!(p.assigned_value, SymbolValue::Group(5)));
            }
            other => panic!("expected a routine path, got {other:?}"),
        }
    }

    #[test]
    fn dict_module_symbol() {
        let f = parse_ok("remap:{lib::sym=3}");
        match &dict(&f, "remap")[0].0 {
            UnparsedFlagInt::Path(p) => {
                assert_eq!(p.root, "lib");
                assert_eq!(p.ident, "sym");
                assert!(matches!(p.assigned_value, SymbolValue::NotFound));
            }
            other => panic!("expected a module path, got {other:?}"),
        }
    }

    #[test]
    fn dict_alias() {
        let aliases = HashMap::from([
            ("ctr".to_string(), "c3".to_string()),
            ("num".to_string(), "9".to_string()),
        ]);
        let f = parse_with("remap:{ctr=num}", &HashMap::new(), &aliases).unwrap();
        assert!(matches!(
            dict(&f, "remap")[0],
            (UnparsedFlagInt::Item(3), UnparsedFlagInt::Int(9))
        ));
    }

    #[test]
    fn bad_dicts() {
        assert_err("remap:{1}"); // no `=`
        assert_err("remap:{1=}"); // empty value
        assert_err("remap:{=2}"); // empty key
        assert_err("remap:{1=abc}"); // not an int, item, routine or alias
    }

    /* errors */

    #[test]
    fn unknown_flag() {
        assert_err("yomama:123");
        assert_err("ordered:false yomama:123");
    }

    #[test]
    fn missing_or_empty_parts() {
        assert_err("ordered"); // no `:`
        assert_err(":false"); // no key
        assert_err("ordered:"); // empty bool
        assert_err("delay:"); // empty float
    }

    #[test]
    fn bad_values() {
        assert_err("ordered:yes");
        assert_err("ordered:False"); // bools are case-sensitive
        assert_err("delay:abc");
        assert_err("delay:1:2");
        assert_err("op:%");
        assert_err("resmode:x");
    }

    #[test]
    fn duplicate_flag() {
        let (e, _) = parse("ordered:false ordered:true").unwrap_err();
        assert!(e.contains("already declared"), "unexpected error: {e}");
    }

    #[test]
    fn error_in_second_flag_is_reported() {
        assert_err("ordered:false delay:abc");
    }
}
