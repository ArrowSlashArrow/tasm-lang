use std::fmt::Display;

use gdlib::cclocallevels::gdobj::{
    GDObject, ItemCompareTrigger, ItemEditTrigger, ObjectProperties,
    structs::{CompareOp, Item, Op},
};

use crate::{
    core::{
        HandlerFn, HandlerReturn,
        error::{TasmError, TasmErrorType},
        flags::FlagValue,
        structs::{HandlerArgs, InstrType, TasmPrimitive, TasmValue},
    },
    instr::fns::*,
};

pub mod fns;

/// Length of 1 game tick in seconds.
pub const GROUP_SPAWN_DELAY: f32 = 0.0044;

/// Largest modifier magnitude that GD keeps. Since GD 2.2091, the modifiers of Item Edit and
/// Item Compare triggers are capped at +-1e9 when a level is loaded (they are still floats).
pub const MODIFIER_LIMIT: f32 = 1_000_000_000.0;

/// The modifiers of `objects` that GD would cap to [`MODIFIER_LIMIT`]: number operands and
/// `itemmod` of arithmetic instructions, and number operands and `lmod`/`rmod` of compares.
pub fn capped_modifiers(objects: &[GDObject]) -> Vec<f32> {
    let mut mods = vec![];
    for obj in objects {
        if let Some(edit) = ItemEditTrigger::from_object(obj) {
            mods.push(edit.modifier);
        } else if let Some(compare) = ItemCompareTrigger::from_object(obj) {
            mods.push(compare.lhs.modifier);
            mods.push(compare.rhs.modifier);
        }
    }
    mods.retain(|m| m.abs() > MODIFIER_LIMIT);
    mods
}

/// Warning text for modifiers returned by [`capped_modifiers`].
pub fn capped_modifier_warning(mods: &[f32]) -> String {
    let list = mods
        .iter()
        .map(|&m| format!("{}", m as f64)) // the exact value, not the shortest f32 form
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Modifier {list} is larger than 1e9 in magnitude. GD caps modifiers at +-1e9, so this instruction will not compute what it says."
    )
}

// convert a list of type identifiers into a slice
macro_rules! argset {
    (($($arg:ident),*) => $fn:ident) => {
        (&[ $(TasmPrimitive::$arg,)* ], $fn)
    };
}

/// This function exists as a placeholder for external symbols. Any instructions that use this function are to be resolved in the linking stage.
/// This function WILL PANIC when called. DO NOT call this in `tasm.handle_routines`.
pub fn placeholder_panic_fn(args: HandlerArgs) -> HandlerReturn {
    Err(TasmError {
        etype: TasmErrorType::InvalidInstruction,
        file: String::new(),
        routine: String::new(),
        line: Some(args.line),
        details: "Placeholder panic function was hit!".to_string(),
        errcode: -1,
        is_warn: false,
    })
}
pub const SPAWN_COMPARE_FLAGS: &[&str] = &[
    "ordered", "noremap", "lmod", "lmodop", "lmode", "rmod", "rmodop", "rmode", "delay", "tol",
];
pub const FORK_COMPARE_FLAGS: &[&str] = &[
    "tordered", "fordered", "tdelay", "fdelay", "tnoremap", "fnoremap", "lmod", "lmodop", "lmode",
    "rmod", "rmodop", "rmode", "tol",
];
pub const INSTANT_COMPARE_FLAGS: &[&str] =
    &["lmod", "lmodop", "lmode", "rmod", "rmodop", "rmode", "tol"];
pub const ARITHMETIC_FLAGS: &[&str] = &["itemmod", "resmode", "finmode", "op", "iter", "divmod"];

pub type HandlerAssoc = (&'static [TasmPrimitive], HandlerFn);
pub type Handlers = &'static [HandlerAssoc];

// -- utils -- \\

pub fn get_item_spec(item: &TasmValue) -> Option<Item> {
    match item {
        TasmValue::Counter(c) => Some(Item::Counter(*c)),
        TasmValue::Timer(t) => Some(Item::Timer(*t)),
        TasmValue::GDItem(i) => Some(*i),
        _ => None,
    }
}

/// Returns the value of the flag if it was given as a flag argument. Returns the `default` value if it was not passed.
fn get_flag_value(args: &HandlerArgs, ident: &str, default: FlagValue) -> FlagValue {
    match args.flag_by_ident.get(ident) {
        Some(flag) => flag.value.clone(),
        None => default,
    }
}

fn get_flag_value_opt(args: &HandlerArgs, ident: &str) -> Option<FlagValue> {
    args.flag_by_ident.get(ident).map(|f| f.value.clone())
}

fn flag_override<T>(item: &mut T, ident: &str, args: &HandlerArgs)
where
    FlagValue: Into<T>,
{
    if let Some(flag) = args.flag_by_ident.get(ident) {
        *item = flag.value.clone().into()
    }
}

// Below enums are created for integration with macro.

#[allow(non_camel_case_types)]
enum LowerOp {
    add,
    sub,
    mul,
    div,
    mov,
}
impl LowerOp {
    pub const fn to_op(&self) -> Op {
        match self {
            Self::add => Op::Add,
            Self::sub => Op::Sub,
            Self::mul => Op::Mul,
            Self::div => Op::Div,
            Self::mov => Op::Set,
        }
    }
}

#[allow(non_camel_case_types)]
enum LowerCompOp {
    eq,
    ne,
    le,
    leq,
    ge,
    geq,
}
impl LowerCompOp {
    pub const fn to_op(&self) -> CompareOp {
        match self {
            Self::eq => CompareOp::Equals,
            Self::ne => CompareOp::NotEquals,
            Self::le => CompareOp::Less,
            Self::leq => CompareOp::LessOrEquals,
            Self::ge => CompareOp::Greater,
            Self::geq => CompareOp::GreaterOrEquals,
        }
    }
}

/// Used to identify instructions instead of strings for consistency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InstrIdent {
    PERS,
    UNPERS,
    UNPERSALL,
    RPERSALL,
    DISPLAY,
    IOBLOCK,
    MOV,
    SPAWN,
    NOP,
    WAIT,
    WAITS,
    ADD,
    SUB,
    MUL,
    DIV,
    FLDIV,
    SE,
    SNE,
    SL,
    SLE,
    SG,
    SGE,
    FE,
    FNE,
    FL,
    FLE,
    FG,
    FGE,
    SRAND,
    FRAND,
    ISE,
    ISNE,
    ISL,
    ISLE,
    ISG,
    ISGE,
    IFE,
    IFNE,
    IFL,
    IFLE,
    IFG,
    IFGE,
    ISRAND,
    IFRAND,
    TSPAWN,
    TSTART,
    TSTOP,
    PAUSE,
    RESUME,
    KILL,
    TOGGLEON,
    TOGGLEOFF,
    RAW,
    RAWTRG,
    INSTCOLL,
    COLL,
    EVENT,
    // compiler directives
    IMPORT,
    IMPORTSTD,
    ALIAS,
}

impl InstrIdent {
    pub fn to_ident<S: AsRef<str>>(s: S) -> Option<Self> {
        match s.as_ref().to_ascii_uppercase().as_str() {
            "PERS" => Some(Self::PERS),
            "UNPERS" => Some(Self::UNPERS),
            "UNPERSALL" => Some(Self::UNPERSALL),
            "RPERSALL" => Some(Self::RPERSALL),
            "DISPLAY" => Some(Self::DISPLAY),
            "IOBLOCK" => Some(Self::IOBLOCK),
            "MOV" => Some(Self::MOV),
            "SPAWN" => Some(Self::SPAWN),
            "NOP" => Some(Self::NOP),
            "WAIT" => Some(Self::WAIT),
            "WAITS" => Some(Self::WAITS),
            "ADD" => Some(Self::ADD),
            "SUB" => Some(Self::SUB),
            "MUL" => Some(Self::MUL),
            "DIV" => Some(Self::DIV),
            "FLDIV" => Some(Self::FLDIV),
            "SE" => Some(Self::SE),
            "SNE" => Some(Self::SNE),
            "SL" => Some(Self::SL),
            "SLE" => Some(Self::SLE),
            "SG" => Some(Self::SG),
            "SGE" => Some(Self::SGE),
            "FE" => Some(Self::FE),
            "FNE" => Some(Self::FNE),
            "FL" => Some(Self::FL),
            "FLE" => Some(Self::FLE),
            "FG" => Some(Self::FG),
            "FGE" => Some(Self::FGE),
            "SRAND" => Some(Self::SRAND),
            "FRAND" => Some(Self::FRAND),
            "ISE" => Some(Self::ISE),
            "ISNE" => Some(Self::ISNE),
            "ISL" => Some(Self::ISL),
            "ISLE" => Some(Self::ISLE),
            "ISG" => Some(Self::ISG),
            "ISGE" => Some(Self::ISGE),
            "IFE" => Some(Self::IFE),
            "IFNE" => Some(Self::IFNE),
            "IFL" => Some(Self::IFL),
            "IFLE" => Some(Self::IFLE),
            "IFG" => Some(Self::IFG),
            "IFGE" => Some(Self::IFGE),
            "ISRAND" => Some(Self::ISRAND),
            "IFRAND" => Some(Self::IFRAND),
            "TSPAWN" => Some(Self::TSPAWN),
            "TSTART" => Some(Self::TSTART),
            "TSTOP" => Some(Self::TSTOP),
            "PAUSE" => Some(Self::PAUSE),
            "RESUME" => Some(Self::RESUME),
            "KILL" => Some(Self::KILL),
            "TOGGLEON" => Some(Self::TOGGLEON),
            "TOGGLEOFF" => Some(Self::TOGGLEOFF),
            "RAW" => Some(Self::RAW),
            "RAWTRG" => Some(Self::RAWTRG),
            "INSTCOLL" => Some(Self::INSTCOLL),
            "COLL" => Some(Self::COLL),
            "EVENT" => Some(Self::EVENT),
            _ => None,
        }
    }

    /// Whether this instruction is only allowed in the `_init` routine.
    pub fn is_init(&self) -> bool {
        match self {
            Self::DISPLAY
            | Self::IOBLOCK
            | Self::EVENT
            | Self::IMPORT
            | Self::IMPORTSTD
            | Self::ALIAS => true,
            Self::PERS
            | Self::UNPERS
            | Self::UNPERSALL
            | Self::RPERSALL
            | Self::MOV
            | Self::SPAWN
            | Self::NOP
            | Self::WAIT
            | Self::WAITS
            | Self::ADD
            | Self::SUB
            | Self::MUL
            | Self::DIV
            | Self::FLDIV
            | Self::SE
            | Self::SNE
            | Self::SL
            | Self::SLE
            | Self::SG
            | Self::SGE
            | Self::FE
            | Self::FNE
            | Self::FL
            | Self::FLE
            | Self::FG
            | Self::FGE
            | Self::SRAND
            | Self::FRAND
            | Self::ISE
            | Self::ISNE
            | Self::ISL
            | Self::ISLE
            | Self::ISG
            | Self::ISGE
            | Self::IFE
            | Self::IFNE
            | Self::IFL
            | Self::IFLE
            | Self::IFG
            | Self::IFGE
            | Self::ISRAND
            | Self::IFRAND
            | Self::TSPAWN
            | Self::TSTART
            | Self::TSTOP
            | Self::PAUSE
            | Self::RESUME
            | Self::KILL
            | Self::TOGGLEON
            | Self::TOGGLEOFF
            | Self::RAW
            | Self::RAWTRG
            | Self::INSTCOLL
            | Self::COLL => false,
        }
    }

    pub fn get_type(&self) -> InstrType {
        match self {
            Self::MOV | Self::ADD | Self::SUB | Self::MUL | Self::DIV | Self::FLDIV => {
                InstrType::Arithmetic
            }
            // EVENT is also exclusive to `_init`, but it counts as a process instruction
            Self::DISPLAY | Self::IOBLOCK | Self::IMPORT | Self::IMPORTSTD | Self::ALIAS => {
                InstrType::Init
            }
            Self::TSPAWN | Self::TSTART | Self::TSTOP => InstrType::Timer,
            Self::PERS
            | Self::UNPERS
            | Self::UNPERSALL
            | Self::RPERSALL
            | Self::RAW
            | Self::RAWTRG => InstrType::Misc,
            Self::SPAWN
            | Self::SE
            | Self::SNE
            | Self::SL
            | Self::SLE
            | Self::SG
            | Self::SGE
            | Self::FE
            | Self::FNE
            | Self::FL
            | Self::FLE
            | Self::FG
            | Self::FGE
            | Self::SRAND
            | Self::FRAND
            | Self::ISE
            | Self::ISNE
            | Self::ISL
            | Self::ISLE
            | Self::ISG
            | Self::ISGE
            | Self::IFE
            | Self::IFNE
            | Self::IFL
            | Self::IFLE
            | Self::IFG
            | Self::IFGE
            | Self::ISRAND
            | Self::IFRAND
            | Self::PAUSE
            | Self::RESUME
            | Self::KILL
            | Self::TOGGLEON
            | Self::TOGGLEOFF
            | Self::INSTCOLL
            | Self::COLL
            | Self::EVENT => InstrType::Process,
            Self::NOP | Self::WAIT | Self::WAITS => InstrType::Wait,
        }
    }

    /// Every overload of this instruction, with its handler.
    /// Compiler directives have none, since the lexer handles them by itself.
    pub fn argsets(&self) -> impl Iterator<Item = HandlerAssoc> {
        let argsets: Handlers = match self {
            Self::PERS => &[argset!((Item) => pers)],
            Self::UNPERS => &[argset!((Item) => unpers)],
            Self::UNPERSALL => &[argset!(() => unpersall)],
            Self::RPERSALL => &[argset!(() => rpersall)],
            Self::DISPLAY => &[argset!((Item) => display)],
            Self::IOBLOCK => &[argset!((Group, Int, String) => ioblock)],
            Self::MOV => &[
                argset!((Item, Number) => arithmetic_item_num_mov),
                argset!((Item, Item) => arithmetic_2items_mov),
            ],
            Self::SPAWN => &[argset!((Group) => spawn)],
            Self::NOP => &[argset!(() => nop)],
            Self::WAIT => &[argset!((Int) => wait)],
            Self::WAITS => &[argset!((Number) => waits)],
            Self::ADD => &[
                argset!((Item, Item) => arithmetic_2items_add),
                argset!((Item, Number) => arithmetic_item_num_add),
                argset!((Item, Item, Item) => arithmetic_3items_add),
            ],
            Self::SUB => &[
                argset!((Item, Item) => arithmetic_2items_sub),
                argset!((Item, Number) => arithmetic_item_num_sub),
                argset!((Item, Item, Item) => arithmetic_3items_sub),
            ],
            Self::MUL => &[
                argset!((Item, Item) => arithmetic_2items_mul),
                argset!((Item, Number) => arithmetic_item_num_mul),
                argset!((Item, Item, Item) => arithmetic_3items_mul),
                argset!((Item, Item, Number) => arithmetic_2items_num_mul),
            ],
            Self::DIV => &[
                argset!((Item, Item) => arithmetic_2items_div),
                argset!((Item, Number) => arithmetic_item_num_div),
                argset!((Item, Item, Item) => arithmetic_3items_div),
                argset!((Item, Item, Number) => arithmetic_2items_num_div),
            ],
            Self::FLDIV => &[
                argset!((Item, Item) => fldiv_2items),
                argset!((Item, Number) => fldiv_item_num),
                argset!((Item, Item, Item) => fldiv_3items),
                argset!((Item, Item, Number) => fldiv_2items_num),
            ],
            Self::SE => &[
                argset!((Group, Item, Item) => spawn_item_item_eq),
                argset!((Group, Item, Number) => spawn_item_num_eq),
            ],
            Self::SNE => &[
                argset!((Group, Item, Item) => spawn_item_item_ne),
                argset!((Group, Item, Number) => spawn_item_num_ne),
            ],
            Self::SL => &[
                argset!((Group, Item, Item) => spawn_item_item_le),
                argset!((Group, Item, Number) => spawn_item_num_le),
            ],
            Self::SLE => &[
                argset!((Group, Item, Item) => spawn_item_item_leq),
                argset!((Group, Item, Number) => spawn_item_num_leq),
            ],
            Self::SG => &[
                argset!((Group, Item, Item) => spawn_item_item_ge),
                argset!((Group, Item, Number) => spawn_item_num_ge),
            ],
            Self::SGE => &[
                argset!((Group, Item, Item) => spawn_item_item_geq),
                argset!((Group, Item, Number) => spawn_item_num_geq),
            ],
            Self::FE => &[
                argset!((Group, Group, Item, Item) => fork_item_item_eq),
                argset!((Group, Group, Item, Number) => fork_item_num_eq),
            ],
            Self::FNE => &[
                argset!((Group, Group, Item, Item) => fork_item_item_ne),
                argset!((Group, Group, Item, Number) => fork_item_num_ne),
            ],
            Self::FL => &[
                argset!((Group, Group, Item, Item) => fork_item_item_le),
                argset!((Group, Group, Item, Number) => fork_item_num_le),
            ],
            Self::FLE => &[
                argset!((Group, Group, Item, Item) => fork_item_item_leq),
                argset!((Group, Group, Item, Number) => fork_item_num_leq),
            ],
            Self::FG => &[
                argset!((Group, Group, Item, Item) => fork_item_item_ge),
                argset!((Group, Group, Item, Number) => fork_item_num_ge),
            ],
            Self::FGE => &[
                argset!((Group, Group, Item, Item) => fork_item_item_geq),
                argset!((Group, Group, Item, Number) => fork_item_num_geq),
            ],
            Self::SRAND => &[argset!((Group, Number) => spawn_random)],
            Self::FRAND => &[argset!((Group, Group, Number) => fork_random)],
            Self::ISE => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_eq),
                argset!((Group, Item, Number) => instant_spawn_item_num_eq),
            ],
            Self::ISNE => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_ne),
                argset!((Group, Item, Number) => instant_spawn_item_num_ne),
            ],
            Self::ISL => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_le),
                argset!((Group, Item, Number) => instant_spawn_item_num_le),
            ],
            Self::ISLE => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_leq),
                argset!((Group, Item, Number) => instant_spawn_item_num_leq),
            ],
            Self::ISG => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_ge),
                argset!((Group, Item, Number) => instant_spawn_item_num_ge),
            ],
            Self::ISGE => &[
                argset!((Group, Item, Item) => instant_spawn_item_item_geq),
                argset!((Group, Item, Number) => instant_spawn_item_num_geq),
            ],
            Self::IFE => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_eq),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_eq),
            ],
            Self::IFNE => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_ne),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_ne),
            ],
            Self::IFL => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_le),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_le),
            ],
            Self::IFLE => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_leq),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_leq),
            ],
            Self::IFG => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_ge),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_ge),
            ],
            Self::IFGE => &[
                argset!((Group, Group, Item, Item) => instant_fork_item_item_geq),
                argset!((Group, Group, Item, Number) => instant_fork_item_num_geq),
            ],
            Self::ISRAND => &[argset!((Group, Number) => instant_spawn_random)],
            Self::IFRAND => &[argset!((Group, Group, Number) => instant_fork_random)],
            Self::TSPAWN => &[argset!((Group, Timer, Number, Number) => tspawn)],
            Self::TSTART => &[argset!((Timer) => tstart)],
            Self::TSTOP => &[argset!((Timer) => tstop)],
            Self::PAUSE => &[argset!((Group) => pause)],
            Self::RESUME => &[argset!((Group) => resume)],
            Self::KILL => &[argset!((Group) => stop)],
            Self::TOGGLEON => &[argset!((Group) => ton)],
            Self::TOGGLEOFF => &[argset!((Group) => toff)],
            Self::RAW => &[argset!((String) => raw_objs)],
            Self::RAWTRG => &[argset!((String) => raw_trigger)],
            Self::INSTCOLL => &[argset!((Group, Group, CollBlock, CollBlock) => instcoll)],
            Self::COLL => &[argset!((Group, CollBlock, CollBlock) => coll)],
            Self::EVENT => &[argset!((Group, Int) => event)],
            Self::IMPORT | Self::IMPORTSTD | Self::ALIAS => &[],
        };
        argsets.iter().copied()
    }

    /// The flags that this instruction reads.
    pub fn flags(&self) -> &'static [&'static str] {
        match self {
            Self::MOV | Self::ADD | Self::SUB | Self::MUL | Self::DIV | Self::FLDIV => {
                ARITHMETIC_FLAGS
            }
            Self::SE | Self::SNE | Self::SL | Self::SLE | Self::SG | Self::SGE => {
                SPAWN_COMPARE_FLAGS
            }
            Self::FE | Self::FNE | Self::FL | Self::FLE | Self::FG | Self::FGE => {
                FORK_COMPARE_FLAGS
            }
            Self::ISE
            | Self::ISNE
            | Self::ISL
            | Self::ISLE
            | Self::ISG
            | Self::ISGE
            | Self::IFE
            | Self::IFNE
            | Self::IFL
            | Self::IFLE
            | Self::IFG
            | Self::IFGE => INSTANT_COMPARE_FLAGS,
            Self::IOBLOCK => &["ordered"],
            Self::SPAWN => &["ordered", "noremap", "remap", "delay"],
            Self::SRAND => &["ordered", "noremap", "delay"],
            Self::FRAND => &[
                "lordered", "rordered", "ldelay", "rdelay", "lnoremap", "rnoremap",
            ],
            Self::TSPAWN => &["tstop", "tmod", "tpaused", "nover"],
            Self::COLL => &["nospawn", "onexit"],
            Self::EVENT => &["extra1", "extra2"],
            Self::PERS
            | Self::UNPERS
            | Self::UNPERSALL
            | Self::RPERSALL
            | Self::DISPLAY
            | Self::NOP
            | Self::WAIT
            | Self::WAITS
            | Self::ISRAND
            | Self::IFRAND
            | Self::TSTART
            | Self::TSTOP
            | Self::PAUSE
            | Self::RESUME
            | Self::KILL
            | Self::TOGGLEON
            | Self::TOGGLEOFF
            | Self::RAW
            | Self::RAWTRG
            | Self::INSTCOLL
            | Self::IMPORT
            | Self::IMPORTSTD
            | Self::ALIAS => &[],
        }
    }
}

impl Display for InstrIdent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
