extern crate alloc;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use core::hint::unreachable_unchecked;

use gdlib::cclocallevels::gdobj::{GDObject, meta::GDObjConfig, structs::Item};

use crate::{
    core::{
        HandlerFn,
        consts::GROUP_LIMIT,
        error::{ParseErrorType, TasmError, TasmErrorType},
        flags::Flag,
        structs::SymbolValue::NotFound,
    },
    instr::InstrIdent,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Copy)]
pub enum InstrType {
    // this instruction assumes that the first argument is always present and is also where the result is written
    Arithmetic, // any instruction that performs mathematical operations with counters
    Init,       // any instruction that can only go into the _init routine.
    Timer,      // any instruction that interacts with timers non-arithmetically.
    Misc,       // instructions that are miscellaneous (dont fit into any of these categories)
    Process,    // any instruction that modifies the process flow (PAUSE, RESUME, STOP)
    Wait,       // any instruction that waits (NOP, WAIT)
                // Debug, // any instruction that is only used by the emulator, and ignored when parsing to GD objects.
}

#[derive(Debug, Clone)]
pub enum TasmValue {
    Counter(i16),
    Timer(i16),
    /// Used for MainTime, Attempts and Points counters
    GDItem(Item),
    CollBlock(Hitbox),
    Number(f64),
    Group(i16),
    RoutineRef(SymbolPath),
    ModulePath(PathBuf), // PathBuf serves the same function here
    Literal(String),     // explicitly-marked string literal with \
    /// Default
    String(String),
}

/// Options for colliders in collision triggers
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hitbox {
    CollBlock(i16),
    Player1,
    Player2,
    EitherPlayer,
}

impl Hitbox {
    pub fn get_id(&self) -> Option<i16> {
        match self {
            Self::CollBlock(h) => Some(*h),
            _ => None,
        }
    }
}

pub fn validate_hitboxes(a: Hitbox, b: Hitbox, line: usize) -> Result<(), TasmError> {
    if match b {
        Hitbox::Player1 => false,
        Hitbox::EitherPlayer => false,
        Hitbox::Player2 => matches!(a, Hitbox::Player1),
        Hitbox::CollBlock(_) => true,
    } {
        Ok(())
    } else {
        Err(TasmError {
            etype: TasmErrorType::InvalidInstruction,
            file: String::new(),
            routine: String::new(),
            line: Some(line),
            details: format!("Cannot detect collision between {a:?} and {b:?}"),
            errcode: 51,
            is_warn: false,
        })
    }
}

#[derive(Debug, Clone)]
pub struct SymbolPath {
    pub root: String,                // path of parent module
    pub is_local: bool,              // defined in parent?
    pub ident: String,               // ident of routine
    pub assigned_value: SymbolValue, // group assigned during binding stage for a single module
    pub line: usize,                 // line it was referenced on
    /// The canonical path of the module this external symbol refers to, set while linking the
    /// module it is written in, with that module's imports. Copies of the routine keep it, so
    /// `post_link_processing` never has to look the module name up again.
    pub resolved_module: Option<PathBuf>,
}

impl SymbolPath {
    pub fn has_known_value(&self) -> bool {
        !matches!(self.assigned_value, SymbolValue::NotFound)
    }

    pub fn get_group(&self) -> Option<i16> {
        match self.assigned_value {
            SymbolValue::Group(g) => Some(g),
            _ => None,
        }
    }

    pub fn get_value(&self) -> Option<TasmValue> {
        match &self.assigned_value {
            SymbolValue::NotFound => None,
            SymbolValue::Group(g) => Some(TasmValue::Group(*g)),
            SymbolValue::TasmValue(t) => Some(*t.clone()),
        }
    }
}

impl Default for TasmValue {
    fn default() -> Self {
        Self::Number(0.0)
    }
}
impl Default for &TasmValue {
    fn default() -> Self {
        &TasmValue::Number(0.0)
    }
}

// this enum is no longer required; use TasmPrimitive
// #[derive(PartialEq, Debug)]
// pub enum TasmValueType {
//     Primitive(TasmPrimitive),
// }

#[derive(PartialEq, Debug)]
pub enum TasmPrimitive {
    Item,
    Timer,  // subset of item
    Number, // also a float.
    Int,    // subset of number
    CollBlock,
    Group,
    RoutineRef, // reference to a routine through a path; converted to gid in linking stage
    ModulePath, // path to a module
    String,
}

impl TasmValue {
    pub fn to_value(s: &str) -> Result<Self, (ParseErrorType, String, i32)> {
        let mut iter = s.chars();
        let pref = match iter.next() {
            Some(c) => c,
            None => {
                // there's nothing in this string
                return Err((
                    ParseErrorType::TrailingComma,
                    "Got a 0-length string. Perhaps there is a trailing comma".into(),
                    16,
                ));
            }
        };
        let remaining = iter.collect::<String>();
        let second_char = remaining.chars().next().unwrap_or(0 as char);
        let remaining_i16 = remaining.parse::<i16>();
        // this one is used to capture an int that is too large to fit into an i16
        let remaining_i128 = remaining.parse::<i128>();
        let remaining_i128_hex = if remaining.is_empty() {
            "fail".parse()
        } else {
            let mut chars = remaining.chars();
            let _ = chars.next();
            i128::from_str_radix(&chars.collect::<String>(), 16)
        };

        // string escapes are checked first
        if pref == '\\' {
            Ok(Self::Literal(s[1..].to_string()))
        } else if s.contains("::")
            && let Some((left, right)) = split_at_str_once(s, "::")
        {
            Ok(Self::RoutineRef(SymbolPath {
                root: left.to_owned(),
                is_local: false,
                ident: right.to_owned(),
                assigned_value: NotFound, // no group has been assigned yet
                line: 0,                  // line filled in later
                resolved_module: None,    // module path filled in while linking
            }))
        } else if let Some(v) = Self::get_alias_value(s) {
            Ok(v)
        } else if matches!(pref.to_ascii_lowercase(), 't' | 'c' | 'g' | 'b' | 'i') {
            // the only possible value here is an item or a string
            let id = if let Ok(id) = remaining_i16 {
                id
            } else if second_char.eq_ignore_ascii_case(&'x')
                && let Ok(id) = remaining_i128_hex
            {
                // check that the id is good
                if id > GROUP_LIMIT as i128 {
                    return Err((
                        ParseErrorType::BadID,
                        format!("Item/group must be within the range [1, {GROUP_LIMIT}]"),
                        17,
                    ));
                }
                id as i16
            } else if let Ok(_big) = remaining_i128 {
                // if there's an integer ID after an item/counter specifier
                // but the id is invalid
                return Err((
                    ParseErrorType::BadID,
                    format!("Item/group must be within the range [1, {GROUP_LIMIT}]"),
                    17,
                ));
            } else {
                return Ok(Self::String(s.into()));
            };

            // check that the ID is in range
            if id <= 0 {
                return Err((
                    ParseErrorType::BadID,
                    format!("Item/group must be within the range [1, {GROUP_LIMIT}]"),
                    17,
                ));
            }

            match pref.to_ascii_lowercase() {
                't' => Ok(Self::Timer(id)),
                'c' => Ok(Self::Counter(id)),
                'i' => Ok(Self::Counter(id)),
                'g' => Ok(Self::Group(id)),
                'b' => Ok(Self::CollBlock(Hitbox::CollBlock(id))),
                _ => unsafe {
                    // this is guaranteed to never trigger
                    unreachable_unchecked()
                },
            }
        } else if let Ok(n) = s.parse::<f64>() {
            Ok(Self::Number(n))
        } else if s.len() > 2 && (s.starts_with("0x") || s.starts_with("0X")) {
            // check for hex int literal
            if let Ok(h) = i32::from_str_radix(&s[2..], 16) {
                Ok(Self::Number(h as f64))
            } else {
                Err((
                    ParseErrorType::BadHexLiteral,
                    "Could not parse hexadecimal number.".into(),
                    20,
                ))
            }
        } else {
            Ok(Self::String(s.into()))
        }
    }

    /// Convert to Self::ModulePath if Self is String.
    pub fn parse_to_pathbuf(&mut self) {
        let Some(maybe_string) = self.to_string() else {
            return;
        };

        *self = Self::ModulePath(PathBuf::from(maybe_string));
    }

    pub fn get_type(&self) -> TasmPrimitive {
        match self {
            Self::Counter(_) | Self::Timer(_) | Self::GDItem(_) => TasmPrimitive::Item,
            Self::Number(_) => TasmPrimitive::Number,
            Self::Group(_) => TasmPrimitive::Group,
            Self::String(_) | Self::Literal(_) => TasmPrimitive::String,
            Self::RoutineRef(_) => TasmPrimitive::RoutineRef,
            Self::ModulePath(_) => TasmPrimitive::ModulePath,
            Self::CollBlock(_) => TasmPrimitive::CollBlock,
        }
    }

    pub fn is_int(&self) -> bool {
        match self {
            Self::Number(n) => n.fract() == 0.0,
            _ => false,
        }
    }

    pub fn is_timer(&self) -> bool {
        matches!(self, Self::Timer(_))
    }

    pub fn is_external_symbol(&self) -> bool {
        match self {
            Self::RoutineRef(r) => !r.is_local,
            _ => false,
        }
    }

    pub fn is_routine_ref(&self) -> bool {
        matches!(self, Self::RoutineRef(_))
    }

    pub fn to_int(&self) -> Option<i32> {
        match self {
            Self::Number(n) => Some(*n as i32),
            _ => None,
        }
    }

    pub fn to_float(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn to_counter_id(&self) -> Option<i16> {
        match self {
            Self::Counter(n) => Some(*n),
            _ => None,
        }
    }

    pub fn to_timer_id(&self) -> Option<i16> {
        match self {
            Self::Timer(n) => Some(*n),
            _ => None,
        }
    }

    pub fn to_group_id(&self) -> Option<i16> {
        match self {
            Self::Group(n) => Some(*n),
            _ => None,
        }
    }

    pub fn to_string(&self) -> Option<String> {
        match self {
            Self::String(s) => Some(s.to_owned()),
            Self::Literal(s) => Some(s.to_owned()),
            _ => None,
        }
    }

    pub fn to_routine_ref(&self) -> Option<SymbolPath> {
        match self {
            Self::RoutineRef(r) => Some(r.clone()),
            _ => None,
        }
    }

    pub fn to_module_path(&self) -> Option<PathBuf> {
        match self {
            Self::ModulePath(m) => Some(m.clone()),
            _ => None,
        }
    }

    pub fn to_collblock(&self) -> Option<Hitbox> {
        match self {
            Self::CollBlock(h) => Some(*h),
            _ => None,
        }
    }

    pub fn get_alias_value(s: &str) -> Option<Self> {
        match s {
            "ATTEMPTS" => Some(Self::GDItem(Item::Attempts)),
            "POINTS" => Some(Self::GDItem(Item::Points)),
            "MAINTIME" => Some(Self::GDItem(Item::MainTime)),
            "COLL_P1" => Some(Self::CollBlock(Hitbox::Player1)),
            "COLL_P2" => Some(Self::CollBlock(Hitbox::Player2)),
            "COLL_P_ANY" => Some(Self::CollBlock(Hitbox::EitherPlayer)),
            _ => None,
        }
    }
}

pub fn split_at_str_once<'a>(s: &'a str, p: &'a str) -> Option<(&'a str, &'a str)> {
    if !s.contains(p) {
        return None;
    }
    let mut line_split = s.split(p);

    // the first part is always present, which is guaranteed to be
    // the string with the instruction and its arguments
    let left = line_split.next().unwrap();
    let right = line_split.next()?;

    if line_split.next().is_some() {
        return None;
    }

    Some((left, right))
}

pub fn fits_arg_signature(args: &[TasmValue], sig: &[TasmPrimitive]) -> bool {
    // helper fn
    fn check_primitive(p: &TasmPrimitive, arg: &TasmValue) -> bool {
        // check if an int is required here
        // get_type returns `Number` for a `Number` even if it is an `Int`
        match p {
            TasmPrimitive::Int => arg.is_int(),
            TasmPrimitive::Timer => arg.is_timer(),
            // TasmPrimitive::String => true, // everything can be a string
            // ^ can't use this because TasmValue::to_string doesn't support it
            _ => &arg.get_type() == p,
        }
    }

    if args.len() != sig.len() {
        return false;
    }
    for (arg, p) in args.iter().zip(sig) {
        if !check_primitive(p, arg) {
            return false;
        }
    }

    true
}

#[derive(Clone, Default, Debug)]
pub struct HandlerArgs<'a> {
    /// Arguments to this function. e.g. Counter(C1), Number(2.5)
    pub args: &'a [TasmValue],
    /// Config (specifically position and group) of the resulting object(s)
    pub cfg: GDObjConfig,
    /// Next available group to use for the objects
    pub curr_group: i16,
    pub displayed_items: usize,
    pub flag_by_ident: HashMap<String, &'a Flag>,
    pub unordered_start: bool,
    pub line: usize,
    pub is_release: bool,
}

#[derive(Debug)]
pub struct HandlerData {
    pub objects: Vec<GDObject>,
    // skip this amount of obj (default: 1)
    pub skip_spaces: i32,
    // extra used groups
    pub used_extra_groups: i16,
    // set in display instr handler to tell the tasm object to bump displays counter
    pub added_item_display: bool,
}

#[derive(Debug, Default, Clone)]
pub struct RoutineData {
    pub _line_idx: usize,            // legacy: 0
    pub routine_ident: String,       // legacy: 1
    pub group_id: i16,               // legacy: 2
    pub lines: Vec<(usize, String)>, // legacy: 3
}

#[derive(Debug, Default, Clone)]
pub struct Tasm {
    pub routines: Vec<Routine>,
    pub errors: Vec<TasmError>,
    /// (line_idx, routine_ident, group_id, lines as (line_idx, line_content))
    pub routine_data: Vec<RoutineData>,
    pub routine_group_map: HashMap<String, i16>, // routine ident => group id
    /// routines declared without instructions: they get no group and can't be referenced
    pub empty_routines: HashSet<String>,
    pub group_offset: i16,
    pub has_entry_point: bool,
    pub lines: Vec<String>,
    pub curr_group: i16,
    pub displayed_items: usize,
    pub start_rtn_group: i16,
    // aliases get resolved through the map:
    pub logs_enabled: bool,
    pub release_mode: bool,
    pub defined_aliases: HashMap<String, String>, // alias => value
    pub fname: String,
    /// List of module that are imported in _init: (path, imported as ...)
    pub imports: Vec<(PathBuf, String)>,
    // use this directory for the stdlib
    pub stdlib_dir: PathBuf,
}

#[derive(Debug, Default, Clone)]
pub struct Routine {
    pub ident: String,
    pub group: i16,
    pub instructions: Vec<Instruction>,
}

#[derive(Debug, Clone)]
pub struct Instruction {
    pub ident: InstrIdent,
    pub itype: InstrType,
    pub line_number: usize,
    pub args: Vec<TasmValue>,
    pub flags: Vec<Flag>,
    pub handler_fn: HandlerFn,
    pub is_concurrent: bool,
}

impl Routine {
    pub fn group(mut self, group: i16) -> Self {
        self.group = group;
        self
    }

    pub fn ident(mut self, ident: &String) -> Self {
        self.ident = ident.into();
        self
    }

    pub fn add_instruction(&mut self, instr: Instruction) {
        self.instructions.push(instr);
    }
}

impl HandlerData {
    #[inline(always)]
    pub fn from_objects(objects: Vec<GDObject>) -> Self {
        Self {
            skip_spaces: 1,
            objects,
            ..Default::default()
        }
    }

    #[inline(always)]
    pub fn skip_spaces(mut self, spaces: i32) -> Self {
        self.skip_spaces = spaces;
        self
    }

    #[inline(always)]
    pub fn extra_groups(mut self, groups: i16) -> Self {
        self.used_extra_groups = groups;
        self
    }

    #[inline(always)]
    pub fn added_item_display(mut self) -> Self {
        self.added_item_display = true;
        self
    }
}
impl Default for HandlerData {
    #[inline]
    fn default() -> Self {
        Self {
            skip_spaces: 1, // advance one space by default
            objects: vec![],
            used_extra_groups: 0,
            added_item_display: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum SymbolValue {
    Group(i16),
    TasmValue(Box<TasmValue>),
    NotFound,
}
