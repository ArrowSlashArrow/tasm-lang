use gdlib::cclocallevels::{
    gdlevel::GDLevel,
    gdobj::{
        GDObject, TextObject,
        meta::GDObjConfig,
        structs::{GDValue, ItemType},
    },
};

use crate::{
    core::{
        consts::{ENTRY_POINT, GROUP_LIMIT, INIT_ROUTINE},
        error::{TasmError, TasmErrorType},
        flags::get_universal_flag_handler,
        structs::{HandlerArgs, HandlerData, InstrType, Instruction, Routine, Tasm, TasmValue},
    },
    instr::{BASE, capped_modifier_warning, capped_modifiers, fns::ioblock, get_item_spec},
};

extern crate alloc;
use std::collections::HashMap;

pub mod consts {
    pub const ENTRY_POINT: &str = "_start";
    pub const INIT_ROUTINE: &str = "_init";
    pub const GROUP_LIMIT: i16 = 9_999;
    /// Width of a space in units, in release and debug mode.
    pub const RELEASE_SPACING: f32 = 1.0;
    pub const DEBUG_SPACING: f32 = 30.0;
}
pub mod error;
pub mod flags;
pub mod structs;
pub mod watcher;

pub type HandlerReturn = Result<HandlerData, TasmError>;
pub type HandlerFn = for<'a> fn(HandlerArgs<'a>) -> HandlerReturn;

#[macro_export]
macro_rules!verbose_log{($this:expr,$($arg:tt)*)=>{if$this.logs_enabled{println!($($arg)*);}};}

#[macro_export]
macro_rules! log {
    ($on:expr, err $($t:tt)*) => {
        if $on {
            eprintln!($($t)*);
        }
    };
    ($on:expr, $($t:tt)*) => {
        if $on {
            println!($($t)*);
        }
    };
}

impl Tasm {
    // pub fn handle_routines(
    //     &mut self,
    //     level_name: &str,
    //     skip_init: bool,
    // ) -> Result<Level, Vec<TasmError>> {
    //     self.handle_routines_inner(
    //         level_name,
    //         self.routines.len() as i16 + self.group_offset + 1,
    //         skip_init,
    //     )
    // }

    pub fn handle_routines_inner(
        &mut self,
        level_name: &str,
        start_at_group: i16,
        skip_init: bool,
        unordered_start: bool,
    ) -> Result<GDLevel, Vec<TasmError>> {
        let spacing = match self.release_mode {
            true => consts::RELEASE_SPACING,
            false => consts::DEBUG_SPACING,
        };

        // setup state
        let mut level = GDLevel::new_latest_version();
        level.identity.name = level_name.to_string();
        self.curr_group = start_at_group + 1;

        // need to take to iteration with mutable references to self in self.push_error and self.handle_instruction
        let routines = core::mem::take(&mut self.routines);
        for routine in &routines {
            if routine.ident == INIT_ROUTINE && skip_init {
                continue;
            }

            // setup position variables
            let mut obj_pos = 0.0;
            // subtracting from group offset ensures that high group IDs are still placed close to y=0
            let rtn_ypos = if routine.group != 0 {
                75.0 + ((routine.group - self.group_offset) as f32) * 30.0
            } else {
                45.0
            };

            // keep track of entry group
            if routine.ident == ENTRY_POINT {
                self.start_rtn_group = routine.group;
            }

            if routine.ident != INIT_ROUTINE {
                // routine marker
                level.add_object(GDObject::from_config(
                    &GDObjConfig::new()
                        .with_pos(0.0, rtn_ypos)
                        .with_scale(0.6, 0.6),
                    TextObject {
                        text: format!("{}: {}", routine.group, display_name(&routine.ident)),
                        kerning: 0,
                    },
                ));
            }

            let mut previous_spacing_amount = 0.0;

            // starting position of objects: (15, 75 + curr_group * 15)
            for instr in routine.instructions.iter() {
                self.handle_instruction(
                    instr,
                    routine,
                    &mut previous_spacing_amount,
                    &mut obj_pos,
                    rtn_ypos,
                    spacing,
                    &mut level,
                );
                if self.curr_group > GROUP_LIMIT {
                    self.push_error_lineless(
                        TasmErrorType::ExceedsGroupLimit,
                        format!("Program uses more than {GROUP_LIMIT} groups."),
                        1,
                    );
                    break;
                }
            }
        }
        self.routines = routines;

        if self.start_rtn_group != 0 {
            let ioblock_result = ioblock(HandlerArgs {
                args: &[
                    TasmValue::Group(self.start_rtn_group),
                    TasmValue::Number(0.0),
                    TasmValue::String("start".into()),
                ],
                cfg: GDObjConfig::new(),
                displayed_items: self.displayed_items,
                curr_group: self.curr_group,
                unordered_start,
                flag_by_ident: &HashMap::new(),
                is_release: false,
                line: 0,
            })
            .unwrap();

            // add starting block
            for obj in ioblock_result.objects.into_iter() {
                level.add_object(obj);
            }
        }

        if self.errors.iter().any(|e| !e.is_warn) {
            // Given that we won't be using this TASM-object again (since we faild to compile),
            // taking the errors will be ultimately more efficient.
            Err(core::mem::take(&mut self.errors))
        } else {
            Ok(level)
        }
    }

    pub fn handle_instruction(
        &mut self,
        instr: &Instruction,
        routine: &Routine,
        previous_spacing_amount: &mut f32,
        obj_pos: &mut f32,
        rtn_ypos: f32,
        spacing: f32,
        level: &mut GDLevel,
    ) {
        // check that any bad assignments aren't happening
        if instr.itype == InstrType::Arithmetic {
            // arithmetic instructions always write back to first argument
            let counter_type = get_item_spec(&instr.args[0]).unwrap().get_type();
            if counter_type == ItemType::Attempts || counter_type == ItemType::MainTime {
                self.errors.push(TasmError {
                    etype: TasmErrorType::InvalidAssignment,
                    file: self.routine_file(&routine.ident),
                    routine: display_name(&routine.ident),
                    line: Some(instr.line_number),
                    details: format!("Cannot overwrite value of {counter_type:?}."),
                    errcode: 4,
                    is_warn: false,
                });
                return;
            }
        }

        // do not increment x-position if this instruction is concurrent.
        // in a concurrent chain, all instructions before the last one
        // will be ignored for extra spacing. therefore, it is the responsibility
        // of the programmer to manage timing with concurrent instructions.
        if instr.is_concurrent {
            // move back
            *obj_pos -= *previous_spacing_amount;
        }

        let mut cfg = if routine.ident == INIT_ROUTINE {
            if let InstrType::Init = instr.itype {
                // in the case of a custom init structure,
                // leave default obj config since it likely wont be used anyways
                GDObjConfig::default()
            } else {
                // in the case of a normal position-dependent instruction
                // negate usual position to place normal triggers in init routine
                // before the x=0 line to make the instantly execute at the level start
                GDObjConfig::default().with_pos(-15.0 - *obj_pos, rtn_ypos)
            }
        } else {
            // normal trigger placement for everything else
            GDObjConfig::default()
                .with_pos(105.0 + *obj_pos, rtn_ypos)
                .with_groups([routine.group])
        }
        .with_multitrigger(true);

        let flag_assoc = instr
            .flags
            .iter()
            .map(|f| (f.ident.clone(), f))
            .collect::<HashMap<_, _>>();

        if routine.ident != INIT_ROUTINE {
            cfg.set_spawnable(true);
        }

        let handler = instr.handler_fn;
        let args = HandlerArgs {
            args: &instr.args[..],
            cfg,
            curr_group: self.curr_group, // used as auxiliary group
            line: instr.line_number,
            displayed_items: self.displayed_items,
            flag_by_ident: &flag_assoc,
            unordered_start: false,
            is_release: self.release_mode,
        };

        let data = match handler(args) {
            Ok(data) => data,
            Err(mut e) => {
                e.file = self.routine_file(&routine.ident);
                e.routine = display_name(&routine.ident);
                self.errors.push(e);
                return;
            }
        };
        let capped = capped_modifiers(&data.objects);
        if !capped.is_empty() {
            self.errors.push(TasmError {
                etype: TasmErrorType::ModifierExceedsLimit,
                file: self.routine_file(&routine.ident),
                routine: display_name(&routine.ident),
                line: Some(instr.line_number),
                details: capped_modifier_warning(&capped),
                errcode: 48,
                is_warn: true,
            });
        }

        let check_float_precision =
            |f: f32| -> bool { format!("{f:.6}").parse::<f32>().unwrap() == f };

        let mut objects = data.objects;

        for obj in objects.iter() {
            for (_pid, prop) in obj.get_properties() {
                if let GDValue::Float(f) = prop
                    && !check_float_precision(*f)
                    && self.logs_enabled
                {
                    // ngl this error is pretty cortisol-inducing
                    self.errors.push(TasmError {
                        is_warn: true,
                        etype: TasmErrorType::TooMuchPrecision,
                        errcode: 10,
                        file: self.routine_file(&routine.ident),
                        routine: display_name(&routine.ident),
                        line: Some(instr.line_number),
                        details: format!("Cannot encode {f} at full precision. See tasmc -e 10."),
                    });
                }
            }
        }

        // handle universal flags here
        for universal in BASE {
            if let Some(v) = flag_assoc.get(&universal.to_string()) {
                // ideally, this doesn't fail. there is a test that should cover this
                (get_universal_flag_handler(universal).unwrap())(&mut objects, v.value.clone());
            }
        }

        level.add_objects(objects);

        let skip_spaces = data.skip_spaces as f32 * spacing;
        self.curr_group += data.used_extra_groups;
        *obj_pos += skip_spaces;
        *previous_spacing_amount = skip_spaces;

        if data.added_item_display {
            self.displayed_items += 1;
        }
    }

    /// The file a routine was written in, for error locations. Imported routines are mangled as
    /// `<canonical path>::<ident>` and their line numbers belong to that file; the main module's
    /// routines aren't mangled.
    fn routine_file(&self, routine_ident: &str) -> String {
        match routine_ident.rsplit_once("::") {
            Some((path, _)) => path.trim_start_matches(r"\\?\").to_string(),
            None => self.fname.clone(),
        }
    }

    pub fn push_error(
        &mut self,
        etype: TasmErrorType,
        line: usize,
        rtn: String,
        details: String,
        errcode: i32,
    ) {
        self.errors.push(TasmError {
            etype,
            file: self.fname.clone(),
            routine: rtn,
            errcode,
            line: Some(line),
            details,
            is_warn: false,
        })
    }

    pub fn push_error_lineless(&mut self, etype: TasmErrorType, details: String, errcode: i32) {
        self.errors.push(TasmError {
            etype,
            file: self.fname.clone(),
            routine: String::new(),
            errcode,
            line: None,
            details,
            is_warn: false,
        })
    }
}

/// Name of a routine as shown in the level. Imported routines are mangled as
/// `<canonical path>::<ident>` to keep them unique; that path must not end up in a shared level
/// (it contains the author's directories), so they are shown as `<file stem>::<ident>`.
pub fn display_name(ident: &str) -> String {
    match ident.rsplit_once("::") {
        Some((path, name)) => {
            // split on both separators, so the result doesn't depend on the host OS
            let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
            let module = file.strip_suffix(".tasm").unwrap_or(file);
            format!("{module}::{name}")
        }
        None => ident.to_string(),
    }
}

#[cfg(test)]
mod display_name_tests {
    use super::display_name;

    #[test]
    fn display_names() {
        assert_eq!(display_name("_start"), "_start");
        assert_eq!(
            display_name(r"\\?\C:\Users\someone\tasm\stdlib\math.tasm::modulo"),
            "math::modulo"
        );
        assert_eq!(
            display_name("/home/someone/lib/vec.tasm::push"),
            "vec::push"
        );
    }
}

/// Warnings are printed without the `[E00NN]` tag of errors, so tools that look for that tag
/// (like the VS Code extension) don't take a successful compile for a failed one.
pub fn print_warnings<'a, I: IntoIterator<Item = &'a TasmError>>(ws: I) {
    for w in ws.into_iter() {
        eprintln!("{w}")
    }
}

pub fn print_errors(es: Vec<TasmError>, err_msg: &str) {
    eprintln!("{err_msg} with {} errors:", es.len());
    for e in es {
        eprintln!("{e}");
    }
}
