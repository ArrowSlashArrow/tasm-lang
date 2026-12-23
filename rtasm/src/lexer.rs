use crate::{
    core::{
        consts::{ENTRY_POINT, INIT_ROUTINE},
        error::{TasmError, TasmErrorType},
        flags::{Flag, FlagParser},
        structs::{
            Instruction, Routine, RoutineData, SymbolPath, SymbolValue, Tasm, TasmValue,
            fits_arg_signature,
        },
    },
    instr::{InstrIdent, placeholder_panic_fn},
    verbose_log,
};
use std::{
    collections::{HashMap, HashSet, hash_map},
    path::{Path, PathBuf},
};

const INIT_PLACEHOLDER_GROUP: i16 = -1i16;

impl Tasm {
    /// The job of the lexer is to index routines and parse their instructions.
    /// Handlers for instructions will be determined later
    pub fn parse(&mut self, group_offset: i16, disable_entry_point_check: bool) {
        // index routines before anything else

        verbose_log!(self, "Indexing routines.");
        // `group_offset` is the first group to assign; `curr_group` is the last group used
        self.curr_group = group_offset - 1;
        self.index_routines();

        verbose_log!(self, "Finished indexing routines.");

        // error if no entry point
        if !self.has_entry_point && !disable_entry_point_check {
            self.push_error_lineless(
                TasmErrorType::NoEntryPoint,
                "No entry point found in file.".into(),
                11,
            );
        }

        if self.routine_data.is_empty() {
            // there is nothing to parse
            return;
        }

        // push _init routine to the start to process it before anyting else
        // important to do for alias resolution, since memtype is determined in init.
        if let Some(init_pos) = self
            .routine_data
            .iter()
            .position(|r| r.routine_ident == INIT_ROUTINE)
        {
            verbose_log!(self, "Pushing _init to front of routine data");
            let rtn = self.routine_data[init_pos].clone();
            self.routine_data.remove(init_pos);
            self.routine_data.insert(0, rtn);
            verbose_log!(self, "Parsing aliases");
            self.get_aliases_from_init();
            self.get_imports_from_init();
        }

        verbose_log!(self, "Parsing instructions.");
        self.handle_instructions();

        if !self.errors.is_empty() {
            verbose_log!(self, "Parsed file with {} errors.", self.errors.len());
        } else {
            verbose_log!(self, "Parsed file successfully with 0 errors.")
        }
    }

    pub fn get_imports_from_init(&mut self) {
        // _init is at idx 0
        let init_instructions = &mut self.routine_data[0].lines;

        // path of import, imported as ...
        let mut imports: Vec<(PathBuf, String)> = vec![];

        // need to take to iterate with mutable references to self through self.push_error
        let instrs = core::mem::take(init_instructions);
        for (line, raw_instr_with_comment) in instrs.iter() {
            let raw_instr = strip_comment(raw_instr_with_comment);
            let is_std_import = match &raw_instr.to_uppercase() {
                i if i.starts_with("IMPORT ") => false,
                i if i.starts_with("IMPORTSTD ") => true,
                _ => continue, // not an inmport instruction
            };

            if raw_instr.contains("|") {
                self.push_error(
                    TasmErrorType::BadToken,
                    *line,
                    INIT_ROUTINE.into(),
                    "Import instructions do not support flags".into(),
                    18,
                );
                continue;
            }

            // condition above ensures that this never fails
            let raw_args = &raw_instr[if is_std_import { 10 } else { 7 }..];
            let (raw_import, explicit_name) = match split_import_args(raw_args) {
                Some(parts) => parts,
                None => {
                    self.push_error(
                        TasmErrorType::InvalidInstruction,
                        *line,
                        INIT_ROUTINE.into(),
                        "Instruction IMPORT must have one or two arguments: [ModulePath] or [ModulePath, Name] (also written `[ModulePath] as [Name]`)".to_string(),
                        12,
                    );
                    continue;
                }
            };

            let Ok(mut v) = TasmValue::to_value(raw_import) else {
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    *line,
                    INIT_ROUTINE.into(),
                    "IMPORT argument is not a valid file path".to_string(),
                    5,
                );
                continue;
            };

            v.parse_to_pathbuf();
            let Some(ref path) = v.to_module_path() else {
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    *line,
                    INIT_ROUTINE.into(),
                    "IMPORT argument is not a valid file path".to_string(),
                    5,
                );
                continue;
            };

            // what this module is imported as: the given name, or else the file name
            let import_name = match explicit_name {
                Some(name) => {
                    if !is_valid_module_name(name) {
                        self.push_error(
                            TasmErrorType::InvalidIdentifier,
                            *line,
                            INIT_ROUTINE.into(),
                            format!(
                                "`{name}` can't be used as a module name: it must not be empty or contain whitespace, `,`, `:`, `/` or `\\`"
                            ),
                            54,
                        );
                        continue;
                    }
                    name.to_string()
                }
                None => match path.file_name() {
                    Some(name) => name.to_string_lossy().to_string(),
                    None => {
                        self.push_error(
                            TasmErrorType::InvalidInstruction,
                            *line,
                            INIT_ROUTINE.into(),
                            "IMPORT argument is not a valid file path".to_string(),
                            5,
                        );
                        continue;
                    }
                },
            };

            let import_path = if is_std_import {
                // this module is in tasmdir/stdlib
                self.stdlib_dir.clone().join(path)
            } else {
                // resolve path to be relative to pwd
                PathBuf::from(self.fname.clone())
                    .parent()
                    .unwrap()
                    .join(path)
            };

            // one name must mean one file in this module. importing the same file twice under one
            // name (e.g. as `util` and `./util`) is fine, and the first import is kept
            if let Some((other_path, _)) = imports.iter().find(|(_, n)| *n == import_name) {
                if !same_module_file(other_path, &import_path) {
                    self.push_error(
                        TasmErrorType::AmbiguousImport,
                        *line,
                        INIT_ROUTINE.into(),
                        format!(
                            "Two different modules are imported as `{import_name}`. Import one of them under another name, e.g. `import {} as other`",
                            raw_import
                        ),
                        53,
                    );
                }
                continue;
            }

            imports.push((import_path, import_name));
        }

        // put these back after taking
        self.routine_data[0].lines = instrs;

        self.imports = imports;
    }

    pub fn get_aliases_from_init(&mut self) {
        // _init is at idx 0
        let init_instructions = &mut self.routine_data[0].lines;

        let mut aliases: HashMap<String, String> = HashMap::new();

        // need to take to iteration with mutable references to self in self.push_error
        let instrs = core::mem::take(init_instructions);
        for (line, raw_instr) in instrs.iter() {
            if !raw_instr.to_uppercase().starts_with("ALIAS ") {
                continue;
            }
            let args = raw_instr.split('|').next().unwrap();
            let trimmed = &args[6..] // condition above ensures that this never fails
                .split(',')
                .map(|v| v.trim())
                .collect::<Vec<_>>();
            if trimmed.len() != 2 {
                // otherwise, error
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    *line,
                    INIT_ROUTINE.into(),
                    "Instruction ALIAS must only have two arguments: [String, Any]".to_string(),
                    12,
                );
                continue;
            }

            if TasmValue::get_alias_value(trimmed[0]).is_some() {
                self.push_error(
                    TasmErrorType::MultipleAliasDefinitions,
                    *line,
                    INIT_ROUTINE.into(),
                    format!("Cannot override existing alias `{}`", trimmed[0]),
                    14,
                );
                continue;
            }

            // ensure that the alias identifier is a string
            if let Ok(v) = TasmValue::to_value(trimmed[0])
                && let Some(s) = v.to_string()
            {
                // routines take precedence: the alias is not defined, so the name keeps
                // referring to the routine everywhere (arguments, dict flags, `module::name`).
                if self.routine_group_map.contains_key(&s) || self.empty_routines.contains(&s) {
                    self.push_error(
                        TasmErrorType::AliasRoutineCollision,
                        *line,
                        INIT_ROUTINE.into(),
                        format!("Alias {s} has the same name as a routine."),
                        46,
                    );
                    continue;
                }
                match aliases.entry(s) {
                    hash_map::Entry::Occupied(entry) => {
                        self.push_error(
                            TasmErrorType::MultipleAliasDefinitions,
                            *line,
                            INIT_ROUTINE.into(),
                            format!("Cannot override existing alias {}.", entry.key()),
                            13,
                        );
                    }
                    hash_map::Entry::Vacant(entry) => {
                        entry.insert(trimmed[1].into());
                    }
                };
            } else {
                self.push_error(
                    TasmErrorType::InvalidAlias,
                    *line,
                    INIT_ROUTINE.into(),
                    format!("Bad alias identifier: {}", trimmed[0]),
                    15,
                );
            };
        }

        // put these back after taking
        self.routine_data[0].lines = instrs;

        self.defined_aliases = aliases;
    }

    pub fn handle_instructions(&mut self) {
        verbose_log!(self, "Restructuring routine data.");
        let mut routines: Vec<(Vec<(usize, String)>, Routine)> = self
            .routine_data
            .iter()
            .map(|r| {
                (
                    r.lines.to_owned(), // routine lines
                    Routine::default()
                        .group(match r.group_id {
                            // if this routine is the init routine, don't give it a group
                            INIT_PLACEHOLDER_GROUP => 0,
                            g => g,
                        })
                        .ident(&r.routine_ident), // routine object
                )
            })
            .collect();

        // can't have an immutable reference to this
        let gm = self.routine_group_map.clone();

        for (lines, routine) in routines.iter_mut() {
            let prev_err_count = self.errors.len();
            for (curr_line, line) in lines {
                let trimmed_line = line.trim();
                if trimmed_line.is_empty() {
                    continue; // skip blank line
                }

                self.parse_instr_line(routine, *curr_line, trimmed_line, &gm);
            }
            let new_err_count = self.errors.len();
            verbose_log!(
                self,
                "Parsed {} routine instructions with {} errors",
                routine.ident,
                new_err_count - prev_err_count
            );
            self.routines.push(routine.clone());
        }
    }

    fn parse_raw_value(&mut self, v: &str, curr_line: usize, routine: &str) -> Option<TasmValue> {
        match TasmValue::to_value(v.trim()) {
            // whitespace is stripped when parsing
            Ok(t) => self.parse_tasm_value(t, curr_line, routine),
            Err((etype, msg, errcode)) => {
                // error if unable to parse argument value
                self.push_error(etype.into(), curr_line, routine.to_string(), msg, errcode);

                None
            }
        }
    }

    pub fn parse_instr_line(
        &mut self,
        curr_routine: &mut Routine,
        curr_line: usize,
        trimmed_line_with_comment: &str,
        gm: &HashMap<String, i16>,
    ) {
        // determine the arguments and the flags
        // line is structured like this:
        // <whitespace> INSTR [...ARGS] [| ...FLAGS]
        let trimmed_line = strip_comment(&trimmed_line_with_comment);

        let (args_string, flags) = match split_at_char_once(
            trimmed_line,
            '|',
            TasmError {
                etype: TasmErrorType::BadFlag,
                file: self.fname.clone(),
                routine: curr_routine.ident.clone(),
                line: Some(curr_line),
                details: "Bad flag arguments: more than one | in line".into(),
                errcode: 21,
                is_warn: false,
            },
        ) {
            Ok((left, right)) => {
                if right.is_empty() {
                    (left, vec![])
                } else {
                    let flags_parsed =
                        match FlagParser::init(curr_line, right, gm, &self.defined_aliases)
                            .parse_flags()
                        {
                            Ok(flags) => flags,
                            Err((err, code)) => {
                                self.push_error(
                                    TasmErrorType::BadFlag,
                                    curr_line,
                                    curr_routine.ident.clone(),
                                    err,
                                    code,
                                );
                                return;
                            }
                        };

                    (left, flags_parsed)
                }
            }
            Err(e) => {
                self.errors.push(e);
                return;
            }
        };

        // trim once: e.g. `NOP | ordered:false` leaves `NOP ` with a trailing space,
        // and positions found in the trimmed string must index the same string.
        let args_string = args_string.trim();

        let instr: InstrIdent;
        let mut args: Vec<TasmValue> = vec![];

        let is_concurrent: bool;

        if let Some(pos) = args_string.find(" ") {
            if args_string.ends_with(',') {
                self.push_error(
                    TasmErrorType::TrailingComma,
                    curr_line,
                    curr_routine.ident.clone(),
                    "Trailing commas are not allowed.".to_string(),
                    16,
                );
                return;
            }

            let instr_raw = args_string[..pos].to_uppercase();
            let raw_ident = if let Some(stripped) = instr_raw.strip_prefix('~') {
                is_concurrent = true;
                stripped.to_string()
            } else {
                is_concurrent = false;
                instr_raw
            };

            let Some(ident) = InstrIdent::to_ident(&raw_ident) else {
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    curr_line,
                    curr_routine.ident.clone(),
                    format!("Unknown instruction {raw_ident}."),
                    25,
                );
                return;
            };

            instr = ident;

            // exclude alias instructions (parsed first thing after lexing)
            if instr == InstrIdent::ALIAS {
                if curr_routine.ident.as_str() != INIT_ROUTINE {
                    self.push_error(
                        TasmErrorType::NonInitAliasDefinition,
                        curr_line,
                        curr_routine.ident.clone(),
                        "Cannot define an alias outside of the init routine.".to_string(),
                        23,
                    );
                }
                return;
            }

            if instr == InstrIdent::IMPORT || instr == InstrIdent::IMPORTSTD {
                // can't import stuff at runtime (that would be very goofy)
                if curr_routine.ident.as_str() != INIT_ROUTINE {
                    self.push_error(
                        TasmErrorType::NonInitImport,
                        curr_line,
                        curr_routine.ident.clone(),
                        "Cannot import a module outside of the init routine.".to_string(),
                        34,
                    );
                }
                return;
            }

            if instr == InstrIdent::RAWTRG
                || instr == InstrIdent::RAW
                || instr == InstrIdent::INCLUDE
            {
                // these instructions need a raw string
                args = vec![TasmValue::String({
                    let mut split = trimmed_line_with_comment.split(" ");
                    split.next();
                    split.collect::<Vec<_>>().join(" ")
                })];
            } else {
                // validate flags
                let ispec = instr.flags();
                self.check_flags(instr, ispec, &flags, curr_line, &curr_routine.ident);

                let mut erroneous_instr: Option<usize> = None;
                // get all chars after the first space, which separates the instruction and args
                let mut raw_args = args_string[pos + 1..]
                    .split(',')
                    .map(|v| v.trim().to_string())
                    .collect::<Vec<_>>();

                // this gets all local aliases. i'm not sure how i would handle fetching imported alias values.
                for raw in raw_args.iter_mut() {
                    // replace if an alias is referenced
                    if let Some(raw_val) = self.defined_aliases.get(&raw.to_string()) {
                        *raw = raw_val.clone();
                    }
                }

                for (idx, raw) in raw_args.iter().enumerate() {
                    match self.parse_raw_value(raw, curr_line, &curr_routine.ident) {
                        Some(v) => args.push(v),
                        None => erroneous_instr = Some(idx + 1),
                    }
                }

                if let Some(n) = erroneous_instr {
                    verbose_log!(self, "Got bad args on line {curr_line}.");
                    self.push_error(
                        TasmErrorType::InvalidInstruction,
                        curr_line,
                        curr_routine.ident.clone(),
                        format!(
                            "Failed to parse instruction: {n}{} argument is invalid",
                            match n % 10 {
                                1 => "st",
                                _ if n == 11 => "st",
                                _ if n == 12 || n == 13 => "th",
                                2 => "nd",
                                3 => "rd",
                                _ => "th",
                            }
                        ),
                        24,
                    );
                }
            }
        } else {
            // no args or extras (everything after | )
            let instr_raw = args_string.to_uppercase();
            let raw_ident = if let Some(stripped) = instr_raw.strip_prefix('~') {
                is_concurrent = true;
                stripped.to_string()
            } else {
                is_concurrent = false;
                instr_raw
            };

            let Some(ident) = InstrIdent::to_ident(&raw_ident) else {
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    curr_line,
                    curr_routine.ident.clone(),
                    format!("Unknown instruction {raw_ident}."),
                    25,
                );
                return;
            };

            instr = ident;

            // unknown instructions are reported below
            self.check_flags(ident, ident.flags(), &flags, curr_line, &curr_routine.ident);
        }

        // check if this isntruction is allowed in the routine
        if instr.is_init() && curr_routine.ident != INIT_ROUTINE {
            self.push_error(
                TasmErrorType::InvalidInstruction,
                curr_line,
                curr_routine.ident.clone(),
                format!(
                    "Instruction {instr} is not allowed in routine {} because it is exclusive to the initialiser routine, {INIT_ROUTINE}.",
                    curr_routine.ident
                ),
                26,
            );
            return;
        }

        let has_external_symbols = args.iter().any(|a| a.is_routine_ref());

        // if there is a RoutineRef in the arguments and it is external, skip evaluation
        // this is must be resolved in the linking stage
        if has_external_symbols {
            curr_routine.add_instruction(Instruction {
                ident: instr,
                itype: instr.get_type(),
                line_number: curr_line,
                args,
                flags,
                handler_fn: placeholder_panic_fn,
                is_concurrent,
            });
            return;
        }

        // find the handler function
        match instr
            .argsets()
            .find(|&(sig, _)| fits_arg_signature(&args, sig))
            .map(|v| v.1)
        {
            Some(handler) => {
                // finally, add instruction to routine
                curr_routine.add_instruction(Instruction {
                    ident: instr,
                    itype: instr.get_type(),
                    line_number: curr_line,
                    args,
                    flags,
                    handler_fn: handler,
                    is_concurrent,
                });
            }
            None => {
                let argtypes = &args.iter().map(|a| a.get_type()).collect::<Vec<_>>();
                // otherwise, error
                self.push_error(
                    TasmErrorType::InvalidInstruction,
                    curr_line,
                    curr_routine.ident.clone(),
                    format!(
                        "Instruction {instr} has no argument handler for the argset {argtypes:?}"
                    ),
                    27,
                );
            }
        }
    }

    /// Reports every flag that `instr` doesn't read.
    fn check_flags(
        &mut self,
        instr: InstrIdent,
        accepted_flags: &[&str],
        flags: &[Flag],
        curr_line: usize,
        routine: &str,
    ) {
        for flag in flags {
            if !accepted_flags.contains(&flag.ident.as_str()) {
                self.push_error(
                    TasmErrorType::BadFlag,
                    curr_line,
                    routine.to_string(),
                    format!("{instr} does not support `{}`.", flag.ident),
                    18,
                );
            }
        }
    }

    fn parse_tasm_value(
        &mut self,
        t: TasmValue,
        curr_line: usize,
        routine: &str,
    ) -> Option<TasmValue> {
        validate_tasm_value(
            t,
            &self.routine_group_map,
            &self.empty_routines,
            &mut self.errors,
            &self.fname,
            routine,
            curr_line,
        )
    }

    pub fn index_routines(&mut self) {
        let mut seen_routines: HashMap<String, usize> = HashMap::new(); // routine => line number
        let mut curr_routine_data = RoutineData::default();
        let mut in_routine = false;

        // index all routines. the lines are taken out so that `commit_routine` can borrow self
        let lines = core::mem::take(&mut self.lines);
        for (line_idx, line_with_comment) in lines.iter().enumerate() {
            let line = strip_comment(line_with_comment);
            if line.trim().is_empty() {
                continue;
            }

            if !line.starts_with(' ') {
                // commit old data
                self.commit_routine(core::mem::take(&mut curr_routine_data));

                // no indent, check for routine identifier.
                let mut strip = line.trim().to_string();
                if strip.ends_with(':') && !strip.contains(' ') {
                    // now we are certain that this is a routine ident
                    strip.pop();
                    let routine_ident = strip;

                    // HashMap<K, V>.insert() returns None if the value was not already defined.
                    // If we don't get a none, the routine was already declared.
                    if let Some(line) = seen_routines.insert(routine_ident.clone(), line_idx) {
                        verbose_log!(
                            self,
                            "Routine {} was already declared.",
                            routine_ident.clone()
                        );
                        self.push_error(
                            TasmErrorType::MultipleRoutineDefinitions,
                            line_idx,
                            routine_ident.clone(),
                            format!(
                                "Routine {} was already declared on line {}",
                                routine_ident.clone(),
                                line + 1
                            ),
                            28,
                        );
                    }

                    // check that the routine identifier is good
                    if let Ok(TasmValue::String(_)) = TasmValue::to_value(&routine_ident) {
                        {}; // do nothing, it's all good here
                    } else {
                        verbose_log!(self, "Invalid routine name: {routine_ident}");
                        self.push_error(
                            TasmErrorType::InvalidIdentifier,
                            line_idx,
                            routine_ident.clone(),
                            format!(
                                "Routine cannot be named {}: name is not a string.",
                                routine_ident.clone(),
                            ),
                            8,
                        );
                    }

                    // clear out bad data
                    // the group is assigned when the routine is committed
                    curr_routine_data = RoutineData {
                        _line_idx: line_idx,
                        routine_ident,
                        group_id: 0,
                        lines: vec![],
                    };
                    in_routine = true;
                } else {
                    // this is not a routine identifier, so it is a bad token
                    verbose_log!(self, "Found bad token on line {line_idx}");
                    self.push_error(
                        TasmErrorType::BadToken,
                        line_idx,
                        "<No routine>".to_string(),
                        format!("Bad token: {line}"),
                        29,
                    );
                }
            } else if in_routine {
                let trim = line.trim();
                curr_routine_data.lines.push((line_idx, trim.to_owned()));
                if trim.is_empty() {
                    in_routine = false;
                }
            } else if !in_routine {
                self.push_error(
                    TasmErrorType::BadToken,
                    line_idx,
                    "<No routine>".into(),
                    "Token not in routine.".to_string(),
                    7,
                );
            }
        }

        self.lines = lines;

        verbose_log!(self, "Pushing routine data.");
        // commit last routine data
        self.commit_routine(curr_routine_data);
    }

    /// Decides once what a finished routine gets:
    /// - `_init`: no group.
    /// - no instructions: no group, and it is remembered so that references to it are errors.
    /// - otherwise: the next group.
    fn commit_routine(&mut self, mut data: RoutineData) {
        let ident = data.routine_ident.clone();
        if ident.is_empty() {
            // placeholder before the first routine label
            return;
        }
        if ident == INIT_ROUTINE {
            data.group_id = INIT_PLACEHOLDER_GROUP;
            if !data.lines.is_empty() {
                self.routine_data.push(data);
            }
            return;
        }
        if data.lines.is_empty() {
            verbose_log!(self, "Skipping empty routine: {ident}");
            self.empty_routines.insert(ident);
            return;
        }
        if ident == ENTRY_POINT {
            // an empty `_start` doesn't count: it has no group for the start block to spawn
            self.has_entry_point = true;
        }
        self.curr_group += 1;
        data.group_id = self.curr_group;
        verbose_log!(self, "Got routine: {ident} (group {})", self.curr_group);
        self.routine_group_map.insert(ident, self.curr_group);
        self.routine_data.push(data);
    }
}

fn split_at_char_once(instr: &str, ch: char, err: TasmError) -> Result<(&str, &str), TasmError> {
    let mut line_split = instr.split(ch);

    // the first part is always present, which is guaranteed to be
    // the string with the instruction and its arguments
    let left = line_split.next().unwrap();

    let right = line_split.next().unwrap_or_default();

    if line_split.next().is_some() {
        return Err(err);
    }

    Ok((left, right))
}

pub fn validate_tasm_value(
    t: TasmValue,
    routine_group_map: &HashMap<String, i16>,
    empty_routines: &HashSet<String>,
    errors: &mut Vec<TasmError>,
    fname: &str,
    routine: &str,
    curr_line: usize,
) -> Option<TasmValue> {
    // if this is a routine ident, add corresponding group
    match t {
        TasmValue::String(s) => match routine_group_map.get(&s) {
            Some(&group) if group != INIT_PLACEHOLDER_GROUP => {
                // we must return a routine reference even if this routine has a known assigned group
                // so that the linker can resolve any dependency routines of this routine.
                // if this value were a group, it would be completely opaque and not resolvable.
                Some(TasmValue::RoutineRef(SymbolPath {
                    root: fname.to_string(),
                    is_local: true,
                    ident: s,
                    assigned_value: SymbolValue::Group(group),
                    line: curr_line,
                    resolved_module: None,
                }))
            }
            Some(_) => {
                // only throw err if the group is the _init group
                errors.push(TasmError {
                    etype: TasmErrorType::InitRoutineSpawnError,
                    file: fname.to_string(),
                    routine: routine.to_string(),
                    line: Some(curr_line),
                    details: "Cannot spawn init routine.".to_string(),
                    errcode: 33,
                    is_warn: false,
                });
                None
            }
            None if empty_routines.contains(&s) => {
                errors.push(TasmError {
                    etype: TasmErrorType::EmptyRoutineReference,
                    file: fname.to_string(),
                    routine: routine.to_string(),
                    line: Some(curr_line),
                    details: format!(
                        "Routine {s} has no instructions, so it has no group. Add a `nop` to it to use it as a target that does nothing."
                    ),
                    errcode: 47,
                    is_warn: false,
                });
                None
            }
            None => Some(TasmValue::String(s)),
        },
        TasmValue::RoutineRef(s) => {
            let mut symbol = s;
            symbol.line = curr_line;
            Some(TasmValue::RoutineRef(symbol))
        }
        _ => Some(t),
    }
}

pub fn parse_file<T: AsRef<str>>(
    in_str: T,
    fname: String,
    group_offset: i16,
    verbose_logs: bool,
    log_errs: bool,
    disable_entry_point_check: bool,
    stdlib_path: &Path,
) -> Result<Tasm, Vec<TasmError>> {
    let mut tasm = Tasm::default();
    let lines = in_str
        .as_ref()
        .replace('\t', " ") // tabs converted to spaces, works for parsing purposes.
        .lines()
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    // defer removing comments until parsing instructions

    tasm.lines = lines;
    tasm.logs_enabled = verbose_logs;
    tasm.group_offset = group_offset;
    tasm.fname = fname;
    tasm.stdlib_dir = stdlib_path.to_path_buf();
    tasm.parse(group_offset + 1, disable_entry_point_check);

    if tasm.errors.iter().all(|e| e.is_warn) {
        Ok(tasm)
    } else {
        if log_errs && verbose_logs {
            for err in &tasm.errors {
                eprintln!("{err}");
            }
        }
        Err(tasm.errors)
    }
}

/// The standard library used by `IMPORTSTD` when `--stdlib` isn't given. The first of these
/// that exists:
/// 1. `stdlib/` next to the running executable, after following symlinks. This is where the
///    installers put it, so it also covers custom install folders.
/// 2. The installer's default folder (see [`default_install_dir`]).
/// 3. Linux/macOS: `~/.local/bin/tasm/stdlib`, where installers before v0.3.3 put it.
///
/// If none exists, the default folder is returned, so that a failed `IMPORTSTD` names it.
pub fn stdlib_dir() -> PathBuf {
    let next_to_exe = std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("stdlib")));
    let default = default_install_dir().map(|d| d.join("stdlib"));
    #[cfg(not(target_os = "windows"))]
    let legacy = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin/tasm/stdlib"));
    #[cfg(target_os = "windows")]
    let legacy: Option<PathBuf> = None;

    [next_to_exe, default.clone(), legacy]
        .into_iter()
        .flatten()
        .find(|p| p.is_dir())
        .or(default)
        .unwrap_or_else(|| PathBuf::from("stdlib"))
}

/// The folder the installers put TASM in: `%APPDATA%\tasm` on Windows, and
/// `$XDG_DATA_HOME/tasm` (default `~/.local/share/tasm`) elsewhere.
#[cfg(target_os = "windows")]
pub fn default_install_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("tasm"))
}

/// The folder the installers put TASM in: `%APPDATA%\tasm` on Windows, and
/// `$XDG_DATA_HOME/tasm` (default `~/.local/share/tasm`) elsewhere.
#[cfg(not(target_os = "windows"))]
pub fn default_install_dir() -> Option<PathBuf> {
    // the XDG spec says to ignore relative paths
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data_home.join("tasm"))
}

fn strip_comment<S: AsRef<str>>(s: &S) -> &str {
    s.as_ref().split(";").next().unwrap()
}

/// Splits the argument of an `IMPORT` into the path and the name given for it, if any:
/// `path`, `path, name` or `path as name`. `None` if it has more than two arguments.
pub fn split_import_args(args: &str) -> Option<(&str, Option<&str>)> {
    let parts = args.split(',').map(str::trim).collect::<Vec<_>>();
    match parts.as_slice() {
        [path] => Some(match split_import_as(path) {
            Some((path, name)) => (path, Some(name)),
            None => (*path, None),
        }),
        [path, name] => Some((*path, Some(*name))),
        _ => None,
    }
}

/// Splits `path as name` (in any case) into the path and the name. Returns `None` when there is
/// no ` as `, or when what follows it isn't a valid module name, so that a folder with ` as ` in
/// its name can still be imported.
fn split_import_as(arg: &str) -> Option<(&str, &str)> {
    let lower = arg.to_ascii_lowercase();
    let idx = lower.rfind(" as ")?;
    let (path, name) = (arg[..idx].trim(), arg[idx + 4..].trim());
    (!path.is_empty() && is_valid_module_name(name)).then_some((path, name))
}

/// Whether `name` can be written before `::` to refer to an imported module.
pub fn is_valid_module_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ',' | ':' | '/' | '\\'))
}

/// Whether two import paths (without `.tasm`) refer to the same file. Paths that don't exist
/// can't be canonicalized, and are only the same if they are written the same.
fn same_module_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    let canonical = |p: &std::path::Path| p.with_added_extension("tasm").canonicalize().ok();
    match (canonical(a), canonical(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}
