use crate::{
    core::{
        consts::{ENTRY_POINT, INIT_ROUTINE},
        error::{
            ParseErrorType, TasmError,
            TasmErrorType::{self, BadFlag},
        },
        flags::{Flag, FlagValueType, get_flag_type},
        push_error, push_error_lineless,
        structs::{
            Instruction, Routine, RoutineData, SymbolPath, SymbolValue, Tasm, TasmValue,
            fits_arg_signature,
        },
    },
    instr::{INSTR_SPEC, placeholder_panic_fn},
    verbose_log,
};
use std::{
    collections::{HashMap, HashSet, hash_map},
    path::PathBuf,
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
            push_error_lineless(
                &mut self.errors,
                &self.fname,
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

        let mut imports: Vec<PathBuf> = vec![];

        // need to take to iteration with mutable references to self in self.push_error
        let instrs = core::mem::take(init_instructions);
        for (line, raw_instr) in instrs.iter() {
            let is_std_import: bool;
            match &raw_instr.to_uppercase() {
                i if i.starts_with("IMPORT ") => is_std_import = false,
                i if i.starts_with("IMPORTSTD ") => is_std_import = true,
                _ => continue, // not an inmport instruction
            }

            let args = raw_instr.split('|').next().unwrap();
            let trimmed = &args[if is_std_import { 10 } else { 7 }..] // condition above ensures that this never fails
                .split(',')
                .map(|v| v.trim())
                .collect::<Vec<_>>();
            if trimmed.len() != 1 {
                // otherwise, error
                push_error(
                    &mut self.errors,
                    &self.fname,
                    TasmErrorType::InvalidInstruction,
                    *line,
                    INIT_ROUTINE.into(),
                    "Instruction IMPORT must only have one argument: [ModulePath]".to_string(),
                    12, // this error code will remain unchanged as it is fundamentally the same error.
                );
            }

            if let Ok(mut v) = TasmValue::to_value(trimmed[0]) {
                v.parse_to_pathbuf();
                let maybe_path = v.to_module_path();
                if let None = maybe_path {
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::InvalidInstruction,
                        *line,
                        INIT_ROUTINE.into(),
                        "Instruction IMPORT must only have one argument: [ModulePath]".to_string(),
                        34, // this error code will remain unchanged as it is fundamentally the same error.
                    );
                    return;
                }

                let path = maybe_path.unwrap();
                imports.push(if is_std_import {
                    // this module is in tasmdir/stdlib
                    self.stdlib_dir.clone().join(path)
                } else {
                    // resolve path to be relative to pwd
                    PathBuf::from(self.fname.clone())
                        .parent()
                        .unwrap()
                        .join(path)
                })
            };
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
                push_error(
                    &mut self.errors,
                    &self.fname,
                    TasmErrorType::InvalidInstruction,
                    *line,
                    INIT_ROUTINE.into(),
                    "Instruction ALIAS must only have two arguments: [String, Any]".to_string(),
                    12,
                );
                continue;
            }

            if let Some(_) = TasmValue::get_alias_value(trimmed[0]) {
                push_error(
                    &mut self.errors,
                    &self.fname,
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
                    push_error(
                        &mut self.errors,
                        &self.fname,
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
                        push_error(
                            &mut self.errors,
                            &self.fname,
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
                push_error(
                    &mut self.errors,
                    &self.fname,
                    TasmErrorType::InvalidInstruction,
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
                push_error(
                    &mut self.errors,
                    &self.fname,
                    match etype {
                        ParseErrorType::BadID => TasmErrorType::BadID,
                        // ParseErrorType::InvalidNumber => TasmErrorType::InvalidNumber,
                        ParseErrorType::TrailingComma => TasmErrorType::TrailingComma,
                        ParseErrorType::BadHexLiteral => TasmErrorType::BadHexLiteral,
                    },
                    curr_line,
                    routine.to_string(),
                    msg,
                    errcode,
                );

                None
            }
        }
    }

    pub fn parse_instr_line(
        &mut self,
        curr_routine: &mut Routine,
        curr_line: usize,
        trimmed_line: &str,
        gm: &HashMap<String, i16>,
    ) {
        // determine the arguments and the flags
        // line is structured like this:
        // <whitespace> INSTR [...ARGS] [| ...FLAGS]

        let (args_string, flags) = match split_at_char_once(
            trimmed_line,
            '|',
            TasmError {
                etype: TasmErrorType::InvalidInstruction,
                file: self.fname.clone(),
                routine: curr_routine.ident.clone(),
                line: curr_line,
                details: "Bad flag arguments: more than one | in line".into(),
                errcode: 21,
            },
        ) {
            Ok((left, right)) => {
                if right.is_empty() {
                    (left, vec![])
                } else {
                    let flags_parsed = match parse_flags_str(
                        right,
                        curr_line,
                        &self.fname,
                        &curr_routine.ident,
                        gm,
                        &self.defined_aliases,
                    ) {
                        Ok(flags) => flags,
                        Err(e) => {
                            self.errors.push(e);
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

        let instr: String;
        let mut args: Vec<TasmValue> = vec![];

        let is_concurrent: bool;

        if let Some(pos) = args_string.find(" ") {
            if args_string.ends_with(',') {
                push_error(
                    &mut self.errors,
                    &self.fname,
                    TasmErrorType::TrailingComma,
                    curr_line,
                    curr_routine.ident.clone(),
                    "Trailing commas are not allowed.".to_string(),
                    22,
                );
                return;
            }

            let instr_raw = args_string[..pos].to_uppercase();
            if let Some(stripped) = instr_raw.strip_prefix('~') {
                is_concurrent = true;
                instr = stripped.to_string();
            } else {
                is_concurrent = false;
                instr = instr_raw;
            }

            // exclude alias instructions (parsed first thing after lexing)
            if instr.as_str() == "ALIAS" {
                if curr_routine.ident.as_str() != INIT_ROUTINE {
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::NonInitAliasDefinition,
                        curr_line,
                        curr_routine.ident.clone(),
                        "Cannot define an alias outside of the init routine.".to_string(),
                        23,
                    );
                }
                return;
            }

            if instr.as_str() == "IMPORT" || instr.as_str() == "IMPORTSTD" {
                // can't import stuff at runtime (that would be very goofy)
                if curr_routine.ident.as_str() != INIT_ROUTINE {
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::NonInitImport,
                        curr_line,
                        curr_routine.ident.clone(),
                        "Cannot import a module outside of the init routine.".to_string(),
                        34,
                    );
                }
                return;
            }

            if instr.as_str() == "RAWTRG" || instr.as_str() == "RAW" {
                // these instructions need a raw string
                args = vec![TasmValue::String(args_string[pos + 1..].to_string())];
            } else {
                // validate flags
                let Some(ispec) = INSTR_SPEC.get(&instr) else {
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::InvalidInstruction,
                        curr_line,
                        curr_routine.ident.clone(),
                        format!("{instr} does not have an entry in INSTR_SPEC!"),
                        2,
                    );
                    return;
                };
                self.check_flags(&instr, ispec.3, &flags, curr_line, &curr_routine.ident);

                let mut erroneous_instr = false;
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

                for raw in raw_args {
                    match self.parse_raw_value(&raw, curr_line, &curr_routine.ident) {
                        Some(v) => args.push(v),
                        None => erroneous_instr = true,
                    }
                }
                if erroneous_instr {
                    verbose_log!(self, "Got bad args.");
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::InvalidInstruction,
                        curr_line,
                        curr_routine.ident.clone(),
                        "Failed to parse instruction: invalid argset".into(),
                        24,
                    );
                }
            }
        } else {
            // no args or extras (everything after | )
            let instr_raw = args_string.to_uppercase();
            if let Some(stripped) = instr_raw.strip_prefix('~') {
                is_concurrent = true;
                instr = stripped.to_string();
            } else {
                is_concurrent = false;
                instr = instr_raw;
            }
            // unknown instructions are reported below
            if let Some(ispec) = INSTR_SPEC.get(&instr) {
                self.check_flags(&instr, ispec.3, &flags, curr_line, &curr_routine.ident);
            }
        }

        // find the instruction spec which contains arg handlers
        let (init_exclusive, handlers, itype, _) = match INSTR_SPEC.get(&instr) {
            Some(spec) => spec,
            None => {
                push_error(
                    &mut self.errors,
                    &self.fname,
                    TasmErrorType::InvalidInstruction,
                    curr_line,
                    curr_routine.ident.clone(),
                    format!("Unrecognized instruction {instr}"),
                    25,
                );
                return;
            }
        };

        // check if this isntruction is allowed in the routine
        if *init_exclusive && curr_routine.ident != INIT_ROUTINE {
            push_error(
                &mut self.errors,
                &self.fname,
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
                ident: instr.clone(),
                itype: *itype,
                line_number: curr_line,
                args,
                flags,
                handler_fn: placeholder_panic_fn,
                is_concurrent,
            });
            return;
        }

        // find the handler function
        match handlers
            .iter()
            .find(|&(sig, _)| fits_arg_signature(&args, sig))
            .map(|v| v.1)
        {
            Some(handler) => {
                // finally, add instruction to routine
                curr_routine.add_instruction(Instruction {
                    ident: instr.clone(),
                    itype: *itype,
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
                push_error(
                    &mut self.errors,
                    &self.fname,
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
        instr: &str,
        accepted_flags: &[&str],
        flags: &[Flag],
        curr_line: usize,
        routine: &str,
    ) {
        for flag in flags {
            if !accepted_flags.contains(&flag.ident.as_str()) {
                push_error(
                    &mut self.errors,
                    &self.fname,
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
        for (line_idx, line) in lines.iter().enumerate() {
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
                        verbose_log!(self, "Routine was already declared.");
                        push_error(
                            &mut self.errors,
                            &self.fname,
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
                        push_error(
                            &mut self.errors,
                            &self.fname,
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
                    push_error(
                        &mut self.errors,
                        &self.fname,
                        TasmErrorType::BadToken,
                        line_idx,
                        "<No routine>".to_string(),
                        "Bad token.".to_string(),
                        29,
                    );
                }
            } else if in_routine {
                let trim = line.trim();
                curr_routine_data.lines.push((line_idx, trim.to_owned()));
                if trim.is_empty() {
                    in_routine = false;
                }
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

fn parse_flags_str(
    flags_str: &str,
    curr_line: usize,
    file: &String,
    routine: &String,
    gm: &HashMap<String, i16>,
    aliases: &HashMap<String, String>,
) -> Result<Vec<Flag>, TasmError> {
    let raw_flags = flags_str.split_whitespace();

    let mut preprocessed = vec![];
    let mut in_dict = false;
    let mut dict_ident = String::new();
    let mut current_dict = String::new();

    // preprocessing, for joining of dicts

    for flag_segment in raw_flags {
        if in_dict {
            // disallow spaces between colons, i.e. no 123: 234
            current_dict.push_str(flag_segment);
            if flag_segment.ends_with('}') {
                in_dict = false;
                preprocessed.push((
                    dict_ident.clone(),
                    current_dict.clone(),
                    FlagValueType::Dict,
                ));
            }
            continue;
        }

        match split_at_char_once(
            flag_segment,
            ':',
            TasmError {
                etype: TasmErrorType::BadFlag,
                file: file.to_owned(),
                routine: routine.to_owned(),
                line: curr_line,
                details: format!("Bad flag: {flag_segment}"),
                errcode: 30,
            },
        ) {
            Ok((ident, value)) => match get_flag_type(ident) {
                Some(t) => match t {
                    FlagValueType::Dict => {
                        // if a dict flag is identified, it is the beginning of the dict
                        if value.ends_with('}') {
                            // dict is contained in one segment
                            preprocessed.push((ident.into(), value.into(), FlagValueType::Dict));
                            continue;
                        }

                        // if a dict does not end with a } , it must be in multiple segments
                        // therefore, the first char must be a { since the rest of the dict
                        // is in other segments of the iterator.
                        // we can set the in_dict flag to find the other segments and concatenate them
                        in_dict = true;
                        dict_ident = ident.into();
                        current_dict = value.into();
                    }
                    t => preprocessed.push((ident.into(), value.into(), t)),
                },
                None => {
                    return Err(TasmError {
                        etype: TasmErrorType::BadFlag,
                        file: file.to_owned(),
                        routine: routine.to_owned(),
                        line: curr_line,
                        details: format!("Unrecognized flag {flag_segment}"),
                        errcode: 31,
                    });
                }
            },
            Err(e) => return Err(e),
        }
    }

    if in_dict {
        return Err(TasmError {
            etype: BadFlag,
            file: file.to_owned(),
            routine: routine.to_owned(),
            line: curr_line,
            details: format!("Dict flag was not closed"),
            errcode: 3,
        });
    }

    let mut parsed_flags = vec![];

    for (ident, raw_value, t) in preprocessed {
        match Flag::from(ident.clone(), &raw_value, t.clone(), gm, aliases) {
            Ok(flag) => parsed_flags.push(flag),
            Err(msg) => {
                return Err(TasmError {
                    etype: TasmErrorType::BadFlag,
                    file: file.to_owned(),
                    routine: routine.to_owned(),
                    line: curr_line,
                    details: format!(
                        "Unable to parse {ident} with value of {raw_value} and type {t:?}: {msg}"
                    ),
                    errcode: 32,
                });
            }
        }
    }

    Ok(parsed_flags)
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
    if let TasmValue::String(s) = t {
        match routine_group_map.get(&s) {
            Some(&group) => {
                if group != INIT_PLACEHOLDER_GROUP {
                    // we must return a routine reference even if this routine has a known assigned group
                    // so that the linker can resolve any dependency routines of this routine.
                    // if this value were a group, it would be completely opaque and not resolvable.
                    Some(TasmValue::RoutineRef(SymbolPath {
                        root: None,
                        ident: s,
                        assigned_value: SymbolValue::Group(group), // save the group here for O(1) lookup
                    }))
                } else {
                    // only throw err if the group is the _init group
                    errors.push(TasmError {
                        etype: TasmErrorType::InitRoutineSpawnError,
                        file: fname.to_string(),
                        routine: routine.to_string(),
                        line: curr_line,
                        details: "Cannot spawn init routine.".to_string(),
                        errcode: 33,
                    });
                    None
                }
            }
            None if empty_routines.contains(&s) => {
                errors.push(TasmError {
                    etype: TasmErrorType::EmptyRoutineReference,
                    file: fname.to_string(),
                    routine: routine.to_string(),
                    line: curr_line,
                    details: format!(
                        "Routine {s} has no instructions, so it has no group. Add a `nop` to it to use it as a target that does nothing."
                    ),
                    errcode: 47,
                });
                None
            }
            None => Some(TasmValue::String(s)),
        }
    } else {
        Some(t)
    }
}

pub fn parse_file<T: AsRef<str>>(
    in_str: T,
    fname: String,
    group_offset: i16,
    verbose_logs: bool,
    log_errs: bool,
    disable_entry_point_check: bool,
    stdlib_path: &PathBuf,
) -> Result<Tasm, Vec<TasmError>> {
    let mut tasm = Tasm::default();
    let lines = in_str
        .as_ref()
        .replace('\t', " ") // tabs converted to spaces, works for parsing purposes.
        .lines() // remove comments
        .map(|l| l.split(';').next().unwrap().trim_end().to_string())
        .collect::<Vec<String>>();

    tasm.lines = lines;
    tasm.logs_enabled = verbose_logs;
    tasm.group_offset = group_offset;
    tasm.fname = fname;
    tasm.stdlib_dir = stdlib_path.clone();
    tasm.parse(group_offset + 1, disable_entry_point_check);

    if tasm.errors.is_empty() {
        Ok(tasm)
    } else {
        if log_errs && verbose_logs {
            for err in &tasm.errors {
                println!("{err}");
            }
        }
        Err(tasm.errors)
    }
}

#[cfg(target_os = "windows")]
pub fn stdlib_dir(fallback: &String) -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or(fallback.to_owned()))
        .join("tasm")
        .join("stdlib")
}

#[cfg(not(target_os = "windows"))]
pub fn stdlib_dir(fallback: &String) -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or(fallback.to_owned()))
        .join(".local")
        .join("bin")
        .join("tasm")
        .join("stdlib")
}
