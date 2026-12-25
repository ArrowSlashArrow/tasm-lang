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

const fn concat_flags<const N: usize>(
    a: &'static [&'static str],
    b: &'static [&'static str],
) -> [&'static str; N] {
    assert!(N == a.len() + b.len());
    let mut out = [""; N];
    let mut idx = 0;
    while idx < N {
        out[idx] = if idx < a.len() {
            a[idx]
        } else {
            b[idx - a.len()]
        };
        idx += 1;
    }
    out
}

macro_rules! ccflags {
    ($a:tt + $b:expr) => {
        &concat_flags::<{ $a.len() + $b.len() }>($a, $b)
    };
}

// every instruction has these
pub const BASE: &[&str] = &["groups"];

pub const SPAWN_COMPARE_FLAGS: &[&str] = ccflags!(
    BASE + &[
        "ordered", "noremap", "lmod", "lmodop", "lmode", "rmod", "rmodop", "rmode", "delay", "tol",
    ]
);

pub const FORK_COMPARE_FLAGS: &[&str] = ccflags!(
    BASE + &[
        "tordered", "fordered", "tdelay", "fdelay", "tnoremap", "fnoremap", "lmod", "lmodop",
        "lmode", "rmod", "rmodop", "rmode", "tol",
    ]
);
pub const INSTANT_COMPARE_FLAGS: &[&str] =
    ccflags!(BASE + &["lmod", "lmodop", "lmode", "rmod", "rmodop", "rmode", "tol"]);
pub const ARITHMETIC_FLAGS: &[&str] =
    ccflags!(BASE + &["itemmod", "resmode", "finmode", "op", "iter", "divmod"]);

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

/// Generates [`InstrIdent`] and its lookups from one table, with a row per instruction:
/// `NAME => (is init, argsets, instr type, flags)`. The name is also the mnemonic.
macro_rules! instructions {
    ($($name:ident => ($init:expr, $argsets:expr, $itype:expr, $flags:expr $(,)?)),* $(,)?) => {
        /// Used to identify instructions instead of strings for consistency.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum InstrIdent {
            $($name,)*
        }

        impl InstrIdent {
            /// Every instruction, in the order of the table.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// The instruction with this mnemonic, in any case.
            pub fn to_ident<S: AsRef<str>>(s: S) -> Option<Self> {
                match s.as_ref().to_ascii_uppercase().as_str() {
                    $(stringify!($name) => Some(Self::$name),)*
                    _ => None,
                }
            }

            /// The mnemonic, in upper case.
            pub fn static_ident(&self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name),)*
                }
            }

            /// Whether this instruction is only allowed in the `_init` routine.
            pub fn is_init(&self) -> bool {
                match self {
                    $(Self::$name => $init,)*
                }
            }

            pub fn get_type(&self) -> InstrType {
                match self {
                    $(Self::$name => $itype,)*
                }
            }

            /// Every overload of this instruction, with its handler.
            /// Compiler directives have none, since the lexer handles them by itself.
            pub fn argsets(&self) -> impl Iterator<Item = HandlerAssoc> {
                let argsets: Handlers = match self {
                    $(Self::$name => $argsets,)*
                };
                argsets.iter().copied()
            }

            /// The flags that this instruction reads.
            pub fn flags(&self) -> &'static [&'static str] {
                match self {
                    $(Self::$name => $flags,)*
                }
            }
        }
    };
}

// NAME => (is init, argsets, instr type, flags)
instructions! {
    PERS => (false, &[argset!((Item) => pers)], InstrType::Misc, &[]),
    UNPERS => (false, &[argset!((Item) => unpers)], InstrType::Misc, &[]),
    UNPERSALL => (false, &[argset!(() => unpersall)], InstrType::Misc, &[]),
    RPERSALL => (false, &[argset!(() => rpersall)], InstrType::Misc, &[]),
    // if an instruction can only go in the _init routine, it **MUST** be designated that.
    DISPLAY => (true, &[argset!((Item) => display)], InstrType::Init, &[]),
    IOBLOCK => (true, &[argset!((Group, Int, String) => ioblock)], InstrType::Init, &["ordered"]),
    MOV => (
        false,
        &[
            argset!((Item, Number) => arithmetic_item_num_mov),
            argset!((Item, Item) => arithmetic_2items_mov),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    SPAWN => (
        false,
        &[argset!((Group) => spawn)],
        InstrType::Process,
        &["ordered", "noremap", "remap", "delay"],
    ),
    NOP => (false, &[argset!(() => nop)], InstrType::Wait, &[]),
    WAIT => (false, &[argset!((Int) => wait)], InstrType::Wait, &[]),
    WAITS => (false, &[argset!((Number) => waits)], InstrType::Wait, &[]),
    ADD => (
        false,
        &[
            argset!((Item, Item) => arithmetic_2items_add),
            argset!((Item, Number) => arithmetic_item_num_add),
            argset!((Item, Item, Item) => arithmetic_3items_add),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    SUB => (
        false,
        &[
            argset!((Item, Item) => arithmetic_2items_sub),
            argset!((Item, Number) => arithmetic_item_num_sub),
            argset!((Item, Item, Item) => arithmetic_3items_sub),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    MUL => (
        false,
        &[
            argset!((Item, Item) => arithmetic_2items_mul),
            argset!((Item, Number) => arithmetic_item_num_mul),
            argset!((Item, Item, Item) => arithmetic_3items_mul),
            argset!((Item, Item, Number) => arithmetic_2items_num_mul),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    DIV => (
        false,
        &[
            argset!((Item, Item) => arithmetic_2items_div),
            argset!((Item, Number) => arithmetic_item_num_div),
            argset!((Item, Item, Item) => arithmetic_3items_div),
            argset!((Item, Item, Number) => arithmetic_2items_num_div),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    FLDIV => (
        false,
        &[
            argset!((Item, Item) => fldiv_2items),
            argset!((Item, Number) => fldiv_item_num),
            argset!((Item, Item, Item) => fldiv_3items),
            argset!((Item, Item, Number) => fldiv_2items_num),
        ],
        InstrType::Arithmetic,
        ARITHMETIC_FLAGS,
    ),
    SE => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_eq),
            argset!((Group, Item, Number) => spawn_item_num_eq),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    SNE => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_ne),
            argset!((Group, Item, Number) => spawn_item_num_ne),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    SL => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_le),
            argset!((Group, Item, Number) => spawn_item_num_le),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    SLE => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_leq),
            argset!((Group, Item, Number) => spawn_item_num_leq),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    SG => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_ge),
            argset!((Group, Item, Number) => spawn_item_num_ge),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    SGE => (
        false,
        &[
            argset!((Group, Item, Item) => spawn_item_item_geq),
            argset!((Group, Item, Number) => spawn_item_num_geq),
        ],
        InstrType::Process,
        SPAWN_COMPARE_FLAGS,
    ),
    FE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_eq),
            argset!((Group, Group, Item, Number) => fork_item_num_eq),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    FNE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_ne),
            argset!((Group, Group, Item, Number) => fork_item_num_ne),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    FL => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_le),
            argset!((Group, Group, Item, Number) => fork_item_num_le),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    FLE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_leq),
            argset!((Group, Group, Item, Number) => fork_item_num_leq),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    FG => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_ge),
            argset!((Group, Group, Item, Number) => fork_item_num_ge),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    FGE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => fork_item_item_geq),
            argset!((Group, Group, Item, Number) => fork_item_num_geq),
        ],
        InstrType::Process,
        FORK_COMPARE_FLAGS,
    ),
    SRAND => (
        false,
        &[argset!((Group, Number) => spawn_random)],
        InstrType::Process,
        &["ordered", "noremap", "delay"],
    ),
    FRAND => (
        false,
        &[argset!((Group, Group, Number) => fork_random)],
        InstrType::Process,
        &["lordered", "rordered", "ldelay", "rdelay", "lnoremap", "rnoremap"],
    ),
    ISE => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_eq),
            argset!((Group, Item, Number) => instant_spawn_item_num_eq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISNE => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_ne),
            argset!((Group, Item, Number) => instant_spawn_item_num_ne),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISL => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_le),
            argset!((Group, Item, Number) => instant_spawn_item_num_le),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISLE => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_leq),
            argset!((Group, Item, Number) => instant_spawn_item_num_leq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISG => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_ge),
            argset!((Group, Item, Number) => instant_spawn_item_num_ge),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISGE => (
        false,
        &[
            argset!((Group, Item, Item) => instant_spawn_item_item_geq),
            argset!((Group, Item, Number) => instant_spawn_item_num_geq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_eq),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_eq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFNE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_ne),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_ne),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFL => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_le),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_le),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFLE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_leq),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_leq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFG => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_ge),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_ge),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    IFGE => (
        false,
        &[
            argset!((Group, Group, Item, Item) => instant_fork_item_item_geq),
            argset!((Group, Group, Item, Number) => instant_fork_item_num_geq),
        ],
        InstrType::Process,
        INSTANT_COMPARE_FLAGS,
    ),
    ISRAND => (false, &[argset!((Group, Number) => instant_spawn_random)], InstrType::Process, &[]),
    IFRAND => (
        false,
        &[argset!((Group, Group, Number) => instant_fork_random)],
        InstrType::Process,
        &[],
    ),
    TSPAWN => (
        false,
        &[argset!((Group, Timer, Number, Number) => tspawn)],
        InstrType::Timer,
        &["tstop", "tmod", "tpaused", "nover"],
    ),
    TSTART => (false, &[argset!((Timer) => tstart)], InstrType::Timer, &[]),
    TSTOP => (false, &[argset!((Timer) => tstop)], InstrType::Timer, &[]),
    PAUSE => (false, &[argset!((Group) => pause)], InstrType::Process, &[]),
    RESUME => (false, &[argset!((Group) => resume)], InstrType::Process, &[]),
    KILL => (false, &[argset!((Group) => stop)], InstrType::Process, &[]),
    TOGGLEON => (false, &[argset!((Group) => ton)], InstrType::Process, &[]),
    TOGGLEOFF => (false, &[argset!((Group) => toff)], InstrType::Process, &[]),
    INCLUDE => (true, &[argset!((String) => raw_objs)], InstrType::Misc, &[]),
    RAW => (false, &[argset!((String) => raw_objs)], InstrType::Misc, &[]),
    RAWTRG => (false, &[argset!((String) => raw_trigger)], InstrType::Misc, &[]),
    // instant collision check between two hitboxes. spawns first group if colliding, spawns second if not
    INSTCOLL => (
        false,
        &[argset!((Group, Group, CollBlock, CollBlock) => instcoll)],
        InstrType::Process,
        &[],
    ),
    // collision event listener
    COLL => (
        false,
        &[argset!((Group, CollBlock, CollBlock) => coll)],
        InstrType::Process,
        &["nospawn", "onexit"],
    ),
    // event listener. EVENT is also exclusive to `_init`, but it counts as a process instruction
    EVENT => (true, &[argset!((Group, Int) => event)], InstrType::Process, &["extra1", "extra2"]),
    // compiler directives: the lexer handles these by itself, so they have no argsets or flags
    IMPORT => (true, &[], InstrType::Init, &[]),
    IMPORTSTD => (true, &[], InstrType::Init, &[]),
    ALIAS => (true, &[], InstrType::Init, &[]),
}

impl Display for InstrIdent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
