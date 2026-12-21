use core::{error::Error, fmt::Display};

pub const ERROR_DOCS: &[&str] = &[
    "", // there is no error "0"
    "E0001: Program uses more groups than are given. 

    GD gives us a certain amount of groups in total to work with for the entire level. 
If the program exceeds this limit due to too many routines or instructions with overhead, 
this error will be tripped.

As of GD 2.2091, this limit is 9,999 groups.",
    // deprecated
    "E0002: instruction does not have an entry in INSTR_SPEC!
    
This instruction was not found in the instruction definition table, so it is an invalid
instruction identifier. Very similar to E0025",
    "E0003: Dict flag was not closed
    
This error is emitted when a flag of the dictionary type was used with a closing brace.

Example:

    spawn group     | remap: { 50 = 51      ; error: missing {",
"E0004: Cannot overwrite value of counter.

This error is emitted when there is an instruction in the program that tries to write to 
an unwritable counter. There are two items in GD which you cannot write to: the MainTime 
timer and the Attempts counter. It is not possible to write to these because that option 
is not given in the ItemEdit trigger. These two items are used by the game to keep track 
of consistent in-level variables.",
    "E0005: IMPORT argument is not a valid file path

This error is emitted if the lexer tries to import a file that does not exist
or probes an invalid filepath. The filepath for IMPORT/IMPORTSTD must parse to a string
and must point to a valid filepath.
    
Example:

    import 5        ; error, since 5 is a number and not a string
    
Note - If you are trying to import a file that has such a name that will not be parsed
to a string, escape it with a `\\`. Refer to the module by its actual, unescaped name
when using it in your code.

Example:
    
_init:
    import \\5
    
_start:
    add c1, 5::five         ; works",
"E0006: Cannot wait a negative number of ticks.

This error is emitted if the argument is negative for either WAIT or WAITS.
The following code will throw an error:

routine:
    WAIT -10    ; error: cannot wait -10 ticks
    WAITS -10   ; error: cannot wait -10 seconds",
    "E0007: Token not in routine
    
Token is not in a routine and will be ignored by the lexer.

Any lines not under a routine is not part of any routine and is skipped anyway.
Example:

    add c1, 1   ; ignored
_start:
    add c1, 1   ; not ignored",
    "E0008: Routine cannot be named ...: not a string

This routine has an invalid name and cannot be called it. If this were allowed,
routines with bad identifiers could never be referenced.

For example, a routine called `t1` can never be called, because `t1` is always
parsed as Timer(1). The following code, though it looks like it should work,
will throw an error:

_start:
    spawn t1        ; error: cannot spawn a timer
    
t1:
    ; do something
    add c1, 1

To avoid any confusion, a routine will cause an error to be thrown if it cannot 
be parsed as a string, which means it does not get parsed to any other type.",
    "E0009: flag was already declared for this instruction
    
Instructions cannot declare a flag twice:

    mov c1, 2   | itemmod:2 itemmod:3       ; which one does the user want?",
    "E0010: Cannot encode float at full precision
    
A float was used in an instruction that is too precise for GD to parse properly.
This is acceptable if the level is not touched in the editor even once after
the level is imported into GD, but is a problem as these floats will be corrupted
when GD saves the level.

This happens because GD saves floats at a maximum of 6 sigfigs of precision:
* 123456 is saved as 123456
* 1234567 is saved as 1.23457e6 (last digit is lost!)

This is a problem that affects items:

    mov c1, 123456789

Here, the second argument would not be saved at full precision which causes an
inaccurate value to be loaded to c1. Depending on the program, this could be a 
serious problem.
",
    "E0011: No entry point found in file.

This error is emitted when the compiler can't find the _start routine. If this routine 
was intentionally omitted, this error can be silenced with --no-entry-point.",
    "E0012: Instruction <instruction> must only have X arguments: <arguments>.
    
This error is emitted if the number of arguments for an instruction are incorrect. 
This specific error only exists for IMPORT and ALIAS due to the way they are handled.",
    "E0013: Cannot override existing alias.
    
This error is emitted if there are two or more ALIAS instructions that try to define a value
for a single alias. Since aliases are immutable, they cannot have more than one value.",
    "E0014: Cannot override default alias.
    
This error is emitted if there is an ALIAS instruction that tries to define a value 
for a built-in alias such as (but not limited to) POINTS, ATTEMPTS, or MAINTIME.",
    "E0015: Bad alias identifier.
    
This error is emitted if an alias is given an identifier that was parsed as anything 
other than a string. This prevents aliases from being named as groups or routine identifiers.",
    "E0016: Got a 0-length string. Perhaps there is a trailing comma.
    
This error is emitted when the compiler parses a value to an empty string: \"\". 
Usually this is unintentional and happens when there is a trailing comma at the end 
of the line, causing the compiler to parse an extra string argument, which may trip E0027.",
    "E0017: Item/group must be within the range [1, 9999].
    
This error is emitted if a counter/timer has an invalid ID.",
    "E0018: Instruction does not support flag.
    
A flag was passed to an instruction that does not accept it. For example, passing `remap` to
an arithmetic instruction is not allowed, since arithmetic instructions don't take the `remap` flag.",
    "E0019: Event ID is not a valid event ID.
    
The event ID given is a valid integer but does not correspond to a known GD event.
See https://docs.rs/gdlib/latest/gdlib/cclocallevels/gdobj/structs/enum.Event.html for a list
of all event IDs.",
    "E0020: Could not parse hexadecimal number.
    
This error is emitted if the compiler tries to parse an invalid hexadecimal value.",
    "E0021: Bad flag arguments.

This error is emitted if there is more than one pipe | in an instruction line. This character
is used to denote that flag arguments follow it on this line. In TASM, only one pipe is used
to denote this.",
    "E0022: ---",
    "E0023: Cannot define an alias outside of the init routine.

The ALIAS instruction is an instruction for the compiler and less so for the program.
It is used to name constant magic values once, hence it is init-exclusive.",
    "E0024: Failed to parse instruction: invalid argset.
    
This error is emitted when an instruction argument has an invalid value. See E0016-E0020.",
    "E0025: Unrecognized instruction.
    
This error is emitted if the compiler encounters and unknown instruction identifier. This may
happen when using an old compiler for newer TASM.",
    "E0026: Instruction is not allowed in routine because it is exclusive to the initialiser routine.
    
This error is emitted when an init-exclusive instruction is used in any routine other than the _init routine.",
    "E0027: Instruction has no argument handler for the argset.
    
This error is emitted when a set of arguments is parsed successfully but no handler for this specific 
set of arguments can be found for the instruction.",
    "E0028: Routine was already declared on a previous line.
    
This error is emitted if two or more routines with the same name are defined in a program.",
    "E0029: Bad token.
    
This error is emitted when the compiler finds an unindented string that is also not a routine 
identifier or comment. A valid routine identifier must contain valid ASCII but no spaces.",
    "E0030: Bad flag.
    
This error is emitted if a flag does not have a value - specifically, a colon to split the 
flag's identifier and its value.",
    "E0031: Unrecognized flag.
    
This error is emitted if a flag is used that is not one of the supported TASM flags.",
    "E0032: Unable to parse flag with value and type.
    
This error is emitted if a flag has a bad value",
    "E0033: Cannot spawn _init routine.
    
This error is emitted if an instruction may spawn the _init routine.
Due to the way the _init routine works - that being that it is for setup instructions which 
are not necessarily replicatable (for example, defining an alias) - it is not meant to be
processed more than once at the beginning, and is therefore prevented from being spawned.",
    "E0034: Cannot import a module outside of the init routine.
    
Module imports are a setup action only allowed in the _init routine.",
    "E0035: Unable to find module::symbol
    
This error is emitted when an external symbol is referenced with mod::symbol syntax but
the linker can't find the routine in the imported module. This indicates that either
the symbol does not exist or its name was mistyped.",
    "E0036: Unable to find module::routine
    
This error is emitted when a routine is parsed and the linker tries to find all the other 
routines it references, except it can't one of those routines. This error happens only
when the linker tries to resolve an imported symbol. Similar to E0035.",
    "E0037: Unable to find module::routine
    
This error is emitted when a routine is parsed and the linker tries to find all the other 
routines it references, except it can't one of those routines. This error happens only
when the linker tries to resolve a symbol in the same file as the routine it is probing. 
Similar to E0035.",
    "E0038: Unable to find module.
    
This error is emitted when a module is imported via the IMPORT command but the linker
can't find the module, usually because the module was not imported. 
Arguments to the IMPORT command must be paths relative to the module that is importing 
the dependency.",
    "E0039: Unable to find dependency.
    
This error is emitted during post-link processing when the linker tries to resolve an
unparsed dictionary flag entry that is an external symbol, however it cannot find the
module to which the symbol points.",
    "E0040: Could not find external symbol.
    
This error is emitted during post-link processing when the linker tries to resolve an
unparsed dictionary flag entry that is an external symbol, however it cannot find the
routine/alias to which the symbol points.",
    "E0041: Invalid external alias dict value.
    
This error is emitted during post-link processing when the linker tries to resolve an
unparsed dictionary flag entry as an integer, however it cannot due to the value not 
being a value integer.",
    "E0042: Instruction has no argument handler for the argset
    
The linker encountered an instruction with an invalid argset during post-link processing.
This error is only tripped if the instruction has a bad argset and is in a routine
in a library file that is only referenced in a flag in the same library file.",
    "E0043: Unable to resolve path for module
    
The linker was not able to resolve an imported module's path. Similar to E0038, but 
tends to occur rarely and on niche edge cases.",
    "E0044: ---",
    "E0045: Circular dependency between modules
    
The linker encountered a module which indirectly imports itself through another module.
This happens if module A imports module B, which also imports module A.",
    "E0046: Alias has the same name as a routine.

An alias and a routine in the same file must not share a name. The routine takes
precedence: the alias is not defined, and the name keeps referring to the routine.
Rename either the alias or the routine. Names in different modules do not collide,
since external symbols are always written as `module::name`.",
    "E0047: Routine has no instructions.

A routine that has no instructions is skipped: it gets no group and places no objects,
so it can't be spawned, branched to or remapped. To use a routine as a target that does
nothing, give it a single `nop`.",
    "E0048 (warning): Modifier is larger than 1e9.

Since GD 2.2091, the modifier of every Item Edit and Item Compare trigger is capped at
-1,000,000,000 to 1,000,000,000 when the level is loaded. This affects number operands
(`mov c1, 5000000000`, `div t1, 4294967296`), the `itemmod` flag, the number operand of
compares and their `lmod`/`rmod` flags. The program still compiles, but GD uses +-1e9
instead of the value written. Split the operation into several steps, for example divide
by 65536 twice instead of by 4294967296 once.",
    "E0049 (warning): Remap also remaps a group used by the spawned routine.

GD applies a spawn trigger's remap to every type of ID: `remap: {t3 = t10}` remaps timer 3,
but also counter 3 and group 3. This warning is emitted when a remap key is written as an
item (like `t3` or `c1`) and the same number is a group that the spawned routine, or a
routine it spawns, uses. That group is then replaced by the remap's target, so a routine
is never spawned or a different object is affected.

This is easy to hit with library routines: after unused routines are dropped, the linked
routines get consecutive groups right after the main module's, which often match the low
IDs used to pass arguments. Check the groups with `tasmc -l`, and pass arguments through
IDs that no spawned routine uses as a group, or copy the result after the spawn instead
of remapping it. Remap keys written as plain numbers or groups are not checked, since
those are often meant to remap groups.",
    "E0050: Cannot reference an imported routine by external alias
    
Spawning an external routine that was referenced by an external alias is not allowed:

; main.tasm
_init:
    import lib
    
_start:
    spawn lib::runner
    
; lib.tasm
_init:
    import lib2
    alias runner, lib2::helper  ; not allowed.
    
This is a bad practice that would lead to recursive import resolution, when the smarter
thing is to just import the library that needs to be spawned, since all items of a
module are accessible by any other module:

; main.tasm
_init:
    import lib2

_start:
    spawn lib2::helper",
    "E0051: Cannot detect collision between hitboxes.
    
This error is emitted when a pair of hitboxes not representible in a collision 
trigger (or instant collision trigger, depending on the instruction) is passed
to a COLL instruction.",
    "E0052: Couldn't read file.

A module (the main file or an imported one) exists but could not be read, for example
because it isn't valid UTF-8 or the compiler isn't allowed to open it. The message
includes the reason given by the operating system.",
    "E0053: Two different modules are imported under the same name.

A module is referred to by the name it is imported as: its file name, so `util` for
`import lib/util`, or the name given with `import lib/util as name` (also written
`import lib/util, name`). Within one module, a name can only refer to one file, so
`import d1/util` and `import d2/util` in the same file can't both be used as `util`.
Import one of them under another name:

    import d1/util
    import d2/util as util2

Importing the same file twice under one name (`import util` and `import ./util`) is
allowed. Names only need to be unique within a module: two different modules may each
import a different file as `util`.",
    "E0054: Invalid module name.

The name given in `import path as name` (or `import path, name`) is used before `::` to
refer to the module, so it must not be empty or contain whitespace, `,`, `:`, `/` or `\\`.",
    "E0055: Invalid ExtraID2 value
    
An unexpected value was given for the extra2 flag in an EVENT instruction.

ExtraID2 can only be 0 (representing both players), 1 (player 1) or 2 (player 2).

See https://docs.rs/gdlib/latest/gdlib/cclocallevels/gdobj/structs/enum.ExtraID2.html for more info."
];

/// Representative of TASM high-level lexer, parser, and logic errors.
///
/// - `type`: the type of error. Refer to `TasmErrorType` for more info.
/// - `file`: the file in which the error occurred. This is typically the source file being compiled.
///     - In the future, this could also include modules and imported files.
/// - `routine`: the routine in which the error occurred. This is typically the current routine being compiled.
/// - `line`: the line number in which the error occurred. This is typically the line number in the source file being compiled. 0 if the error does not use a line (like `ExceedsGroupLimit`).
/// - `details`: a detailed message about the error. This is typically a human-readable message that provides more information about the error.
#[derive(Debug, Clone)]
pub struct TasmError {
    pub etype: TasmErrorType,
    pub file: String,
    pub routine: String,     // routine (helps with navigation)
    pub line: Option<usize>, // some errors are global for a file (like ExceedsGroupLimit)
    pub details: String,     // details msg
    // this is necessary to differentiate between different kinds of the same error type
    pub errcode: i32,  // unique code for a specific error
    pub is_warn: bool, // type of err that does not prevent compilation
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum TasmErrorType {
    InvalidInstruction,
    InvalidAssignment,
    InvalidWaitAmount,
    InvalidIdentifier,
    InvalidAlias,
    BadID,
    BadToken,
    BadFlag,
    BadHexLiteral,
    NoEntryPoint,
    ExceedsGroupLimit,
    InitRoutineSpawnError,
    MultipleAliasDefinitions,
    AliasRoutineCollision,
    EmptyRoutineReference,
    ModifierExceedsLimit,
    RemappedGroup,
    MultipleRoutineDefinitions,
    NonInitAliasDefinition,
    NonInitImport,
    TrailingComma,
    TooMuchPrecision,
    AliasToImportedRoutine,
    RoutineNotLinked,
    CircularDependency,
    IoError,
    ModuleNotFound,
    AmbiguousImport,
}

impl Error for TasmError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}

impl Display for TasmError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // bind fields to variables for nicer macros
        let file = self.file.trim_start_matches(r"\\?\");
        let ecode = self.errcode;
        let etype = self.etype;
        let msg = &self.details;
        let warn = if self.is_warn { "warning: " } else { "" };
        // optional
        let r = &self.routine;
        let ln = self.line.unwrap_or(0) + 1; // line + 1 to match the visual index, e.g. line 0 appears as line 1 in most editors
        match self.line {
            Some(_) => write!(f, "{warn}{file} @ {r}:{ln} [E{ecode:0>4}] {etype:?}: {msg}"),
            None => write!(f, "{warn}{file} [E{ecode:0>4}] {etype:?}: {msg}"),
        }
    }
}

/// Low-level temporary error type used for internal handling.
#[derive(Debug)]
pub enum ParseErrorType {
    BadID,
    TrailingComma,
    BadHexLiteral,
}

impl From<ParseErrorType> for TasmErrorType {
    fn from(value: ParseErrorType) -> Self {
        match value {
            ParseErrorType::BadID => TasmErrorType::BadID,
            ParseErrorType::BadHexLiteral => TasmErrorType::BadHexLiteral,
            ParseErrorType::TrailingComma => TasmErrorType::TrailingComma,
        }
    }
}
