use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use crate::{
    core::{
        HandlerFn,
        consts::INIT_ROUTINE,
        error::{TasmError, TasmErrorType},
        flags::{
            FlagValue::{self, ExternRefsDict},
            UnparsedFlagInt,
        },
        structs::{
            Instruction, Routine, SymbolPath, SymbolValue, Tasm, TasmValue, fits_arg_signature,
        },
    },
    instr::placeholder_panic_fn,
    lexer, log,
};

use tasmc::{
    core::{flags::FlagValue::ExternRefsList, structs::Hitbox},
    instr::InstrIdent,
};

use crate::Args;

pub struct Linker {
    /// Every module the linker has loaded, so that each file is lexed and linked only once.
    ///
    /// **Key:** the canonical path of the module's `.tasm` file (on Windows, with the `\\?\`
    /// prefix). The main module's path is canonicalized in `main.rs`, and dependency paths in
    /// [`resolve_dependency_path`], so the same file imported as `shared/s` and `../shared/s`
    /// has one entry.
    ///
    /// **Value:** `(module, is_done)`.
    /// - [`Linker::parse_module`] inserts every module, the main one included, as
    ///   `(lexed module, false)` before linking it.
    /// - [`Linker::cache_module`] then replaces a dependency's entry with `(linked module, true)`.
    ///   The linked module has its external references resolved, and also holds the routines it
    ///   pulled in from its own dependencies.
    /// - The main module's entry stays `(lexed module, false)`: `parse_module` returns the
    ///   linked main module instead of storing it.
    ///
    /// Finding an entry with `is_done == false` while loading a dependency means the import is
    /// circular (E0045), which is also how a library importing the main module is caught.
    ///
    /// Only modules whose symbols are referenced are loaded, from routine arguments or flags,
    /// directly or through another loaded module. A module that is imported but never used isn't
    /// in here.
    pub module_cache: HashMap<PathBuf, (Tasm, bool)>,
    stdlib_path: PathBuf,
    start_using_this_group: i16,
    verbose: bool,
}

// key for routine cache
type RoutineKey = (PathBuf, String);

impl Linker {
    pub fn init(args: &Args, stdlib_path: &Path, start_group: i16) -> Self {
        Self {
            module_cache: HashMap::new(),
            stdlib_path: stdlib_path.to_path_buf(),
            start_using_this_group: start_group,
            verbose: !args.no_log && args.verbose_logs,
        }
    }
    pub fn parse_module(
        &mut self,
        module_path: &PathBuf,
        has_entry_point: bool,
    ) -> Result<Tasm, Vec<TasmError>> {
        log!(self.verbose, "> Parsing {} <", display_path(&module_path));
        // lexed tasm output
        let prev_used_groups = self.start_using_this_group;
        let mut module = self.compile_tasm_module(module_path, has_entry_point)?;
        // offsetting the starting group like this allows us to parse the routines with no group collision to begin with
        // name collision is yet to be resolved
        self.start_using_this_group += module.curr_group - prev_used_groups;

        // add to module cache as in-progress
        // use placeholder module here since it'll be returned at the end anyways
        // if it will cached, this entry should be overwritten with the actual module and marked as done.
        self.module_cache
            .insert(module_path.clone(), ({ module.clone() }, false));

        log!(self.verbose, "Got external symbols");

        let all_ext_symbols = module
            .routines
            .iter()
            .flat_map(|routine| {
                scan_referenced_symbols(routine, true)
                    .into_iter()
                    .map(|(symbol, is_in_flag)| (routine.ident.clone(), symbol, is_in_flag))
            })
            .collect::<Vec<_>>(); // any symbols whose index >= this do not get replaced

        if all_ext_symbols.is_empty() {
            // this would return here either if:
            // 1. it is the main module, where the main function will extract this value or
            // 2. it is a base dependency that is gonna get pushed to the module cache anyways
            return Ok(module);
        }

        // First resolve every reference, then write the results into the routines (below).
        // `module::symbol` means the same thing everywhere in this module, so each is resolved
        // once: (module name, symbol) -> (path of that module, value of the symbol)
        let mut resolved: HashMap<(String, String), (PathBuf, SymbolValue)> = HashMap::new();
        let mut added_routines = vec![];

        for (referenced_in, symbol, _) in all_ext_symbols.iter() {
            if symbol.is_local {
                // this branch is only entered when a routine in this module is referenced in a flag
                let Some(routine) = module.routines.iter().find(|r| r.ident == symbol.ident) else {
                    return Err(vec![TasmError {
                        etype: TasmErrorType::BadFlag,
                        file: display_path(module_path),
                        routine: referenced_in.clone(),
                        line: Some(symbol.line),
                        details: "Flag referenced a routine that does not exist".into(),
                        errcode: 43,
                        is_warn: false,
                    }]);
                };

                // also check this routine's dependencies. the routine itself is already in this
                // module, and its group is resolved in `post_link_processing`
                let mut routine_cache = HashMap::new();
                self.index_routine_deps(
                    &mut routine_cache,
                    routine,
                    &module.routines,
                    module_path,
                )?;
                continue;
            }

            let key = (symbol.root.clone(), symbol.ident.clone());
            if resolved.contains_key(&key) {
                continue;
            }

            // if external, first cache the module that the symbol is located in
            let (dependency_path, _) = self.cache_module(
                symbol,
                &module.imports[..],
                module.fname.clone(),
                module_path,
                referenced_in,
            )?;

            // get module from cache
            // here, it is guaranteed to be in the cache
            let (dependency_module, _is_done) = self.module_cache.get(&dependency_path).unwrap();

            // Only the referenced routine and what it depends on are linked (below). The routines
            // that the dependency itself pulled in from other modules are not copied over: they
            // may only be used by routines of the dependency that this module never references.
            // fetch routine and all its subsequent dependency routines.
            let mut routine_cache: HashMap<RoutineKey, Routine> = HashMap::new();

            let value = match self.find_symbol(dependency_module, symbol) {
                Ok(Symbol::Routine(r)) => {
                    // .clone() is necessary to use routine_cache mutably
                    let group = r.group;
                    let (r, dependency_routines) = (r.clone(), dependency_module.routines.clone());
                    self.index_routine_deps(
                        &mut routine_cache,
                        &r,
                        &dependency_routines,
                        &dependency_path,
                    )?;
                    SymbolValue::Group(group)
                }
                Ok(Symbol::Alias(a)) => SymbolValue::TasmValue(Box::new(a)),
                Err(e) => return Err(vec![located(e, module_path, referenced_in, symbol.line)]),
            };

            // the routines in the cache are already named after the module they come from
            added_routines.extend(routine_cache.into_values());
            resolved.insert(key, (dependency_path, value));
        }

        // write the results into this module's routines: every external argument gets its value,
        // and every external reference (also in remaps) the module it refers to
        let lookup = |symbol: &SymbolPath| {
            (!symbol.is_local)
                .then(|| resolved.get(&(symbol.root.clone(), symbol.ident.clone())))
                .flatten()
        };
        for instr in module
            .routines
            .iter_mut()
            .flat_map(|r| r.instructions.iter_mut())
        {
            for arg in instr.args.iter_mut() {
                if let TasmValue::RoutineRef(symbol) = arg
                    && let Some((path, value)) = lookup(symbol)
                {
                    symbol.assigned_value = value.clone();
                    symbol.resolved_module = Some(path.clone());
                }
            }
            for flag in instr.flags.iter_mut() {
                match &mut flag.value {
                    ExternRefsDict(entries) => {
                        for (key, value) in entries.iter_mut() {
                            for entry in [key, value] {
                                if let UnparsedFlagInt::Path(symbol) = entry
                                    && let Some((path, _)) = lookup(symbol)
                                {
                                    symbol.resolved_module = Some(path.clone());
                                }
                            }
                        }
                    }
                    ExternRefsList(entries) => {
                        for value in entries.iter_mut() {
                            if let UnparsedFlagInt::Path(symbol) = value
                                && let Some((path, _)) = lookup(symbol)
                            {
                                symbol.resolved_module = Some(path.clone())
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        module.routines.extend(added_routines);
        Ok(module)
    }

    pub fn compile_tasm_module(
        &mut self,
        path: &PathBuf,
        expect_entry_point: bool,
    ) -> Result<Tasm, Vec<TasmError>> {
        let file = match fs::read_to_string(path) {
            Ok(f) => f,
            Err(e) => {
                let msg = format!("Couldn't read file {}! {e}", display_path(&path));
                log!(self.verbose, err "{msg}");
                return Err(vec![TasmError {
                    etype: TasmErrorType::IoError,
                    file: display_path(&path),
                    routine: String::new(),
                    line: None,
                    details: msg,
                    errcode: 52,
                    is_warn: false,
                }]);
            }
        };

        let tasm = match lexer::parse_file(
            file,
            path.to_str().unwrap().to_string(),
            self.start_using_this_group,
            self.verbose,
            true,
            !expect_entry_point,
            &self.stdlib_path,
        ) {
            Ok(t) => t,
            Err(es) => return Err(es),
        };

        Ok(tasm)
    }

    pub fn cache_module(
        &mut self,
        symbol: &SymbolPath,
        parent_module_imports: &[(PathBuf, String)],
        parent_module_fname: String,
        parent_module_path: &Path,
        referenced_in: &str,
    ) -> Result<(PathBuf, String), Vec<TasmError>> {
        // this is the module identifier, not its path. look this up in the current module.
        log!(self.verbose, "called cache module with symbol {symbol:?}");
        let (dependency_path, dependency) = resolve_dependency_path(
            symbol,
            parent_module_imports,
            parent_module_path,
            self.verbose,
        )
        .map_err(|e| vec![located(e, parent_module_path, referenced_in, symbol.line)])?;

        match self.module_cache.get(&dependency_path) {
            Some((_, is_done)) => {
                if !is_done {
                    return Err(vec![TasmError {
                        etype: TasmErrorType::CircularDependency,
                        file: display_path(parent_module_path),
                        routine: referenced_in.to_string(),
                        line: Some(symbol.line),
                        details: format!(
                            "Circular dependency detected between {} and {dependency}",
                            parent_module_fname.trim_start_matches(r"\\?\")
                        ),
                        errcode: 45,
                        is_warn: false,
                    }]);
                }
            }
            None => {
                // add module to cache as completed
                let tasm = self.parse_module(&dependency_path, false)?;
                self.module_cache
                    .insert(dependency_path.clone(), (tasm, true));
            }
        }

        Ok((dependency_path, dependency))
    }

    // this function is for getting routine dependencies.
    // actually replacing the routine path specs happens in parse_module,
    // so a symbol here can refer to just a SymbolPath and also doesn't need to be mutable
    pub fn index_routine_deps(
        &mut self,
        routine_cache: &mut HashMap<RoutineKey, Routine>,
        routine: &Routine,
        local_routines: &[Routine],
        dependency_path: &PathBuf,
    ) -> Result<(), Vec<TasmError>> {
        log!(
            self.verbose,
            "Scanning {}::{} for external symbols.",
            display_path(&dependency_path),
            routine.ident
        );
        let key = (dependency_path.clone(), routine.ident.clone());
        // log this routine as "incomplete" in the cache
        routine_cache.insert(key.clone(), Routine::default());
        let symbols = scan_referenced_symbols(routine, false);
        if symbols.is_empty() {
            log!(self.verbose, "Routine has no external symbols.");
            routine_cache.insert(key, mangled(routine, dependency_path));
            return Ok(());
        }

        let this_module = self.module_cache.get(dependency_path).unwrap();
        let fname = this_module.0.fname.clone();
        let imports = this_module.0.imports.clone();

        for (symbol, _) in symbols {
            log!(self.verbose, "checking symbol {symbol:?}");
            if !symbol.is_local {
                // this branch assumes that symbol is a routine. it could also be an alias.
                let (routine_dependency_path, _) =
                    resolve_dependency_path(&symbol, &imports, dependency_path, self.verbose)
                        .map_err(|e| {
                            vec![located(e, dependency_path, &routine.ident, symbol.line)]
                        })?;

                if routine_cache
                    .contains_key(&(routine_dependency_path.clone(), symbol.ident.clone()))
                {
                    continue; // routine is confirmed to exist and we can assume that it will get parsed
                }

                if !self.module_cache.contains_key(&routine_dependency_path) {
                    self.cache_module(
                        &symbol,
                        &imports[..],
                        fname.clone(),
                        dependency_path,
                        &routine.ident,
                    )?;
                }

                let routine_dependency = self.module_cache.get(&routine_dependency_path).unwrap();
                let r = match self.find_symbol(&routine_dependency.0, &symbol) {
                    Ok(Symbol::Routine(r)) => r,
                    Ok(Symbol::Alias(_)) => continue, // alias resolved in parse_module
                    Err(e) => {
                        return Err(vec![located(
                            e,
                            dependency_path,
                            &routine.ident,
                            symbol.line,
                        )]);
                    }
                };

                self.index_routine_deps(
                    routine_cache,
                    &r.clone(),
                    &routine_dependency.0.routines.clone(),
                    &routine_dependency_path,
                )?;
            } else {
                if routine_cache.contains_key(&(dependency_path.clone(), symbol.ident.clone())) {
                    continue;
                }

                let Some(r) = local_routines.iter().find(|r| r.ident == symbol.ident) else {
                    log!(
                        self.verbose,
                        "routines in this module: {:?}",
                        local_routines
                            .iter()
                            .map(|r| r.ident.clone())
                            .collect::<Vec<_>>()
                    );
                    return Err(vec![TasmError {
                        etype: TasmErrorType::InvalidIdentifier,
                        file: display_path(dependency_path),
                        routine: routine.ident.clone(),
                        line: Some(symbol.line),
                        details: format!(
                            "Unable to find routine {}::{}",
                            symbol.root, symbol.ident
                        ),
                        errcode: 37,
                        is_warn: false,
                    }]);
                };
                self.index_routine_deps(routine_cache, r, local_routines, dependency_path)?;
            }
        }

        routine_cache.insert(key, mangled(routine, dependency_path));
        Ok(())
    }

    /// Links the module and returns the last routine group that it uses.
    pub fn post_link_processing(
        &self,
        module: &mut Tasm,
        module_path: &Path,
    ) -> Result<i16, Vec<TasmError>> {
        // these happen here:
        // * remove duplicate routines and compress the routine groups
        // * re-parse ExternRefsDict and ExternRefsList flags with new aliases
        // * re-scan instructions with placeholder fn

        let mut errors = vec![];

        // A routine is copied in once for every reference to it, so keep one copy of each.
        // Copies are recognised by their name, which is mangled with the module that defines
        // the routine (`<path>::<ident>`), not by their group
        module.routines.sort_by_key(|a| a.group);
        let mut linked = HashSet::new();
        module.routines.retain(|r| linked.insert(r.ident.clone()));
        // every routine has its own group (`_init` has none). two routines with the same group
        // would be one routine in the level, so this is a bug in the compiler
        let mut group_owners: HashMap<i16, &str> = HashMap::new();
        for r in module.routines.iter().filter(|r| r.ident != INIT_ROUTINE) {
            if let Some(other) = group_owners.insert(r.group, &r.ident) {
                panic!(
                    "internal error: routines {} and {} were both given group {}",
                    crate::core::display_name(other),
                    crate::core::display_name(&r.ident),
                    r.group
                );
            }
        }

        // Routine groups are rewritten exactly where a value is known to come from a routine
        // (`Routine::group`, routine references in arguments and in dict flags), so group literals
        // like `g5` and plain IDs in remaps are never changed.
        let group_map = compressed_group_map(&module.routines, module.group_offset);
        let last_group = group_map
            .values()
            .copied()
            .max()
            .unwrap_or(module.group_offset);
        // a group without a mapping belongs to a routine that was never linked.
        // `referenced_in` and `line` are where `symbol` is referenced.
        let regroup = |group: i16,
                       symbol: &str,
                       referenced_in: &str,
                       line: usize,
                       errors: &mut Vec<TasmError>|
         -> i16 {
            match group_map.get(&group) {
                Some(&g) => g,
                None => {
                    let (file, routine) = routine_location(referenced_in, module_path);
                    errors.push(TasmError {
                        etype: TasmErrorType::RoutineNotLinked,
                        file,
                        routine,
                        line: Some(line),
                        details: format!(
                            "Routine {symbol} is referenced but was not linked into the program"
                        ),
                        errcode: 40,
                        is_warn: false,
                    });
                    0
                }
            }
        };
        for routine in module.routines.iter_mut() {
            if let Some(&g) = group_map.get(&routine.group) {
                routine.group = g;
            }
        }

        let resolve_unparsed_entry = |foreign_key: &UnparsedFlagInt,
                                      errors: &mut Vec<TasmError>,
                                      routine_ident: &str|
         -> i32 {
            match foreign_key {
                UnparsedFlagInt::Path(p) => {
                    // this can be either a routine id or an alias
                    // since an alias and routine can't have a name collision, order shouldn't matter here
                    let dep_name = match &p.is_local {
                        false => &p.root,
                        true => {
                            return regroup(
                                p.get_group().unwrap(),
                                &p.ident,
                                routine_ident,
                                p.line,
                                errors,
                            ) as i32;
                        }
                    };

                    // the module was found while linking the module this remap is written in
                    // list_flag currently trips this error when using an imported flag. not sure why.
                    let dep_path = match &p.resolved_module {
                        Some(dep) => dep,
                        None => {
                            let (file, routine) = routine_location(routine_ident, module_path);
                            errors.push(TasmError {
                                etype: TasmErrorType::ModuleNotFound,
                                file,
                                routine,
                                line: Some(p.line),
                                details: format!("Unable to find dependency {dep_name}"),
                                errcode: 39,
                                is_warn: false,
                            });
                            return 0;
                        }
                    };

                    let symbol_name = p.ident.clone();
                    let dep_module = self.module_cache.get(dep_path).unwrap();

                    match self.find_symbol(&dep_module.0, p) {
                        Ok(Symbol::Routine(r)) => regroup(
                            r.group,
                            &format!("{dep_name}::{symbol_name}"),
                            routine_ident,
                            p.line,
                            errors,
                        ) as i32,
                        Ok(Symbol::Alias(a)) => match a {
                            // an ID literal is kept as is, a routine of the dependency gets its linked group
                            TasmValue::CollBlock(Hitbox::CollBlock(b)) => b as i32,
                            TasmValue::Counter(c) => c as i32,
                            TasmValue::GDItem(i) => i.id() as i32,
                            TasmValue::Group(g) => g as i32,
                            TasmValue::Timer(t) => t as i32,
                            TasmValue::Number(n) if n.fract() == 0.0 => n as i32,
                            _ => {
                                if let TasmValue::String(s) = a
                                    && let Some(g) =
                                        dep_module.0.routine_group_map.get(&s).map(|&g| {
                                            regroup(
                                                g,
                                                &format!("{dep_name}::{s}"),
                                                routine_ident,
                                                p.line,
                                                errors,
                                            ) as i32
                                        })
                                {
                                    g
                                } else {
                                    let (file, routine) =
                                        routine_location(routine_ident, module_path);
                                    errors.push(TasmError {
                                        etype: TasmErrorType::InvalidIdentifier,
                                        file,
                                        routine,
                                        line: Some(p.line),
                                        details: format!("Invalid external alias dict value"),
                                        errcode: 41,
                                        is_warn: false,
                                    });
                                    0
                                }
                            }
                        },
                        Err(e) => {
                            let (file, routine) = routine_location(routine_ident, module_path);
                            errors.push(TasmError {
                                file,
                                routine,
                                line: Some(p.line),
                                ..e
                            });
                            0
                        }
                    }
                }
                UnparsedFlagInt::Int(i) | UnparsedFlagInt::Item(i) => *i,
            }
        };

        // (routine index, instruction index, remap keys written as items) of every remapping spawn
        let mut item_remaps: Vec<(usize, usize, Vec<i32>)> = vec![];

        for (routine_idx, routine) in module.routines.iter_mut().enumerate() {
            'instrs: for (instr_idx, instr) in routine.instructions.iter_mut().enumerate() {
                // replace old symbol references before searching for handler fn
                for arg in instr.args.iter_mut() {
                    if let TasmValue::RoutineRef(symbol) = arg {
                        // all external symbols should have already been linked,
                        // therefore all of these symbols must have a known group

                        *arg = if !symbol.has_known_value() {
                            // every external argument gets its value while its module is linked,
                            // so this only happens for routines read from a module that was
                            // still being linked (5.16). look the symbol up in the module that
                            // was found for it then
                            let module = symbol.root.clone();
                            let Some(dep_module) = symbol
                                .resolved_module
                                .as_ref()
                                .and_then(|path| self.module_cache.get(path))
                            else {
                                let (file, rname) = routine_location(&routine.ident, module_path);
                                errors.push(TasmError {
                                    etype: TasmErrorType::ModuleNotFound,
                                    file,
                                    routine: rname,
                                    line: Some(symbol.line),
                                    details: format!("Unable to find dependency {module}"),
                                    errcode: 39,
                                    is_warn: false,
                                });
                                continue 'instrs;
                            };

                            // find some value (?)
                            let value = match self.find_symbol(&dep_module.0, symbol) {
                                Ok(Symbol::Routine(r)) => TasmValue::Group(regroup(
                                    r.group,
                                    &format!("{module}::{}", symbol.ident),
                                    &routine.ident,
                                    symbol.line,
                                    &mut errors,
                                )),
                                Ok(Symbol::Alias(a)) => a,
                                Err(e) => {
                                    let (file, rname) =
                                        routine_location(&routine.ident, module_path);
                                    errors.push(TasmError {
                                        file,
                                        routine: rname,
                                        line: Some(symbol.line),
                                        ..e
                                    });
                                    continue 'instrs;
                                }
                            };
                            value
                        } else if let Some(group) = symbol.get_group() {
                            // a routine (an alias value stays as it is, even if it is a group)
                            TasmValue::Group(regroup(
                                group,
                                &symbol.ident,
                                &routine.ident,
                                symbol.line,
                                &mut errors,
                            ))
                        } else {
                            symbol.get_value().unwrap()
                        };
                    }
                }

                if instr.handler_fn as usize == placeholder_panic_fn as *const () as usize {
                    // find the handler function

                    let (file, rname) = routine_location(&routine.ident, module_path);
                    match find_handler_for_instr(instr, &file, rname) {
                        Ok(f) => instr.handler_fn = f,
                        Err(e) => {
                            errors.push(e);
                            continue;
                        }
                    };
                }

                let rtn_ident = &routine.ident;

                // replace all ExternRefsDict flags with Dicts since they are now linked and ready to be used in trigger constructors
                for flag in &mut instr.flags {
                    match &flag.value {
                        ExternRefsDict(unparsed) => {
                            let item_keys = unparsed
                                .iter()
                                .filter_map(|(key, _)| match key {
                                    UnparsedFlagInt::Item(id) => Some(*id),
                                    _ => None,
                                })
                                .collect::<Vec<_>>();
                            if flag.ident == "remap" && !item_keys.is_empty() {
                                item_remaps.push((routine_idx, instr_idx, item_keys));
                            }
                            flag.value = FlagValue::Dict(
                                unparsed
                                    .iter()
                                    .map(|(foreign_key, foreign_value)| {
                                        (
                                            resolve_unparsed_entry(
                                                foreign_key,
                                                &mut errors,
                                                rtn_ident,
                                            ),
                                            resolve_unparsed_entry(
                                                foreign_value,
                                                &mut errors,
                                                rtn_ident,
                                            ),
                                        )
                                    })
                                    .collect(),
                            );
                        }
                        ExternRefsList(unparsed) => {
                            flag.value = FlagValue::List(
                                unparsed
                                    .iter()
                                    .map(|foreign_value| {
                                        resolve_unparsed_entry(
                                            foreign_value,
                                            &mut errors,
                                            rtn_ident,
                                        )
                                    })
                                    .collect::<Vec<_>>(),
                            );
                        }
                        _ => {}
                    }
                }
            }
        }

        // add the INCLUDEs of every imported module to this module's _init, once each

        // the object string of an INCLUDE, as the duplicate check compares it
        let included_object = |instr: &Instruction| match instr.args.first() {
            Some(TasmValue::String(s)) => Some(s.trim().trim_matches(';').to_string()),
            _ => None,
        };

        // objects this module includes itself are not added again
        let mut seen: HashSet<String> = module
            .routines
            .iter()
            .filter(|r| r.ident == INIT_ROUTINE)
            .flat_map(|r| r.instructions.iter())
            .filter(|i| i.ident == InstrIdent::INCLUDE)
            .filter_map(included_object)
            .collect();

        // visit the modules in path order, not in the cache's (random) order, so that the same
        // program always gives the same level
        let mut dependencies = self
            .module_cache
            .iter()
            .filter(|(path, _)| path.as_path() != module_path)
            .collect::<Vec<_>>();
        dependencies.sort_by(|(a, _), (b, _)| a.cmp(b));

        let mut added_objects = vec![];
        for (_, (dependency, _)) in dependencies {
            let Some(init) = dependency.routines.iter().find(|r| r.ident == INIT_ROUTINE) else {
                continue;
            };

            for instr in init
                .instructions
                .iter()
                .filter(|i| i.ident == InstrIdent::INCLUDE)
            {
                // the same object from two modules (e.g. two libraries that share a
                // particle) is placed once. a malformed INCLUDE has no string and is kept
                if included_object(instr).is_none_or(|obj| seen.insert(obj)) {
                    added_objects.push(instr.clone());
                }
            }
        }

        match module.routines.iter_mut().find(|r| r.ident == INIT_ROUTINE) {
            Some(r) => r.instructions.extend_from_slice(&added_objects),
            None => {
                module.routines.push(Routine {
                    ident: INIT_ROUTINE.into(),
                    group: 0,
                    instructions: added_objects,
                });
            }
        }

        if errors.is_empty() {
            let warnings = remapped_group_warnings(&module.routines, &item_remaps, &module.fname);
            module.errors.extend(warnings);
            Ok(last_group)
        } else {
            Err(errors)
        }
    }

    fn find_symbol<'b>(
        &self,
        tasm: &'b Tasm,
        symbol: &SymbolPath,
    ) -> Result<Symbol<'b>, TasmError> {
        match tasm.routines.iter().find(|r| r.ident == symbol.ident) {
            Some(r) => Ok(Symbol::Routine(r)),
            None => match tasm
                .defined_aliases
                .iter()
                .find(|(a, _)| **a == symbol.ident)
            {
                Some((_, alias_value)) => {
                    match tasm.routines.iter().find(|r| r.ident == *alias_value) {
                        Some(r) => Ok(Symbol::Routine(r)), // if the alias refers to a local routine
                        None => match TasmValue::to_value(alias_value) {
                            Ok(TasmValue::RoutineRef(r)) => Err(TasmError {
                                etype: TasmErrorType::AliasToImportedRoutine,
                                file: tasm.fname.clone(),
                                routine: "_init".to_string(),
                                line: Some(symbol.line),
                                details: format!(
                                    "Cannot reference the imported routine `{}::{}` through the external alias `{}::{}`.",
                                    r.root.trim_start_matches(r"\\?\"),
                                    r.ident,
                                    symbol.root,
                                    symbol.ident
                                ),
                                errcode: 50,
                                is_warn: false,
                            }),
                            Ok(v) => Ok(Symbol::Alias(v)),
                            Err((etype, msg, code)) => Err(TasmError {
                                etype: etype.into(),
                                file: tasm.fname.clone(),
                                routine: "_init".into(),
                                line: Some(symbol.line),
                                details: msg,
                                errcode: code,
                                is_warn: false,
                            }),
                        },
                    }
                }
                None => Err(TasmError {
                    etype: TasmErrorType::InvalidIdentifier,
                    file: tasm.fname.clone(),
                    routine: "".into(),
                    line: None,
                    details: format!("Unable to find symbol {}::{}", symbol.root, symbol.ident),
                    errcode: 35,
                    is_warn: false,
                }),
            },
        }
    }
}

// tuple of (path, is in flag )
pub fn scan_referenced_symbols(
    routine: &Routine,
    ignore_local_symbols_in_args: bool,
) -> Vec<(SymbolPath, bool)> {
    let mut symbols = vec![];
    for instr in routine.instructions.iter() {
        // symbols: alias, routine
        // aliases are resolved* in lexing stage so we only care about routine idents
        symbols.extend(instr.args.iter().filter_map(|v| match v {
            TasmValue::RoutineRef(r) if !ignore_local_symbols_in_args || !r.is_local => {
                Some((r.clone(), false))
            }
            _ => None,
        }));

        symbols.extend(
            instr
                .flags
                .iter()
                .filter_map(|f| match &f.value {
                    FlagValue::ExternRefsDict(e) => Some(
                        e.iter()
                            .flat_map(|(a, b)| [a, b])
                            .filter_map(|entry| match entry {
                                UnparsedFlagInt::Int(_) | UnparsedFlagInt::Item(_) => None,
                                UnparsedFlagInt::Path(p) => Some((p.clone(), true)),
                            })
                            .collect::<Vec<_>>(),
                    ),
                    FlagValue::ExternRefsList(e) => Some(
                        e.iter()
                            .filter_map(|entry| match entry {
                                UnparsedFlagInt::Int(_) | UnparsedFlagInt::Item(_) => None,
                                UnparsedFlagInt::Path(p) => Some((p.clone(), true)),
                            })
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .flatten(),
        );
    }
    symbols
}

/// Intended to be used for module paths specifically (i.e. the symbol should be external)
pub fn resolve_dependency_path(
    symbol: &SymbolPath,
    imports: &[(PathBuf, String)],
    parent_module_path: &Path,
    verbose: bool,
) -> Result<(PathBuf, String), TasmError> {
    let dependency = symbol.root.clone();
    // the name a module is imported as (its file name, or the name given with `as`). the lexer
    // makes sure that a name refers to one file per module
    let dependency_path = match imports.iter().find(|(_, name)| *name == dependency) {
        Some((path, _)) => {
            let mut mpath = parent_module_path
                .parent()
                .unwrap_or(&PathBuf::new())
                .join(path);
            mpath.add_extension("tasm");
            match mpath.canonicalize() {
                Ok(m) => m,
                Err(e) => {
                    return Err(TasmError {
                        etype: TasmErrorType::ModuleNotFound,
                        file: display_path(parent_module_path),
                        routine: "_init".into(),
                        line: Some(symbol.line),
                        details: format!(
                            "Unable to resolve path for module {} in {}: {e}",
                            display_path(path),
                            display_path(&parent_module_path),
                        ),
                        errcode: 43,
                        is_warn: false,
                    });
                }
            }
        }
        None => {
            log!(verbose, "imports: {imports:#?}");
            return Err(TasmError {
                etype: TasmErrorType::ModuleNotFound,
                file: display_path(parent_module_path),
                routine: "_init".into(),
                line: Some(symbol.line),
                details: format!("Unable to find module {dependency}.",),
                errcode: 38,
                is_warn: false,
            });
        }
    };

    Ok((dependency_path, dependency))
}

/// `routine`, named `<module path>::<ident>` after the module that defines it, so that routines
/// from different modules can't collide and labels and warnings point at the right file.
fn mangled(routine: &Routine, module_path: &Path) -> Routine {
    let name = format!(
        "{}::{}",
        module_path.to_str().unwrap().trim_start_matches(r"\\?\"),
        routine.ident
    );
    routine.clone().ident(&name)
}

/// Maps the group of every routine in `routines` onto consecutive groups after `group_offset`,
/// keeping their order.
///
/// Every module is lexed with a group for each of its routines, but only the routines that are
/// referenced get linked into the program, which leaves holes in the group range. Groups are
/// handed out in module order, so the main module's routines (which are all kept) come first
/// and map onto themselves; only the groups of linked library routines move down.
pub fn compressed_group_map(routines: &[Routine], group_offset: i16) -> HashMap<i16, i16> {
    let mut groups = routines
        .iter()
        .filter(|r| r.ident != INIT_ROUTINE && r.group > 0)
        .map(|r| r.group)
        .collect::<Vec<_>>();
    groups.sort_unstable();
    groups.dedup();
    groups
        .into_iter()
        .zip(group_offset + 1..)
        .collect::<HashMap<_, _>>()
}

/// Whether an instruction spawns its target routine(s) with `reset remap`, so remaps from the
/// spawn that started it don't reach them.
fn resets_remaps(instr: &Instruction) -> bool {
    instr
        .flags
        .iter()
        .any(|f| f.ident.ends_with("noremap") && matches!(f.value, FlagValue::Bool(true)))
}

/// Warnings (E0049) for spawns whose `remap` maps an ID written as an item (`t3`) that is also
/// a group used by the code it spawns.
///
/// GD applies a remap to every ID type, so `remap: {t3 = t10}` also turns every reference to
/// group 3 into group 10. This is easy to hit after group compression, since linked library
/// routines get small groups that often match the low IDs used for arguments.
///
/// `item_remaps` holds (routine index, instruction index, remap keys written as items). Routines
/// must have their linked groups, and routine arguments must be resolved to groups.
pub fn remapped_group_warnings(
    routines: &[Routine],
    item_remaps: &[(usize, usize, Vec<i32>)],
    main_file: &str,
) -> Vec<TasmError> {
    let routine_by_group = routines
        .iter()
        .enumerate()
        .filter(|(_, r)| r.group > 0)
        .map(|(i, r)| (r.group, i))
        .collect::<HashMap<_, _>>();
    let name = |idx: usize| crate::core::display_name(&routines[idx].ident);

    let mut warnings = vec![];
    for (routine_idx, instr_idx, keys) in item_remaps {
        let spawn = &routines[*routine_idx].instructions[*instr_idx];
        let Some(TasmValue::Group(target)) = spawn.args.first() else {
            continue;
        };
        let Some(&target_idx) = routine_by_group.get(target) else {
            continue;
        };

        // walk every routine the remap reaches; report the first use of each remapped group
        let mut reported = vec![];
        let mut visited = vec![target_idx];
        let mut queue = vec![target_idx];
        while let Some(idx) = queue.pop() {
            for instr in &routines[idx].instructions {
                for arg in &instr.args {
                    let TasmValue::Group(g) = arg else { continue };
                    let g = *g as i32;
                    if keys.contains(&g) && !reported.contains(&g) {
                        reported.push(g);
                        let used_as = match routine_by_group.get(&(g as i16)) {
                            Some(&r) => format!("routine {}", name(r)),
                            None => format!("g{g}"),
                        };
                        warnings.push(remap_warning(
                            &routines[*routine_idx].ident,
                            main_file,
                            spawn.line_number,
                            format!(
                                "Remapping ID {g} also remaps group {g} ({used_as}, used by {}), \
                                 since GD remaps every ID type. Use an ID that isn't a group of \
                                 the spawned code (see `tasmc -l`), or copy the result after the \
                                 spawn instead.",
                                name(idx),
                            ),
                        ));
                    }
                    if resets_remaps(instr) {
                        continue;
                    }
                    if let Some(&next) = routine_by_group.get(&(g as i16))
                        && !visited.contains(&next)
                    {
                        visited.push(next);
                        queue.push(next);
                    }
                }
            }
        }
    }
    warnings
}

fn remap_warning(routine_ident: &str, main_file: &str, line: usize, details: String) -> TasmError {
    // imported routines are mangled as `<canonical path>::<ident>`; their line numbers belong
    // to that file
    let file = match routine_ident.rsplit_once("::") {
        Some((path, _)) => path.trim_start_matches(r"\\?\"),
        None => main_file,
    };
    TasmError {
        etype: TasmErrorType::RemappedGroup,
        file: file.to_string(),
        routine: crate::core::display_name(routine_ident),
        line: Some(line),
        details,
        errcode: 49,
        is_warn: true,
    }
}

fn find_handler_for_instr(
    instr: &Instruction,
    fname: &str,
    curr_routine: String,
) -> Result<HandlerFn, TasmError> {
    let args = &instr.args;
    match instr
        .ident
        .argsets()
        .find(|&(sig, _)| fits_arg_signature(args, sig))
        .map(|v| v.1)
    {
        Some(handler) => Ok(handler),
        None => {
            let argtypes = &args.iter().map(|a| a.get_type()).collect::<Vec<_>>();
            // otherwise, error
            Err(TasmError {
                etype: TasmErrorType::InvalidInstruction,
                file: fname.to_owned(),
                routine: curr_routine,
                line: Some(instr.line_number),
                details: format!(
                    "Instruction {} has no argument handler for the argset {argtypes:?}",
                    instr.ident
                ),
                errcode: 42,
                is_warn: false,
            })
        }
    }
}

/// Moves an error about a reference to where the reference is
fn located(e: TasmError, file: &Path, routine: &str, line: usize) -> TasmError {
    TasmError {
        file: display_path(file),
        routine: routine.to_string(),
        line: Some(line),
        ..e
    }
}

/// The file and plain name of a linked routine. Routines of the main module keep their name,
/// the others are mangled as `<path>::<name>` (see `mangled`).
fn routine_location(ident: &str, main_path: &Path) -> (String, String) {
    match ident.rsplit_once("::") {
        Some((file, name)) => (file.to_string(), name.to_string()),
        None => (display_path(main_path), ident.to_string()),
    }
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string()
}

enum Symbol<'a> {
    Routine(&'a Routine),
    Alias(TasmValue),
}
