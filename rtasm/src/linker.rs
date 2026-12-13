use std::{collections::HashMap, fs, path::PathBuf};

use crate::{
    core::{
        HandlerFn,
        consts::INIT_ROUTINE,
        error::{TasmError, TasmErrorType},
        flags::{
            FlagValue::{self, ExternRefsDict},
            UnparsedDictFlagEntry, resolve_flag_int,
        },
        print_errors,
        structs::{
            Instruction, Routine, SymbolPath, SymbolPathIdentifier, SymbolValue, Tasm, TasmValue,
            fits_arg_signature,
        },
    },
    instr::{INSTR_SPEC, placeholder_panic_fn},
    lexer, log,
};
use anyhow::{Result, anyhow};

use crate::Args;

pub struct Linker<'a> {
    args: &'a Args,
    pub module_cache: HashMap<PathBuf, (Tasm, bool)>,
    pub dependency_map: HashMap<String, PathBuf>,
    stdlib_path: PathBuf,
    start_using_this_group: i16,
    silent: bool,
}

impl<'a> Linker<'a> {
    pub fn init(args: &'a Args, stdlib_path: &PathBuf, start_group: i16) -> Self {
        Self {
            args,
            module_cache: HashMap::new(),
            dependency_map: HashMap::new(),
            stdlib_path: stdlib_path.clone(),
            start_using_this_group: start_group,
            silent: !args.no_log && args.verbose_logs,
        }
    }
    pub fn parse_module(
        &mut self,
        module_path: &PathBuf,
        has_entry_point: bool,
    ) -> Result<(Tasm, i16)> {
        log!(self.silent, "Parsing {}", module_path.to_str().unwrap());
        // lexed tasm output
        let prev_used_groups = self.start_using_this_group;
        let mut module =
            self.compile_tasm_module(&module_path, has_entry_point, prev_used_groups)?;
        // offsetting the starting group like this allows us to parse the routines with no group collision to begin with
        // name collision is yet to be resolved
        self.start_using_this_group += module.curr_group - prev_used_groups;

        // add to module cache as in-progress
        // use placeholder module here since it'll be returned at the end anyways
        // if it will cached, this entry should be overwritten with the actual module and marked as done.
        self.module_cache
            .insert(module_path.clone(), ({ module.clone() }, false));

        log!(self.silent, "Got external symbols");

        let all_ext_symbols = module
            .routines
            .iter()
            .map(|routine| scan_referenced_symbols(routine, true))
            .flatten()
            .map(|v| v) // idx: replace value after done parsing (index into this list from index in all_ext_symbols)
            .collect::<Vec<_>>(); // any symbols whose index >= this do not get replaced
        // all_ext_symbols.retain(|s| s.is_external());

        if all_ext_symbols.is_empty() {
            // this would return here either if:
            // 1. it is the main module, where the main function will extract this value or
            // 2. it is a base dependency that is gonna get pushed to the module cache anyways
            return Ok((module, self.start_using_this_group));
        }

        let module_routines_clone = module.routines.clone();

        // collect mutable references here
        let mut ext_symbols = {
            module
                .routines
                .iter_mut()
                .map(|routine| scan_referenced_symbols_mut(routine))
                .flatten()
                .map(|v| v) // idx: replace value after done parsing (index into this list from index in all_ext_symbols)
                .collect::<Vec<_>>()
        };

        // ext_symbols.retain(|s| s.is_external_symbol());
        let mut added_routines = vec![];

        let mut mut_symbols_array_idx = 0;
        // evaluate external symbols from here
        for (symbol, is_in_flag) in all_ext_symbols.iter() {
            // symbol may be either external or local
            // if local, we need to find the routine in this module and cache that routine.
            if !symbol.is_external() {
                // this branch is only entered when a routine in this module is referenced in a flag
                let routine_ident = &symbol.ident;
                let routine = match module_routines_clone
                    .iter()
                    .find(|&r| r.ident == *routine_ident)
                {
                    Some(r) => r.clone(),
                    None => {
                        return Err(anyhow!(
                            "[E0043] Flag references a routine that does not exist."
                        ));
                    }
                };

                // also get this routine's dependencies
                let mut routine_cache = HashMap::new();
                let local_routines = &module_routines_clone;
                self.index_routine_deps(
                    &mut routine_cache,
                    &routine,
                    local_routines,
                    // this module
                    &module_path,
                    &symbol.clone(),
                )?;

                // aliases will be resolved in `post_processing`

                continue;
            }

            // if external, first cache the module that the symbol is located in
            let (dependency_path, dependency) = self.cache_module(
                &symbol,
                &module.imports[..],
                module.fname.clone(),
                &module_path,
            )?;
            self.dependency_map
                .insert(symbol.root.clone().unwrap(), dependency_path.clone());

            // get module from cache
            // here, it is guaranteed to be in the cache
            let (dependency_module, _is_done) = self.module_cache.get(&dependency_path).unwrap();

            // Only the referenced routine and what it depends on are linked (below). The routines
            // that the dependency itself pulled in from other modules are not copied over: they
            // may only be used by routines of the dependency that this module never references.
            // fetch routine and all its subsequent dependency routines.
            // element: (routine, is done)
            let mut routine_cache: HashMap<SymbolPathIdentifier, (Routine, bool)> = HashMap::new();
            let replace_with_value = match dependency_module
                .routines
                .iter()
                .find(|r| &r.ident == &symbol.ident)
            {
                Some(r) => {
                    let external_routine = r.clone();
                    // routines in the same module as that external routine
                    // .clone() is necessary to use routine_cache mutably
                    let local_routines = &dependency_module.routines.clone();

                    self.index_routine_deps(
                        &mut routine_cache,
                        &external_routine,
                        local_routines,
                        &dependency_path,
                        &symbol.clone(),
                    )?;
                    // replace existing symbol with this value
                    SymbolValue::Group(routine_cache.get(&symbol.hashable()).unwrap().0.group)
                }
                None => {
                    // could be referencing an alias
                    match dependency_module
                        .defined_aliases
                        .iter()
                        .find(|r| r.0 == &symbol.ident)
                    {
                        Some((_, alias_value)) => {
                            // since alias values cannot be cloned, we know that the alias must be defined in this module.
                            match TasmValue::to_value(&alias_value) {
                                Ok(v) => SymbolValue::TasmValue(Box::new(v)),
                                Err((etype, msg, code)) => {
                                    return Err(anyhow!("[E{code:0>4}] {etype:?} {msg}"));
                                }
                            }
                        }
                        None => {
                            return Err(anyhow!(
                                "[E0035] Unable to find symbol {dependency}::{}",
                                symbol.ident
                            ));
                        }
                    }
                }
            };

            // now, routine_cache has all the routines this one needs
            // mangle all names to prevent name collisions.

            if !is_in_flag {
                // this symbol is now resolved and we can turn it into a routine ident
                if let TasmValue::RoutineRef(r) = &mut ext_symbols[mut_symbols_array_idx] {
                    r.assigned_value = replace_with_value;
                }
                mut_symbols_array_idx += 1;
            }
            // the routines in the cache are already named after the module they come from
            // defer pushing to module's routines to avoid creating two simultaneous mutable references
            for (dep_routine, _) in routine_cache.into_values() {
                added_routines.push(dep_routine);
            }
        }

        module.routines.extend(added_routines);
        Ok((module, self.start_using_this_group))
    }

    pub fn compile_tasm_module(
        &mut self,
        path: &PathBuf,
        expect_entry_point: bool,
        start_group: i16,
    ) -> Result<Tasm> {
        let file = match fs::read_to_string(&path) {
            Ok(f) => f,
            Err(e) => {
                let msg = format!("Couldn't read file {path:?}! {e}");
                log!(self.silent, err "{msg}");
                return Err(anyhow!("{msg}"));
            }
        };

        let tasm = match lexer::parse_file(
            file,
            path.to_str().unwrap().to_string(),
            start_group,
            self.args.verbose_logs && !self.args.no_log,
            true,
            !expect_entry_point,
            &self.stdlib_path,
        ) {
            Ok(t) => t,
            Err(es) => {
                if !self.args.no_log {
                    print_errors(
                        es,
                        &format!("[E0044] Unable to compile {}", &path.display()),
                    );
                }
                return Err(anyhow!("lexing failed"));
            }
        };

        Ok(tasm)
    }

    pub fn cache_module(
        &mut self,
        symbol: &SymbolPath,
        parent_module_imports: &[PathBuf],
        parent_module_fname: String,
        parent_module_path: &PathBuf,
    ) -> Result<(PathBuf, String)> {
        // this is the module identifier, not its path. look this up in the current module.
        log!(self.silent, "called cache module with symbol {symbol:?}");
        let (dependency_path, dependency) =
            resolve_dependency_path(symbol, parent_module_imports, parent_module_path)?;

        match self.module_cache.get(&dependency_path) {
            Some((_mod, is_done)) => {
                if !is_done {
                    return Err(anyhow!(
                        "[E0045] Circular dependency detected between {} and {dependency}",
                        parent_module_fname
                    ));
                }
            }
            None => {
                // add module to cache
                let module = self.parse_module(&dependency_path, false)?;

                // push filler entry to mark it as done
                self.module_cache
                    .insert(dependency_path.clone(), (module.0, true));
            }
        }

        Ok((dependency_path, dependency))
    }

    // this function is for getting routine dependencies.
    // actually replacing the routine path specs happens in parse_module,
    // so a symbol here can refer to just a SymbolPath and also doesn't need to be mutable
    pub fn index_routine_deps(
        &mut self,
        routine_cache: &mut HashMap<SymbolPathIdentifier, (Routine, bool)>,
        // routine that is being scanned
        routine: &Routine,
        local_routines: &[Routine],
        dependency_path: &PathBuf,
        symbol_path: &SymbolPath,
    ) -> Result<()> {
        // as a rust developer, using all of these .clone()s feels like driving a stake through my heart.
        // this langauge was made to be performant and memory safe, yet here i am sacrificing the former
        // in favour of the latter. this code will likely be refactored due to being too slow.
        log!(
            self.silent,
            "Scanning {dependency_path:?}::{} for external symbols.",
            routine.ident
        );
        // log this routine as "incomplete" in the cache
        routine_cache.insert(symbol_path.hashable(), (Routine::default(), false));
        let symbols = scan_referenced_symbols(routine, false);
        if symbols.is_empty() {
            log!(self.silent, "Routine has no external symbols.");
            routine_cache.insert(
                symbol_path.hashable(),
                (mangled(routine, dependency_path), true),
            );
            return Ok(());
        }

        let this_module = self.module_cache.get(dependency_path).unwrap();
        let fname = this_module.0.fname.clone();
        let imports = this_module.0.imports.clone();

        for (symbol, _) in symbols {
            log!(self.silent, "checking symbol {symbol:?}");
            if let Some(_) = routine_cache.get(&symbol.hashable()) {
                continue; // routine is confirmed to exist and we can assume that it will get parsed
            }

            if symbol.is_external() {
                // this branch assumes that symbol is a routine. it could also be an alias.
                let (routine_dependency_path, _) =
                    resolve_dependency_path(&symbol, &imports, dependency_path)?;

                if let None = self.module_cache.get(&routine_dependency_path) {
                    self.cache_module(&symbol, &imports[..], fname.clone(), &dependency_path)?;
                }

                let routine_dependency = self.module_cache.get(&routine_dependency_path).unwrap();
                let routines = routine_dependency.0.routines.clone();
                let aliases = routine_dependency.0.defined_aliases.clone();

                match routines.iter().find(|r| r.ident == symbol.ident) {
                    Some(r) => {
                        self.index_routine_deps(
                            routine_cache,
                            r,
                            &routines,
                            &routine_dependency_path,
                            &symbol,
                        )?;
                    }
                    None => {
                        if let Some(_) = aliases.iter().find(|(a, _)| **a == symbol.ident) {
                            // alias will be replaced in parse_module.
                            continue;
                        }
                        return Err(anyhow!(
                            "[E0036] Unable to find routine {}::{}",
                            symbol.root.unwrap_or("<Module>".to_string()),
                            symbol.ident
                        ));
                    }
                }
            } else {
                match local_routines.iter().find(|r| r.ident == symbol.ident) {
                    Some(r) => {
                        self.index_routine_deps(
                            routine_cache,
                            r,
                            local_routines,
                            dependency_path,
                            &symbol,
                        )?;
                    }
                    None => {
                        log!(
                            self.silent,
                            "routines in this module: {:?}",
                            local_routines
                                .iter()
                                .map(|r| r.ident.clone())
                                .collect::<Vec<_>>()
                        );
                        return Err(anyhow!(
                            "[E0037] Unable to find routine {}::{}",
                            symbol.root.unwrap_or("<Module>".to_string()),
                            symbol.ident
                        ));
                    }
                }
            }
        }

        routine_cache.insert(
            symbol_path.hashable(),
            (mangled(routine, dependency_path), true),
        );
        Ok(())
    }

    /// Links the module and returns the last routine group that it uses.
    pub fn post_link_processing(
        &mut self,
        module: &mut Tasm,
        module_path: PathBuf,
    ) -> Result<i16, Vec<String>> {
        // these happen here:
        // * remove duplicate routines and compress the routine groups
        // * re-parse ExternRefDict flags with new aliases
        // * re-scan instructions with placeholder fn

        let mut errors = vec![];

        // dedup copied routines
        module.routines.sort_by(|a, b| a.group.cmp(&b.group));
        module.routines.dedup_by(|a, b| a.group == b.group);

        // Routine groups are rewritten exactly where a value is known to come from a routine
        // (`Routine::group`, routine references in arguments and in dict flags), so group literals
        // like `g5` and plain IDs in remaps are never changed.
        let group_map = compressed_group_map(&module.routines, module.group_offset);
        let last_group = group_map
            .values()
            .copied()
            .max()
            .unwrap_or(module.group_offset);
        // a group without a mapping belongs to a routine that was never linked
        let regroup = |group: i16, symbol: &str, errors: &mut Vec<String>| -> i16 {
            match group_map.get(&group) {
                Some(&g) => g,
                None => {
                    errors.push(format!(
                    "{} [E0040] Routine {symbol} is referenced but was not linked into the program",
                    module_path.to_string_lossy()
                ));
                    0
                }
            }
        };
        for routine in module.routines.iter_mut() {
            if let Some(&g) = group_map.get(&routine.group) {
                routine.group = g;
            }
        }

        let resolve_unparsed_entry = |foreign_key: &UnparsedDictFlagEntry,
                                      errors: &mut Vec<String>|
         -> i32 {
            match foreign_key {
                UnparsedDictFlagEntry::Path(p) => {
                    // this can be either a routine id or an alias
                    // since an alias and routine can't have a name collision, order shouldn't matter here
                    let dep_name = match &p.root {
                        Some(r) => r,
                        None => return regroup(p.get_group().unwrap(), &p.ident, errors) as i32,
                    };

                    let dep_path = match self.dependency_map.get(dep_name) {
                        Some(dep) => dep,
                        None => {
                            errors.push(format!(
                                "{} [E0039] Unable to find dependency {dep_name}",
                                module_path.to_string_lossy()
                            ));
                            return 0;
                        }
                    };

                    let symbol_name = p.ident.clone();
                    let dep_module = self.module_cache.get(dep_path).unwrap();

                    // an ID literal is kept as is, a routine of the dependency gets its linked group
                    let resolve_int =
                        |s: &str, errors: &mut Vec<String>| -> Option<i32> {
                            resolve_flag_int(s).or_else(|| {
                                dep_module.0.routine_group_map.get(s).map(|&g| {
                                    regroup(g, &format!("{dep_name}::{s}"), errors) as i32
                                })
                            })
                        };

                    match dep_module.0.routines.iter().find(|&r| r.ident == p.ident) {
                        Some(r) => {
                            // referencing a routine; get its group
                            regroup(r.group, &format!("{dep_name}::{symbol_name}"), errors) as i32
                        }
                        None => {
                            match dep_module.0.defined_aliases.get(&symbol_name) {
                                Some(alias) => {
                                    // accept alias only if it has a value that can be coercible to an int
                                    match resolve_int(alias, errors) {
                                        Some(value) => value,
                                        None => {
                                            errors.push(format!(
                                                "{} [E0041] Invalid external alias dict value",
                                                module_path.to_string_lossy()
                                            ));
                                            0
                                        }
                                    }
                                }
                                None => {
                                    errors.push(format!("{} [E0040] Could not find external symbol {dep_name}::{symbol_name}", module_path.to_string_lossy()));
                                    0
                                }
                            }
                        }
                    }
                }
                UnparsedDictFlagEntry::Int(i) | UnparsedDictFlagEntry::Item(i) => *i,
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

                        if !symbol.has_known_value() {
                            // this only happens for **ONLY** external symbols in specific routines
                            // therefore we try to find the external symbol (which is either a routine or alias)
                            // before erroring

                            // first, find the symbol that is referenced
                            // these don't fail due to checks in index_routine_deps
                            let module = symbol.root.clone().unwrap();
                            let dep_module_path = self.dependency_map.get(&module).unwrap();
                            let dep_module = self.module_cache.get(dep_module_path).unwrap();

                            let routines = dep_module.0.routines.clone();
                            let aliases = dep_module.0.defined_aliases.clone();

                            let value = match routines.iter().find(|r| r.ident == symbol.ident) {
                                Some(r) => TasmValue::Group(regroup(
                                    r.group,
                                    &format!("{module}::{}", symbol.ident),
                                    &mut errors,
                                )),
                                None => {
                                    if let Some((_, alias_value)) =
                                        aliases.iter().find(|(a, _)| **a == symbol.ident)
                                    {
                                        match TasmValue::to_value(&alias_value) {
                                            Ok(v) => v,
                                            Err((etype, msg, code)) => {
                                                errors
                                                    .push(format!("[E{code:0>4}] {etype:?} {msg}"));
                                                continue 'instrs;
                                            }
                                        }
                                    } else {
                                        errors.push(format!(
                                            "[E0043] Unable to find routine {module}::{}",
                                            symbol.ident
                                        ));
                                        continue 'instrs;
                                    }
                                }
                            };
                            *arg = value;
                        } else if let Some(group) = symbol.get_group() {
                            // a routine (an alias value stays as it is, even if it is a group)
                            *arg = TasmValue::Group(regroup(group, &symbol.ident, &mut errors));
                        } else {
                            *arg = symbol.get_value().unwrap();
                        }
                    }
                }

                if instr.handler_fn as usize == placeholder_panic_fn as *const () as usize {
                    // find the handler function

                    match find_handler_for_instr(&instr, &module.fname, routine.ident.clone()) {
                        Ok(f) => instr.handler_fn = f,
                        Err(e) => {
                            errors.push(format!("{e}"));
                            continue;
                        }
                    };
                }

                // replace all ExternRefsDict flags with Dicts since they are now linked and ready to be used in trigger constructors
                for flag in &mut instr.flags {
                    if let ExternRefsDict(unparsed) = &flag.value {
                        let item_keys = unparsed
                            .iter()
                            .filter_map(|(key, _)| match key {
                                UnparsedDictFlagEntry::Item(id) => Some(*id),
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
                                        resolve_unparsed_entry(foreign_key, &mut errors),
                                        resolve_unparsed_entry(foreign_value, &mut errors),
                                    )
                                })
                                .collect(),
                        );
                    }
                }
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
}

pub fn scan_referenced_symbols_mut<'a>(routine: &'a mut Routine) -> Vec<&'a mut TasmValue> {
    let mut symbols = vec![];
    for instr in routine.instructions.iter_mut() {
        // symbols: alias, routine
        // aliases are resolved* in lexing stage so we only care about routine idents
        let symbol_args = instr
            .args
            .iter_mut()
            .filter_map(|v| match v {
                // only deal with external symbols since they are treated in parse_modul
                TasmValue::RoutineRef(n) if n.is_external() => Some(v),
                _ => None,
            })
            .collect::<Vec<_>>();

        symbols.extend(symbol_args);
    }
    symbols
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
        let symbol_args = if ignore_local_symbols_in_args {
            instr
                .args
                .iter()
                .filter_map(|v| match v {
                    TasmValue::RoutineRef(r) if r.is_external() => Some((r.clone(), false)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        } else {
            instr
                .args
                .iter()
                .filter_map(|v| match v {
                    TasmValue::RoutineRef(r) => Some((r.clone(), false)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        symbols.extend(symbol_args);
        let symbol_flags = instr
            .flags
            .iter()
            .filter_map(|f| match &f.value {
                FlagValue::ExternRefsDict(e) => Some(
                    e.iter()
                        .flat_map(|(a, b)| [a, b])
                        .filter_map(|entry| match entry {
                            UnparsedDictFlagEntry::Int(_) | UnparsedDictFlagEntry::Item(_) => None,
                            UnparsedDictFlagEntry::Path(p) => Some((p.clone(), true)),
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>();
        symbols.extend(symbol_flags);
    }
    symbols
}

/// Intended to be used for module paths specifically (i.e. the symbol should be external)
pub fn resolve_dependency_path(
    symbol: &SymbolPath,
    imports: &[PathBuf],
    parent_module_path: &PathBuf,
) -> Result<(PathBuf, String)> {
    let dependency = symbol.root.clone().unwrap();
    let dependency_path = match imports
        .iter()
        .find(|i| i.file_stem().is_some_and(|f| f == dependency.as_str()))
    {
        Some(path) => {
            let mut mpath = parent_module_path
                .parent()
                .unwrap_or(&PathBuf::new())
                .join(path);
            mpath.add_extension("tasm");
            match mpath.canonicalize() {
                Ok(m) => m,
                Err(e) => {
                    return Err(anyhow!(
                        "[E0043] Unable to resolve path for module {} in {}: {e}",
                        path.to_str().unwrap(),
                        parent_module_path.to_str().unwrap(),
                    ));
                }
            }
        }
        None => {
            return Err(anyhow!(
                "[E0038] Unable to find module {dependency} (imported at {}).",
                parent_module_path.to_string_lossy()
            ));
        }
    };

    Ok((dependency_path, dependency))
}

/// `routine`, named `<module path>::<ident>` after the module that defines it, so that routines
/// from different modules can't collide and labels and warnings point at the right file.
fn mangled(routine: &Routine, module_path: &PathBuf) -> Routine {
    let name = format!("{}::{}", module_path.to_str().unwrap(), routine.ident);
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
    fname: &String,
    curr_routine: String,
) -> Result<HandlerFn, TasmError> {
    let handlers = INSTR_SPEC.get(&instr.ident).unwrap().1;
    let args = &instr.args;
    match handlers
        .iter()
        .find(|&(sig, _)| fits_arg_signature(args, sig))
        .map(|v| v.1)
    {
        Some(handler) => Ok(handler),
        None => {
            let argtypes = &args.iter().map(|a| a.get_type()).collect::<Vec<_>>();
            // otherwise, error
            Err(TasmError {
                etype: TasmErrorType::InvalidInstruction,
                file: fname.clone(),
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
