use std::{collections::HashMap, fs};

use gdlib::cclocallevels::gdobj::meta::GDObjConfig;
use paste::paste;
use tasmc::core::flags::get_universal_flag_handler;

use crate::core::structs::{TasmPrimitive, TasmValue, fits_arg_signature};

use super::*;

macro_rules! tasm_test {
    // successful compile
    ($file:literal, true) => {
        paste! {
            #[test]
            fn [<compile_success _ $file>]() {
                let (mut res, group) = match crate::parse_main(&crate::Args::test_args(
                    format!("../tests/{}.tasm", $file),
                    true
                )) {
                    Ok(v) => v,
                    Err(e) => {
                        panic!("parse_main failed\n{e}");
                    }
                };

                match res.handle_routines_inner("", group, false, false) {
                    Ok(_) => return,
                    Err(e) => {
                        print_errors(e.clone(), "tarnslation fail");
                        panic!("{e:?}");
                    }
                }
            }
        }
    };
    // fail in lexing stage
    ($file:literal, false) => {
        paste! {
            #[test]
            fn [<fileparse_fail _ $file>]() {
                assert!(crate::parse_main(&crate::Args::test_args(
                    format!("../tests/{}.tasm", $file),
                    true
                )).is_err());
            }
        }
    };
    // fail in translation stage
    ($file:literal, false, compile) => {
        paste! {
            #[test]
            fn [<translate_fail _ $file>]() {
                let (mut res, group) = crate::parse_main(&crate::Args::test_args(
                    format!("../tests/{}.tasm", $file),
                    true
                ))
                .unwrap();
                assert!(res.handle_routines_inner("", group, false, false).is_err());
            }
        }
    };
    // file in the `example_programs` directory
    ($file:literal, example) => {
        paste! {
            #[test]
            fn [<example _ $file>]() {
                let (mut res, group) = crate::parse_main(&crate::Args::test_args(
                    format!("../example_programs/{}.tasm", $file),
                    true
                ))
                .unwrap();
                match res.handle_routines_inner("", group, false, false) {
                    Ok(_) => return,
                    Err(e) => {
                        print_errors(e.clone(), "transfation lail");
                        panic!("{e:?}");
                    }
                }
            }
        }
    };

    // tests stdlib stuff located in `stdlib/{ident}.tasm`. these should *always* work.
    ($file:literal, stdlib) => {
        paste! {
            #[test]
            fn [<stdlib _ $file>]() {
                let (mut res, group) = crate::parse_main(&crate::Args::test_args(
                    format!("../stdlib/{}.tasm", $file),
                    false, // no entry point on stdlib files
                ))
                .unwrap();
                res.handle_routines_inner("", group, false, false).unwrap();
            }
        }
    };
}

tasm_test!("fib_in_memory", example);
tasm_test!("coin_counter", example);
tasm_test!("collatz", example);
tasm_test!("is_c1_prime", example);
tasm_test!("list_search", example);
tasm_test!("memory_basics", example);
tasm_test!("proc_control", example);
tasm_test!("project_euler_1", example);
tasm_test!("project_euler_2", example);
tasm_test!("project_euler_6", example);
tasm_test!("print_fibonacci", example);
tasm_test!("rng", example);
tasm_test!("stdlib_modulo", example);
tasm_test!("stopwatch", example);
tasm_test!("temperature", example);
tasm_test!("two_workers", example);
tasm_test!("use_shapes", example);
tasm_test!("aliases", true);
tasm_test!("all_instructions", true);
tasm_test!("alias_flag", true);
tasm_test!("bad_args", false);
tasm_test!("bad_assignment", false, compile);
tasm_test!("bad_alias_ident", false);
tasm_test!("bad_dict_flag", false);
tasm_test!("bad_flags", false);
tasm_test!("bad_instruction", false);
tasm_test!("bad_routine_ident", false);
tasm_test!("bad_token", false);
tasm_test!("circular_import", false);
tasm_test!("colliding_alias_and_routine", false);
tasm_test!("empty_routines", true);
tasm_test!("empty_routine_reference", false);
tasm_test!("noarg_flags", false);
tasm_test!("group_compression", true);
tasm_test!("remap_group_collision", true);
tasm_test!("modifier_limit", true);
tasm_test!("fork_flags", true);
tasm_test!("fork_old_flags", false);
tasm_test!("unlinked_alias_routine", true);
tasm_test!("concurrent", true);
tasm_test!("correct", true);
tasm_test!("diamond_dependency", true);
tasm_test!("division", true);
tasm_test!("empty", false);
tasm_test!("flags", true);
tasm_test!("hex_identifiers", true);
tasm_test!("init_spawn", false);
tasm_test!("instr_does_not_accept_flag", false);
tasm_test!("link_test", true);
tasm_test!("list_flag", true);
tasm_test!("literal", true);
tasm_test!("lowercase", true);
tasm_test!("memory", true);
// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("multiple_mem", false, compile);
tasm_test!("multiple_routines", false);
tasm_test!("negative_ids", false);
tasm_test!("no_entry_point", false);
// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("no_memory", false, compile);
tasm_test!("recursive", true);
tasm_test!("remap_alias", true);
tasm_test!("spawn_external_aliased_routine", true);
tasm_test!("tab_spacing", true);
tasm_test!("timer_not_counter", false);
tasm_test!("timerops", true);
tasm_test!("trailing_comma", false);
tasm_test!("values", true);
tasm_test!("vec_test", true);
// stdlib

fn check_directory_files(path: &PathBuf) -> Result<()> {
    for file in fs::read_dir(path)? {
        let item = file?.path();
        if item.is_dir() {
            check_directory_files(&item)?;
        } else if item.ends_with(".tasm") {
            let (mut res, group) = crate::parse_main(&crate::Args::test_args(
                item.to_string_lossy().to_string(),
                false, // no entry point on stdlib files
            ))
            .unwrap();
            res.handle_routines_inner("", group, false, false).unwrap();
        }
    }

    Ok(())
}

#[test]
fn check_stdlib_files() -> Result<()> {
    check_directory_files(&PathBuf::from("../stdlib"))
}

#[test]
fn check_examples() -> Result<()> {
    check_directory_files(&PathBuf::from("../example_programs"))
}

// sha256 of a string, implemented with one counter per bit
tasm_test!("sha256", true);

impl Args {
    pub fn test_args(infile: String, has_entry: bool) -> Self {
        Self {
            infile: Some(infile),
            verbose_logs: true,
            dependencies: true,
            linker_output: true,
            no_entry_point: !has_entry,
            ..Default::default()
        }
    }
}

#[test]
fn int_detection() {
    assert!(fits_arg_signature(
        &[TasmValue::Number(1.0), TasmValue::Number(1.1)],
        &[TasmPrimitive::Int, TasmPrimitive::Number,],
    ))
}

#[test]
fn no_int_detection() {
    assert!(!fits_arg_signature(
        &[TasmValue::Number(1.1), TasmValue::Number(1.1)],
        &[TasmPrimitive::Int, TasmPrimitive::Number,],
    ))
}

/// Regression test for helper group allocation (unresolved_issues.md, issue 1.1).
///
/// Compiles `tests/aux_groups.tasm`, which only uses non-instant compares and randoms.
/// Every group targeted by an Item Compare or Random trigger is a helper group, so it must:
/// * not be the group of any routine, and
/// * contain exactly one object: the spawn trigger that the helper group exists for.
#[test]
fn aux_groups_are_unique() {
    use gdlib::cclocallevels::gdobj::ids::{
        objects::{ITEM_COMPARE_TRIGGER, RANDOM_TRIGGER, SPAWN_TRIGGER},
        properties::{TARGET_ITEM, TARGET_ITEM_2},
    };
    use gdlib::cclocallevels::gdobj::structs::GDValue;
    use std::collections::HashSet;

    let (mut res, group) = crate::parse_main(&crate::Args::test_args(
        "../tests/aux_groups.tasm".into(),
        true,
    ))
    .unwrap();
    let level = match res.handle_routines_inner("", group, false, false) {
        Ok(level) => level,
        Err(e) => {
            print_errors(e, "errors");
            panic!()
        }
    };
    let objects = level.get_decrypted_data().unwrap().objects;

    let routine_groups: HashSet<i16> = res
        .routines
        .iter()
        .map(|r| r.group)
        .filter(|&g| g != 0)
        .collect();

    // every group that a compare or random trigger spawns
    let mut helper_groups = vec![];
    for obj in objects
        .iter()
        .filter(|o| o.id == ITEM_COMPARE_TRIGGER || o.id == RANDOM_TRIGGER)
    {
        for (key, value) in obj.get_properties() {
            if let (TARGET_ITEM | TARGET_ITEM_2, GDValue::Group(g)) = (*key, value)
                && *g != 0
            {
                helper_groups.push(*g);
            }
        }
    }
    assert!(
        !helper_groups.is_empty(),
        "no compare or random triggers found"
    );

    let mut seen = HashSet::new();
    for g in helper_groups {
        assert!(
            !routine_groups.contains(&g),
            "helper group {g} is also the group of a routine"
        );
        assert!(
            seen.insert(g),
            "helper group {g} is spawned by more than one compare/random trigger"
        );

        let members = objects
            .iter()
            .filter(|o| o.config.groups.iter().any(|gr| *gr == g))
            .collect::<Vec<_>>();
        assert_eq!(
            members.len(),
            1,
            "helper group {g} contains {} objects instead of 1",
            members.len()
        );
        assert_eq!(
            members[0].id, SPAWN_TRIGGER,
            "helper group {g} does not contain a spawn trigger"
        );
    }
}

#[test]
fn empty_routines_dont_shift_groups() {
    let (res, _) = crate::parse_main(&crate::Args::test_args(
        "../tests/empty_routines.tasm".into(),
        true,
    ))
    .unwrap();
    let groups = res
        .routines
        .iter()
        .filter(|r| r.ident != "_init")
        .map(|r| (r.ident.as_str(), r.group))
        .collect::<Vec<_>>();
    assert_eq!(groups, vec![("_start", 1), ("other", 2)]);
}

#[test]
fn linked_library_groups_are_compressed() {
    use crate::core::{display_name, flags::FlagValue};

    let (res, last_group) = crate::parse_main(&crate::Args::test_args(
        "../tests/group_compression.tasm".into(),
        true,
    ))
    .unwrap();
    let group_of = |name: &str| {
        res.routines
            .iter()
            .find(|r| display_name(&r.ident) == name)
            .unwrap_or_else(|| panic!("routine {name} not linked"))
            .group
    };
    let groups = [
        "_start",
        "other",
        "compression_lib::used_a",
        "compression_lib::used_b",
        "compression_lib::used_c",
    ]
    .map(group_of);
    assert_eq!(groups, [1, 2, 3, 4, 5]);
    assert_eq!(last_group, 5);
    // unused routines are not linked
    assert_eq!(
        res.routines.iter().filter(|r| r.ident != "_init").count(),
        5
    );

    let instrs = |name: &str| {
        &res.routines
            .iter()
            .find(|r| display_name(&r.ident) == name)
            .unwrap()
            .instructions
    };
    let remap = |i: &crate::core::structs::Instruction| {
        i.flags
            .iter()
            .find_map(|f| match &f.value {
                FlagValue::Dict(d) => Some(d.clone()),
                _ => None,
            })
            .unwrap()
    };
    let start = instrs("_start");
    // external routine argument and external alias of a routine in a dict
    assert!(matches!(start[0].args[0], TasmValue::Group(3)));
    assert_eq!(remap(&start[1]), vec![(9002, 5)]);
    // local routine argument and local routine in a dict, inside the library
    let used_a = instrs("compression_lib::used_a");
    assert!(matches!(used_a[0].args[0], TasmValue::Group(4)));
    assert_eq!(remap(&used_a[0]), vec![(9001, 5)]);
}

#[test]
fn large_modifiers_warn() {
    let (mut res, last_group) = crate::parse_main(&crate::Args::test_args(
        "../tests/modifier_limit.tasm".into(),
        true,
    ))
    .unwrap();
    res.handle_routines_inner("test", last_group, false, false)
        .unwrap();
    let lines = res
        .errors
        .iter()
        .map(|w| (w.errcode, w.line.unwrap_or(0) + 1))
        .collect::<Vec<_>>();
    assert_eq!(lines, vec![(48, 5), (48, 6), (48, 7), (48, 8)]);
}

/// Errors found while placing objects name the file the instruction was written in, and the
/// routine as `module::routine` (5.5)
#[test]
fn placement_errors_name_their_file() {
    let (mut res, last_group) = crate::parse_main(&crate::Args::test_args(
        "../tests/error_location/main.tasm".into(),
        true,
    ))
    .unwrap();
    let errors = res
        .handle_routines_inner("test", last_group, false, false)
        .unwrap_err();
    let mut found = errors
        .iter()
        .map(|e| {
            let file = std::path::Path::new(&e.file).file_name().unwrap();
            (
                file.to_string_lossy().to_string(),
                e.routine.clone(),
                e.line.unwrap_or(0) + 1,
                e.errcode,
            )
        })
        .collect::<Vec<_>>();
    found.sort();
    let expected = [
        ("lib.tasm", "lib::r", 4, 4),
        ("lib.tasm", "lib::r", 5, 6),
        ("main.tasm", "_start", 7, 6),
    ]
    .map(|(f, r, l, c)| (f.to_string(), r.to_string(), l, c));
    assert_eq!(found, expected);
}

#[test]
fn item_remaps_of_groups_warn() {
    let (res, _) = crate::parse_main(&crate::Args::test_args(
        "../tests/remap_group_collision.tasm".into(),
        true,
    ))
    .unwrap();
    let lines = res
        .errors
        .iter()
        .map(|w| (w.errcode, w.line.unwrap_or(0) + 1))
        .collect::<Vec<_>>();
    assert_eq!(lines, vec![(49, 4), (49, 8)]);
}

#[test]
fn waits_uses_spawn_order_speed() {
    use crate::core::structs::{HandlerArgs, TasmValue};
    let spaces = |seconds: f64, is_release: bool| {
        crate::instr::fns::waits(HandlerArgs {
            args: &[TasmValue::Number(seconds)],
            is_release,
            // ..Default::default()
            cfg: GDObjConfig::new(),
            curr_group: 0,
            displayed_items: 0,
            flag_by_ident: &HashMap::new(),
            line: 0,
            unordered_start: false,
        })
        .unwrap()
        .skip_spaces
    };
    // 311.58 units per second; spaces are 1 unit (release) or 30 units (debug) wide
    assert_eq!(spaces(1.0, true), 312);
    assert_eq!(spaces(1.0, false), 10);
    assert_eq!(spaces(0.5, true), 156);
    assert_eq!(spaces(0.0, true), 0);
}

/// Regression test for lazy linking (unresolved_issues.md, issue 5.2).
///
/// `tests/lazy_link.tasm` uses `lazy_link_lib::used`, which spawns `lazy_link_dep::needed`.
/// `lazy_link_lib::unused` and `lazy_link_dep::not_needed` (which only `unused` references) must
/// not be linked, and every linked routine must be named after the file that defines it.
#[test]
fn only_reachable_routines_are_linked() {
    let (res, _) = crate::parse_main(&crate::Args::test_args(
        "../tests/lazy_link.tasm".into(),
        true,
    ))
    .unwrap();

    // `<canonical path>/lazy_link_dep.tasm::needed` -> `lazy_link_dep::needed`
    let mut linked: Vec<String> = res
        .routines
        .iter()
        .filter(|r| r.ident != crate::core::consts::INIT_ROUTINE)
        .map(|r| match r.ident.rsplit_once("::") {
            Some((path, ident)) => {
                let module = std::path::Path::new(path).file_stem().unwrap();
                format!("{}::{ident}", module.to_string_lossy())
            }
            None => r.ident.clone(),
        })
        .collect();
    linked.sort();
    assert_eq!(
        linked,
        ["_start", "lazy_link_dep::needed", "lazy_link_lib::used"]
    );
}

// ---- linker: references between modules link to the right routine ----

/// Links `tests/{file}.tasm` (without placing any objects) and returns the linked program.
fn link(file: &str) -> crate::core::structs::Tasm {
    match crate::parse_main(&crate::Args::test_args(
        format!("../tests/{file}.tasm"),
        true,
    )) {
        Ok((tasm, _)) => tasm,
        Err(e) => panic!("linking {file}.tasm failed: {e}"),
    }
}

/// The linked routine called `name`: `module::routine` for a library routine, or just `routine`
/// for one in the main module.
fn routine<'a>(
    program: &'a crate::core::structs::Tasm,
    name: &str,
) -> &'a crate::core::structs::Routine {
    use crate::core::display_name;
    let mut found = program
        .routines
        .iter()
        .filter(|r| display_name(&r.ident) == name);
    let r = found
        .next()
        .unwrap_or_else(|| panic!("routine {name} was not linked"));
    assert!(found.next().is_none(), "routine {name} was linked twice");
    r
}

/// The group spawned by instruction `idx` of `r`, which must be a `SPAWN <routine>`.
fn spawned_group(r: &crate::core::structs::Routine, idx: usize) -> i16 {
    match r.instructions[idx].args[0] {
        TasmValue::Group(g) => g,
        ref other => panic!(
            "{} instruction {idx} spawns {other:?}, not a group",
            r.ident
        ),
    }
}

/// main -> lib1, lib2 -> lib3: `lib3::routine3` is linked once, and both libraries spawn it.
#[test]
fn diamond_dependency_links_shared_routine_once() {
    let program = link("diamond_dependency");
    let start = routine(&program, "_start");
    let routine1 = routine(&program, "lib1::routine1");
    let routine2 = routine(&program, "lib2::routine2");
    // `routine` also checks that lib3::routine3 is linked only once
    let routine3 = routine(&program, "lib3::routine3");

    assert_eq!(spawned_group(start, 0), routine1.group);
    assert_eq!(spawned_group(start, 1), routine2.group);
    assert_eq!(spawned_group(routine1, 0), routine3.group);
    assert_eq!(spawned_group(routine2, 0), routine3.group);
}

/// All universal flags should have a handler.
#[test]
fn all_universal_flags_have_handlers() {
    for flag in crate::instr::BASE {
        assert!(
            get_universal_flag_handler(flag).is_some(),
            "{flag} does not have a handler!"
        );
    }
}

/// The main module and a library both have a routine called `helper`. A local `spawn helper`
/// links to the `helper` of the module it is written in.
#[test]
fn same_named_routines_link_to_their_own_module() {
    let program = link("link_same_name");
    let start = routine(&program, "_start");
    let main_helper = routine(&program, "helper");
    let run = routine(&program, "test_lib::run_helper");
    let lib_helper = routine(&program, "test_lib::helper");

    assert_ne!(main_helper.group, lib_helper.group);
    assert_eq!(spawned_group(start, 0), main_helper.group);
    assert_eq!(spawned_group(start, 1), run.group);
    assert_eq!(spawned_group(run, 0), lib_helper.group);
}

/// Two libraries both have a local routine called `helper`, and both are used.
#[test]
fn local_routines_of_different_libraries_dont_collide() {
    let program = link("5.10-fail/main");
    let used = routine(&program, "a::used");
    let a_helper = routine(&program, "a::helper");
    let x = routine(&program, "b::x");
    let b_helper = routine(&program, "b::helper");

    assert_eq!(spawned_group(used, 0), a_helper.group);
    assert_eq!(spawned_group(used, 1), x.group);
    assert_eq!(spawned_group(x, 0), b_helper.group);
}

// weird linker cases. each folder in tests/weird is its own program with main.tasm as the entry point.
// these don't just check that it compiles, they check that every module, routine and reference
// ended up where it should.
mod link {
    use std::path::PathBuf;

    use tasmc::core::error::TasmError;

    use crate::{
        Args,
        core::{
            consts::INIT_ROUTINE,
            flags::FlagValue,
            structs::{Routine, Tasm, TasmValue},
        },
        linker::Linker,
    };

    struct Linked {
        program: Tasm,
        // every module the linker loaded (not main), relative to the case folder, e.g. `d1/util`
        modules: Vec<String>,
        dir: String,
    }

    // windows canonical paths start with \\?\ and mangled names don't, so get rid of it
    // and use / everywhere so the names look the same on every os
    fn normalize(path: &str) -> String {
        path.trim_start_matches(r"\\?\").replace('\\', "/")
    }

    // case folder relative path of a module, without the .tasm
    fn module_name(dir: &str, path: &str) -> String {
        let path = normalize(path);
        let rel = path
            .strip_prefix(dir)
            .and_then(|p| p.strip_prefix('/'))
            .unwrap_or(&path);
        rel.strip_suffix(".tasm").unwrap_or(rel).to_string()
    }

    // same steps as parse_main, but the linker sticks around so we can see what modules it loaded.
    // errors come back as text instead of getting printed
    fn try_link(case: &str) -> Result<Linked, String> {
        let dir = PathBuf::from("../tests/weird")
            .join(case)
            .canonicalize()
            .unwrap_or_else(|e| panic!("no case called {case}: {e}"));
        let main = dir.join("main.tasm");

        let mut args = Args::test_args(main.to_string_lossy().into(), true);
        args.no_log = true;
        let stdlib = tasmc::lexer::stdlib_dir();
        let mut linker = Linker::init(&args, &stdlib, args.group_offset);

        let errmap = |e: Vec<TasmError>| {
            e.iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        };

        let mut program = linker.parse_module(&main, true).map_err(errmap)?;
        linker
            .post_link_processing(&mut program, &main)
            .map_err(errmap)?;

        let dir = normalize(&dir.to_string_lossy());
        let mut modules = linker
            .module_cache
            .keys()
            .filter(|k| **k != main)
            .map(|k| module_name(&dir, &k.to_string_lossy()))
            .collect::<Vec<_>>();
        modules.sort();

        let linked = Linked {
            program,
            modules,
            dir,
        };
        linked.check();
        Ok(linked)
    }

    fn link(case: &str) -> Linked {
        try_link(case).unwrap_or_else(|e| panic!("linking {case} failed:\n{e}"))
    }

    // the error text, for cases that have to fail
    fn link_err(case: &str) -> String {
        match try_link(case) {
            Ok(l) => panic!(
                "{case} linked but it shouldn't have. routines: {:?}",
                l.routines()
            ),
            Err(e) => e,
        }
    }

    impl Linked {
        // `module::routine` with module relative to the case folder, or just `routine` if it's from main
        fn name(&self, r: &Routine) -> String {
            match r.ident.rsplit_once("::") {
                Some((path, ident)) => format!("{}::{ident}", module_name(&self.dir, path)),
                None => r.ident.clone(),
            }
        }

        // everything that got linked, minus _init
        fn routines(&self) -> Vec<String> {
            let mut names = self
                .program
                .routines
                .iter()
                .filter(|r| r.ident != INIT_ROUTINE)
                .map(|r| self.name(r))
                .collect::<Vec<_>>();
            names.sort();
            names
        }

        fn routine(&self, name: &str) -> &Routine {
            let mut found = self
                .program
                .routines
                .iter()
                .filter(|r| self.name(r) == name);
            let r = found
                .next()
                .unwrap_or_else(|| panic!("{name} wasn't linked. got {:?}", self.routines()));
            assert!(found.next().is_none(), "{name} was linked twice");
            r
        }

        // routine that owns this group, or `g<id>` if it's just a group literal
        fn group_name(&self, g: i16) -> String {
            match self
                .program
                .routines
                .iter()
                .find(|r| r.group == g && r.ident != INIT_ROUTINE)
            {
                Some(r) => self.name(r),
                None => format!("g{g}"),
            }
        }

        // every group arg in the routine, in order, as routine names
        fn calls(&self, name: &str) -> Vec<String> {
            self.routine(name)
                .instructions
                .iter()
                .flat_map(|i| i.args.iter())
                .filter_map(|a| match a {
                    TasmValue::Group(g) => Some(self.group_name(*g)),
                    _ => None,
                })
                .collect()
        }

        // remap of instruction `idx`. ids that belong to a routine get its name, the rest stay numbers
        fn remap(&self, name: &str, idx: usize) -> Vec<(String, String)> {
            let instr = &self.routine(name).instructions[idx];
            let dict = instr
                .flags
                .iter()
                .find_map(|f| match &f.value {
                    FlagValue::Dict(d) => Some(d),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{name} instruction {idx} has no remap"));
            let show = |id: i32| match i16::try_from(id) {
                // not `starts_with('g')`: routines can be called that too
                Ok(g) if self.group_name(g) != format!("g{g}") => self.group_name(g),
                _ => id.to_string(),
            };
            dict.iter().map(|&(k, v)| (show(k), show(v))).collect()
        }

        // stuff that has to hold for every program that links
        fn check(&self) {
            let mut groups = std::collections::HashSet::new();
            let mut names = std::collections::HashSet::new();
            for r in self
                .program
                .routines
                .iter()
                .filter(|r| r.ident != INIT_ROUTINE)
            {
                assert!(r.group > 0, "{} has no group", self.name(r));
                assert!(groups.insert(r.group), "group {} is used twice", r.group);
                assert!(
                    names.insert(self.name(r)),
                    "{} is linked twice",
                    self.name(r)
                );

                // nothing should be left unresolved after linking
                for instr in &r.instructions {
                    for arg in &instr.args {
                        assert!(
                            !matches!(arg, TasmValue::RoutineRef(_)),
                            "{} still has an unresolved reference {arg:?}",
                            self.name(r)
                        );
                    }
                }
            }
        }
    }

    // helper so the expected lists don't need .to_string() everywhere
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    // ---- shapes of the import graph ----

    #[test]
    fn diamond() {
        let l = link("diamond");
        assert_eq!(l.modules, s(&["a", "b", "c"]));
        assert_eq!(
            l.routines(),
            s(&["_start", "a::left", "b::right", "c::leaf"])
        );
        assert_eq!(l.calls("_start"), s(&["a::left", "b::right"]));
        // both sides land on the same copy of leaf
        assert_eq!(l.calls("a::left"), s(&["c::leaf"]));
        assert_eq!(l.calls("b::right"), s(&["c::leaf"]));
    }

    #[test]
    fn diamond_of_diamonds() {
        let l = link("diamond_of_diamonds");
        assert_eq!(l.modules, s(&["a", "b", "c", "d", "e"]));
        assert_eq!(
            l.routines(),
            s(&[
                "_start",
                "a::top",
                "b::top",
                "c::mid",
                "d::mid",
                "e::bottom"
            ])
        );
        for top in ["a::top", "b::top"] {
            assert_eq!(l.calls(top), s(&["c::mid", "d::mid"]));
        }
        for mid in ["c::mid", "d::mid"] {
            assert_eq!(l.calls(mid), s(&["e::bottom"]));
        }
    }

    #[test]
    fn long_chain() {
        let l = link("long_chain");
        let ms = (1..=8).map(|i| format!("m{i}")).collect::<Vec<_>>();
        assert_eq!(l.modules, ms);
        assert_eq!(l.calls("_start"), s(&["m1::step", "m8::step"]));
        for i in 1..8 {
            assert_eq!(
                l.calls(&format!("m{i}::step")),
                vec![format!("m{}::step", i + 1)]
            );
        }
        // end of the chain, also reached straight from main
        assert!(l.calls("m8::step").is_empty());
        assert_eq!(l.routines().len(), 9);
    }

    #[test]
    fn circular_import() {
        assert!(link_err("circular_import").contains("[E0045]"));
    }

    #[test]
    fn circular_through_main() {
        assert!(link_err("circular_through_main").contains("[E0045]"));
    }

    // importing yourself counts as a circle too
    #[test]
    fn self_import() {
        assert!(link_err("self_import").contains("[E0045]"));
    }

    #[test]
    fn unused_import() {
        let l = link("unused_import");
        // lib isn't even loaded since nothing points into it
        assert_eq!(l.modules, s(&["used"]));
        assert_eq!(l.routines(), s(&["_start", "used::thing"]));
    }

    // same file through `shared/s` and `../shared/s` is one module
    #[test]
    fn same_file_two_paths() {
        let l = link("same_file_two_paths");
        assert_eq!(l.modules, s(&["shared/s", "sub/b"]));
        assert_eq!(
            l.routines(),
            s(&["_start", "shared/s::thing", "sub/b::other"])
        );
        assert_eq!(l.calls("_start"), s(&["shared/s::thing", "sub/b::other"]));
        assert_eq!(l.calls("sub/b::other"), s(&["shared/s::thing"]));
    }

    // ---- routines that reference each other ----

    #[test]
    fn recursion_in_lib() {
        let l = link("recursion_in_lib");
        assert_eq!(
            l.routines(),
            s(&["_start", "lib::r1", "lib::r2", "lib::r3", "lib::self_loop"])
        );
        assert_eq!(
            l.calls("_start"),
            s(&["lib::self_loop", "lib::r1", "lib::r3"])
        );
        assert_eq!(l.calls("lib::self_loop"), s(&["lib::self_loop"]));
        assert_eq!(l.calls("lib::r1"), s(&["lib::r2"]));
        assert_eq!(l.calls("lib::r2"), s(&["lib::r3"]));
        assert_eq!(l.calls("lib::r3"), s(&["lib::r1"]));
    }

    #[test]
    fn reached_twice() {
        let l = link("reached_twice");
        assert_eq!(l.routines(), s(&["_start", "b::x", "b::y"]));
        assert_eq!(l.calls("_start"), s(&["b::x", "b::y"]));
        assert_eq!(l.calls("b::y"), s(&["b::x"]));
    }

    #[test]
    fn many_refs() {
        let l = link("many_refs");
        assert_eq!(
            l.routines(),
            s(&["_start", "lib::hot", "lib::other", "one", "two"])
        );
        assert_eq!(
            l.calls("_start"),
            s(&["lib::hot", "lib::hot", "one", "two"])
        );
        assert_eq!(l.remap("_start", 3), pairs(&[("901", "lib::hot")]));
        assert_eq!(
            l.calls("one"),
            s(&["lib::hot", "lib::hot", "lib::hot", "lib::hot"])
        );
        assert_eq!(l.calls("two"), s(&["lib::hot", "lib::other"]));
        assert_eq!(l.remap("two", 0), pairs(&[("lib::hot", "902")]));
        assert_eq!(l.calls("lib::other"), s(&["lib::hot", "lib::hot"]));
    }

    // ---- names that clash ----

    #[test]
    fn same_name_everywhere() {
        let l = link("same_name_everywhere");
        assert_eq!(
            l.routines(),
            s(&[
                "_start", "a::f", "a::g", "b::f", "b::g", "c::f", "c::g", "f"
            ])
        );
        assert_eq!(l.calls("_start"), s(&["f", "a::g"]));
        assert_eq!(l.calls("a::g"), s(&["a::f", "b::g"]));
        assert_eq!(l.calls("b::g"), s(&["b::f", "c::g"]));
        assert_eq!(l.calls("c::g"), s(&["c::f"]));
    }

    // 5.10: both util::f have to be linked, and each module gets its own
    #[test]
    // #[ignore = "5.10: external symbols are cached by import name, so the second util::f is skipped"]
    fn same_stem_same_walk() {
        let l = link("same_stem_same_walk");
        assert_eq!(l.modules, s(&["a", "c", "d1/util", "d2/util"]));
        assert_eq!(
            l.routines(),
            s(&["_start", "a::used", "c::z", "d1/util::f", "d2/util::f"])
        );
        assert_eq!(l.calls("a::used"), s(&["d1/util::f", "c::z"]));
        assert_eq!(l.calls("c::z"), s(&["d2/util::f"]));
    }

    #[test]
    fn same_stem_separate_walks() {
        let l = link("same_stem_separate_walks");
        assert_eq!(l.modules, s(&["a", "c", "d1/util", "d2/util"]));
        assert_eq!(l.calls("a::used"), s(&["d1/util::f"]));
        assert_eq!(l.calls("c::z"), s(&["d2/util::f"]));
    }

    // 5.3: remaps are resolved after linking, by the name in the module the remap is written in
    #[test]
    fn same_stem_remaps() {
        let l = link("same_stem_remaps");
        assert_eq!(
            l.routines(),
            s(&["_start", "a::used", "c::z", "d1/util::f", "d2/util::f"])
        );
        assert_eq!(l.remap("a::used", 0), pairs(&[("901", "d1/util::f")]));
        assert_eq!(l.remap("c::z", 0), pairs(&[("902", "d2/util::f")]));
    }

    // `util::f` could mean either file, so this is an error instead of picking one
    #[test]
    fn ambiguous_import() {
        assert!(link_err("ambiguous_import").contains("[E0053]"));
    }

    // ---- import ... as name ----

    // both utils imported into one module under different names (`as` and `,`), and a and c
    // each importing a different util as `u`, also used in remaps
    #[test]
    fn import_as() {
        let l = link("import_as");
        assert_eq!(l.modules, s(&["a", "c", "d1/util", "d2/util"]));
        assert_eq!(
            l.routines(),
            s(&["_start", "a::used", "c::z", "d1/util::f", "d2/util::f"])
        );
        assert_eq!(
            l.calls("_start"),
            s(&["d1/util::f", "d2/util::f", "a::used", "c::z", "g900"])
        );
        assert_eq!(
            l.remap("_start", 4),
            pairs(&[("903", "d1/util::f"), ("904", "d2/util::f")])
        );
        assert_eq!(l.calls("a::used"), s(&["d1/util::f", "g900"]));
        assert_eq!(l.remap("a::used", 1), pairs(&[("901", "d1/util::f")]));
        assert_eq!(l.calls("c::z"), s(&["d2/util::f", "g900"]));
        assert_eq!(l.remap("c::z", 1), pairs(&[("902", "d2/util::f")]));
    }

    #[test]
    fn import_as_same_name() {
        assert!(link_err("import_as_same_name").contains("[E0053]"));
    }

    #[test]
    fn import_as_bad_name() {
        assert!(link_err("import_as_bad_name").contains("[E0054]"));
    }

    // the new name replaces the file name
    #[test]
    fn import_as_hides_file_name() {
        assert!(link_err("import_as_hides_file_name").contains("[E0038]"));
    }

    #[test]
    fn module_named_main() {
        let l = link("module_named_main");
        assert_eq!(l.modules, s(&["lib/main"]));
        assert_eq!(l.routines(), s(&["_start", "f", "lib/main::f"]));
        assert_eq!(l.calls("_start"), s(&["f", "lib/main::f"]));
    }

    #[test]
    fn names_like_modules() {
        let l = link("names_like_modules");
        assert_eq!(l.routines(), s(&["_start", "a", "a::a", "a::b", "b::a"]));
        assert_eq!(l.calls("_start"), s(&["a", "a::a", "a::b", "b::a"]));
    }

    // the lib's _start is a normal routine, it doesn't replace ours
    #[test]
    fn lib_with_start() {
        let l = link("lib_with_start");
        assert_eq!(l.routines(), s(&["_start", "lib::_start"]));
        assert_eq!(l.calls("_start"), s(&["lib::_start"]));
    }

    // ---- flags and aliases ----

    #[test]
    fn flag_only_reference() {
        let l = link("flag_only_reference");
        assert_eq!(l.modules, s(&["dep", "lib"]));
        // lib::never isn't referenced anywhere
        assert_eq!(
            l.routines(),
            s(&["_start", "dep::deep", "lib::entry", "lib::hidden"])
        );
        assert_eq!(l.remap("_start", 0), pairs(&[("901", "lib::entry")]));
        assert_eq!(l.remap("lib::entry", 0), pairs(&[("902", "lib::hidden")]));
        assert_eq!(l.calls("lib::hidden"), s(&["dep::deep"]));
    }

    #[test]
    fn mixed_args_and_flags() {
        let l = link("mixed_args_and_flags");
        assert_eq!(
            l.routines(),
            s(&["_start", "a::x", "a::y", "b::x", "b::y", "local"])
        );
        let start = &l.routine("_start").instructions;
        let group_args = |idx: usize| {
            start[idx]
                .args
                .iter()
                .filter_map(|a| match a {
                    TasmValue::Group(g) => Some(l.group_name(*g)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // one instruction at a time so a shifted index shows up right where it happens
        assert_eq!(group_args(0), s(&["a::x", "b::y"]));
        assert_eq!(group_args(1), s(&["local"]));
        assert_eq!(
            l.remap("_start", 1),
            pairs(&[("901", "b::x"), ("a::x", "902")])
        );
        assert_eq!(group_args(2), s(&["local", "a::y"]));
        assert_eq!(group_args(3), s(&["b::y"]));
        assert_eq!(
            l.remap("_start", 3),
            pairs(&[("local", "a::x"), ("903", "b::y"), ("a::y", "local")])
        );
        assert_eq!(group_args(4), s(&["a::x"]));
        assert_eq!(group_args(5), s(&["a::y"]));
    }

    #[test]
    fn external_aliases() {
        let l = link("external_aliases");
        assert_eq!(l.routines(), s(&["_start", "lib::target"]));
        let start = &l.routine("_start").instructions;
        // add lib::COUNTER, lib::AMOUNT -> add c7, 5
        assert!(matches!(start[0].args[0], TasmValue::Counter(7)));
        assert!(matches!(start[0].args[1], TasmValue::Number(n) if n == 5.0));
        // spawn lib::GROUP -> spawn g50
        assert_eq!(l.calls("_start"), s(&["g50", "lib::target", "g900"]));
        assert_eq!(
            l.remap("_start", 3),
            pairs(&[("901", "lib::target"), ("5", "50")])
        );
    }

    // ---- objects included by libraries ----

    // the object strings of the `ident` instructions in main's _init, in order
    fn init_objects(l: &Linked, ident: tasmc::instr::InstrIdent) -> Vec<String> {
        l.program
            .routines
            .iter()
            .filter(|r| r.ident == INIT_ROUTINE)
            .flat_map(|r| r.instructions.iter())
            .filter(|i| i.ident == ident)
            .map(|i| match &i.args[0] {
                TasmValue::String(s) => s.clone(),
                other => panic!("{ident} has a non-string argument {other:?}"),
            })
            .collect()
    }

    // see tests/weird/include/main.tasm: every module includes the object with x = 10/20/30/40
    #[test]
    fn include() {
        use tasmc::instr::InstrIdent;

        let l = link("include");
        assert_eq!(l.modules, s(&["a", "b", "c"]));
        assert_eq!(
            l.routines(),
            s(&["_start", "a::left", "b::right", "c::leaf"])
        );
        // there is one _init, and it has every included object once, also c's, which is
        // imported by both a and b. main's own objects come first, then the libraries' in path
        // order, so the level is the same on every compile
        let inits = l
            .program
            .routines
            .iter()
            .filter(|r| r.ident == INIT_ROUTINE)
            .count();
        assert_eq!(inits, 1, "the program has {inits} _init routines");
        assert_eq!(
            init_objects(&l, InstrIdent::INCLUDE),
            s(&[
                "1,1,2,10,3,15",
                "1,1,2,20,3,15",
                "1,1,2,30,3,15",
                "1,1,2,40,3,15",
            ])
        );
        // RAW objects stay in the library
        assert_eq!(init_objects(&l, InstrIdent::RAW), s(&[]));
    }

    // see tests/weird/include_dupes/main.tasm: an object included more than once, by main and a
    // library, by one library twice, or by two libraries, is placed once
    #[test]
    fn include_dupes() {
        let l = link("include_dupes");
        assert_eq!(
            init_objects(&l, tasmc::instr::InstrIdent::INCLUDE),
            s(&["1,1,2,10,3,15", "1,1,2,20,3,15", "1,1,2,30,3,15"])
        );
    }

    // ---- the cursed one ----

    // see the comments in tests/weird/uhoh/main.tasm. checks every module, every routine and every
    // reference, so if something moves this will tell you exactly what
    #[test]
    fn uhoh() {
        let l = link("uhoh");
        const WHY: &str = "why would you do this/no really/why";
        let why = |r: &str| format!("{WHY}::{r}");

        // ./util is the same file as util, so it isn't in here twice. the two that don't exist
        // and the unused ones never get loaded
        let mut modules = s(&[
            "404-consts",
            "404-not-found",
            "Shouty",
            "a",
            "a/a/a/a/a/a/a/a",
            "kernel.tasm/kernel",
            "main/main",
            "main/main/main",
            "src/core/kernel",
            "src/lib/lib/lib/lib",
            "src/src/src/hub",
            "util",
            "util/util",
            "util/util/util",
        ]);
        modules.push(WHY.to_string());
        modules.sort();
        assert_eq!(l.modules, modules);

        // not linked: hub::unused_in_hub, lib::_start, util::u0, util::nothing, kernel.tasm/kernel::boot,
        // a::deep (the shallow one's)
        let mut routines = s(&[
            "_start",
            "f",
            "hidden",
            "hub",
            "404-not-found::found",
            "Shouty::LOUD",
            "a::shallow",
            "a/a/a/a/a/a/a/a::deep",
            "a/a/a/a/a/a/a/a::deep2",
            "kernel.tasm/kernel::quiet",
            "main/main::inner",
            "main/main/main::f",
            "main/main/main::main",
            "src/core/kernel::boot",
            "src/core/kernel::hub",
            "src/core/kernel::kernel",
            "src/lib/lib/lib/lib::lib",
            "src/lib/lib/lib/lib::lib2",
            "src/lib/lib/lib/lib::lib3",
            "src/src/src/hub::_start",
            "src/src/src/hub::hub",
            "src/src/src/hub::loop",
            "src/src/src/hub::secret",
            "src/src/src/hub::tick",
            "util::same",
            "util/util::same",
            "util/util::u1",
            "util/util/util::same",
            "util/util/util::u2",
        ]);
        routines.extend([why("why"), why("why2")]);
        routines.sort();
        assert_eq!(l.routines(), routines);

        let start = &l.routine("_start").instructions;
        assert!(matches!(start[7].args[0], TasmValue::Counter(21)));
        assert!(matches!(start[7].args[1], TasmValue::Number(n) if n == 16.0));
        let mut start_calls = s(&[
            "src/src/src/hub::_start",
            "src/core/kernel::boot",
            "main/main/main::main",
            "f",
            "util::same",
        ]);
        start_calls.push(why("why"));
        start_calls.extend(s(&[
            "Shouty::LOUD",
            "a/a/a/a/a/a/a/a::deep",
            "g900",
            "src/src/src/hub::tick",
            "src/core/kernel::boot",
            "hub",
            "hidden",
        ]));
        assert_eq!(l.calls("_start"), start_calls);
        assert_eq!(
            l.remap("_start", 9),
            pairs(&[
                ("901", "src/src/src/hub::secret"),
                ("src/src/src/hub::tick", "902"),
                ("903", "hidden"),
            ])
        );
        assert_eq!(l.calls("hub"), s(&["src/src/src/hub::hub"]));

        // hub
        assert_eq!(
            l.calls("src/src/src/hub::_start"),
            s(&["src/src/src/hub::tick"])
        );
        assert_eq!(
            l.calls("src/src/src/hub::loop"),
            s(&["src/src/src/hub::loop"])
        );
        assert_eq!(
            l.calls("src/src/src/hub::secret"),
            s(&["src/src/src/hub::loop"])
        );
        assert_eq!(
            l.remap("src/src/src/hub::secret", 0),
            pairs(&[("77", "src/src/src/hub::tick")])
        );

        // kernel #1 and lib
        assert_eq!(
            l.calls("src/core/kernel::boot"),
            s(&[
                "src/src/src/hub::tick",
                "src/lib/lib/lib/lib::lib",
                "src/core/kernel::hub",
                "util/util::u1",
            ])
        );
        assert_eq!(
            l.remap("src/core/kernel::boot", 3),
            pairs(&[
                ("904", "src/lib/lib/lib/lib::lib"),
                ("src/core/kernel::kernel", "905"),
            ])
        );
        assert_eq!(
            l.calls("src/core/kernel::hub"),
            s(&["src/src/src/hub::hub"])
        );
        assert_eq!(
            l.calls("src/lib/lib/lib/lib::lib"),
            s(&["src/lib/lib/lib/lib::lib2", "src/src/src/hub::loop"])
        );
        assert_eq!(
            l.calls("src/lib/lib/lib/lib::lib2"),
            s(&["src/lib/lib/lib/lib::lib3"])
        );
        assert_eq!(
            l.calls("src/lib/lib/lib/lib::lib3"),
            s(&["src/lib/lib/lib/lib::lib"])
        );
        assert_eq!(
            l.remap("src/lib/lib/lib/lib::lib3", 0),
            pairs(&[("906", "src/src/src/hub::hub")])
        );

        // the utils, mains and kernels that share a name
        assert_eq!(l.calls("util/util::u1"), s(&["util/util::same"]));
        assert_eq!(
            l.calls("main/main/main::main"),
            s(&["main/main::inner", "main/main/main::f"])
        );
        assert_eq!(l.calls("main/main::inner"), s(&["util/util/util::u2"]));
        assert_eq!(l.calls("Shouty::LOUD"), s(&["kernel.tasm/kernel::quiet"]));

        // why gets reached from main and from ./a.tasm, it's still one module
        assert_eq!(
            l.calls(&why("why")),
            vec!["404-not-found::found".to_string(), why("why2")]
        );
        assert_eq!(l.calls(&why("why2")), vec![why("why2")]);

        // the two a's
        assert_eq!(
            l.calls("a/a/a/a/a/a/a/a::deep"),
            s(&[
                "a::shallow",
                "util/util/util::same",
                "a/a/a/a/a/a/a/a::deep2",
            ])
        );
        assert_eq!(l.calls("a::shallow"), vec![why("why2")]);
    }

    // uhoh with none of uhoh's rules. it's meant to pass only once every name is resolved from the
    // module that wrote it, in arguments and in remaps alike. see the comments at the top of
    // tests/weird/uhoh²/main.tasm for what's in it
    #[test]
    fn uhoh_squared() {
        let l = link("uhoh²");

        // tower(1) is n/n.tasm and tower(5) is n/n/n/n/n/n.tasm. tower(6) is the n off to the side,
        // which the bottom of the tower imports as the next one down
        let tower = |k: usize| match k {
            6 => "m/n".to_string(),
            k => format!("{}n", "n/".repeat(k)),
        };
        let lattice = |k: usize| format!("lattice/l{k}");
        let at = |module: &str, routine: &str| format!("{module}::{routine}");
        const FIRE: &str = "ünïcödé/🔥";
        const FINAL: &str = "new folder (2)/it's final=FINAL (copy) #2";

        // every file in the folder except main. the imports that don't exist are never loaded
        let mut modules = s(&[
            ".hidden",
            "c1",
            "consts",
            "g5",
            "lib",
            "lib (1)",
            "lib.v2",
            "literally/0x1F",
            "literally/POINTS",
            "literally/_start",
            "literally/main",
            "n/n/n/util",
            "remap",
            "util",
            "vendor/consts",
            "x/util",
            "y/util",
            "z/util",
            FIRE,
            FINAL,
        ]);
        modules.extend((1..=6).map(tower));
        modules.extend((0..=15).map(lattice));
        modules.sort();
        assert_eq!(l.modules, modules);

        // not linked: util::other, x/util::unused, z/util::unused, y/util::f, n/n/n/util::nope,
        // n/n/n/n/n/n::_start, lib::unused, lib.v2::c (only lib::unused uses it), remap::u, and nothing
        // at all from either consts
        let mut routines = s(&[
            "_start",
            "a",
            "go",
            "helper",
            "lib",
            "main",
            "n",
            "same",
            ".hidden::r",
            "c1::r",
            "g5::r",
            "lib (1)::a",
            "lib.v2::a",
            "lib.v2::b",
            "lib::a",
            "lib::b",
            "literally/0x1F::r",
            "literally/POINTS::r",
            "literally/_start::_start",
            "literally/main::main",
            "n/n/n/util::f",
            "remap::r",
            "remap::s",
            "remap::t",
            "util::same",
            "x/util::f",
            "y/util::same",
            "z/util::f",
        ]);
        routines.extend([at(FIRE, "burn"), at(FINAL, "r")]);
        for k in 1..=6 {
            routines.extend(["n", "down", "mark"].map(|r| at(&tower(k), r)));
        }
        for k in 0..=15 {
            routines.extend(["f", "g"].map(|r| at(&lattice(k), r)));
        }
        routines.sort();
        assert_eq!(l.routines(), routines);

        // ---- main ----
        assert_eq!(l.calls("_init"), s(&["util::same", "lib::b"]));

        let start = &l.routine("_start").instructions;
        // `util` and `b` are main's own aliases, `POINTS` is the item, `c1` is the counter
        assert!(matches!(
            start[2].args.as_slice(),
            [TasmValue::Counter(940), TasmValue::Counter(943)]
        ));
        assert!(matches!(start[17].args[0], TasmValue::GDItem(_)));
        assert!(matches!(
            start[24].args.as_slice(),
            [TasmValue::Counter(44), TasmValue::Number(n)] if *n == 1_000_000.0
        ));
        assert!(matches!(start[27].args[2], TasmValue::Counter(1)));

        let mut start_calls = s(&[
            "util::same",
            "util::same",
            "n",
            "n/n::n",
            "n/n::down",
            "same",
            "go",
            "a",
            "lib",
            "lib::a",
            "lib.v2::a",
            "lib (1)::a",
            "lib::b",
            "c1::r",
            "g5::r",
            "literally/POINTS::r",
            "literally/0x1F::r",
            "literally/_start::_start",
            "literally/main::main",
            "main",
            ".hidden::r",
        ]);
        start_calls.extend([at(FIRE, "burn"), "lattice/l0::f".into()]);
        start_calls.extend(s(&[
            "helper",
            "util::same", // fe
            "n/n::n",
            "lib::a", // frand
            "lib (1)::a",
        ]));
        start_calls.extend([at(FIRE, "burn"), ".hidden::r".into()]); // instcoll
        start_calls.extend(s(&[
            "c1::r",                    // coll
            "g5::r",                    // tspawn
            "literally/0x1F::r",        // kill
            "literally/POINTS::r",      // pause
            "literally/POINTS::r",      // resume
            "literally/_start::_start", // toggleon
            "literally/main::main",     // toggleoff
            "lib.v2::b",                // srand
            "lattice/l0::g",            // isrand
            "util::same",               // ise
            "n/n::down",                // ifne
            "util::same",
            "lib::b", // ~spawn
            "g951",
        ]));
        assert_eq!(l.calls("_start"), start_calls);
        assert_eq!(
            l.remap("_start", 26),
            pairs(&[
                ("990", "util::same"),
                ("util::same", "991"),
                ("992", "n/n::mark"),
                ("993", "lib.v2::a"),
                ("9999", "994"), // main's consts
                ("940", "995"),  // main's alias util
                ("996", "helper"),
                ("997", "lib::b"),
                ("remap::t", "989"), // only reachable through this remap
            ])
        );

        assert_eq!(l.calls("n"), s(&["n/n::mark"]));
        assert_eq!(l.calls("lib"), s(&["lib::b"]));
        assert_eq!(l.calls("go"), s(&["util::same"]));
        assert_eq!(
            l.remap("go", 0),
            pairs(&[("998", "go"), ("util::same", "999"), ("lib::b", "lib::b")])
        );

        // ---- the tower. in tower(k), `n::` is tower(k + 1) ----
        for k in 1..=5 {
            let (this, next) = (tower(k), tower(k + 1));
            let mut n_calls = vec![at(&next, "n")];
            if k == 3 {
                n_calls.push("n/n/n/util::f".into()); // util E's go
            }
            assert_eq!(l.calls(&at(&this, "n")), n_calls, "{this}::n");
            assert_eq!(
                l.calls(&at(&this, "down")),
                vec![at(&next, "down"), at(&this, "n")],
                "{this}::down"
            );

            // the next n's mark is only reachable through this remap
            let mut remap = vec![((970 + k).to_string(), at(&next, "mark"))];
            let utils: &[(&str, &str)] = match k {
                2 => &[("982", "x/util::f"), ("933", "983")], // util B's f and its counter go
                3 => &[("984", "n/n/n/util::f"), ("n/n/n/util::f", "986")], // util E's go is its f
                4 => &[("985", "z/util::f")],                 // util C's f, not util B's
                _ => &[],
            };
            remap.extend(pairs(utils));
            assert_eq!(l.remap(&at(&this, "down"), 1), remap, "{this}::down");
        }
        // add util::go, util::same with util B's and util C's aliases
        for routine in [at(&tower(2), "n"), at(&tower(4), "n")] {
            assert!(matches!(
                l.routine(&routine).instructions[2].args.as_slice(),
                [TasmValue::Counter(933), TasmValue::Number(n)] if *n == 7.0
            ));
        }

        // ---- the utils ----
        // util B's and util C's f, and util D's same, which imports util C
        for (routine, idx) in [("x/util::f", 0), ("z/util::f", 0), ("y/util::same", 1)] {
            assert!(matches!(
                l.routine(routine).instructions[idx].args.as_slice(),
                [TasmValue::Counter(933), TasmValue::Number(n)] if *n == 7.0
            ));
        }
        assert_eq!(l.calls("n/n/n/util::f"), s(&["n/n/n/util::f"]));

        // ---- lib, lib.v2, lib (1) and the two consts ----
        assert_eq!(l.calls("lib::a"), s(&["lib.v2::a", "lib::b"]));
        assert_eq!(l.remap("lib::a", 2), pairs(&[("9998", "942")])); // lib's consts
        assert!(matches!(
            l.routine("lib::b").instructions[1].args.as_slice(),
            [TasmValue::Counter(142), TasmValue::Number(n)] if *n == 7.0
        ));
        assert_eq!(
            l.calls("lib (1)::a"),
            s(&["lib::a", "g950", "y/util::same"])
        );
        assert_eq!(
            l.remap("lib (1)::a", 3),
            pairs(&[
                ("987", "950"), // util D's go is a group
                ("y/util::same", "988"),
                ("remap::r", "remap::s"), // only reachable through this remap
            ])
        );

        // ---- names that look like something else ----
        assert!(matches!(
            l.routine("c1::r").instructions[0].args[0],
            TasmValue::Counter(1)
        ));
        assert_eq!(l.calls("g5::r"), s(&["g951"]));
        assert!(matches!(
            l.routine("literally/POINTS::r").instructions[0].args[0],
            TasmValue::GDItem(_)
        ));
        assert!(matches!(
            l.routine("literally/0x1F::r").instructions[0].args[1],
            TasmValue::Number(n) if n == 31.0
        ));
        assert_eq!(l.calls("literally/main::main"), s(&["n/n::n"]));
        assert_eq!(l.calls(".hidden::r"), s(&["util::same"]));
        assert_eq!(l.calls(&at(FIRE, "burn")), vec![at(FINAL, "r")]);

        // ---- the lattice ----
        for k in 0..=14 {
            let (this, next) = (lattice(k), lattice(k + 1));
            let mut calls = vec![at(&next, "f"); 3];
            if k < 14 {
                calls.push(at(&lattice(k + 2), "f"));
            }
            calls.push(at(&this, "g"));
            assert_eq!(l.calls(&at(&this, "f")), calls, "{this}::f");
            // `spawn g | remap` is the last instruction, and every instruction before it calls once
            assert_eq!(
                l.remap(&at(&this, "f"), calls.len() - 1),
                vec![((600 + k).to_string(), at(&next, "g"))],
                "{this}::f"
            );
        }
        assert_eq!(l.calls("lattice/l15::f"), s(&["n/n::n"]));
    }

    // ---- things that have to fail ----

    #[test]
    fn missing_symbol() {
        assert!(link_err("missing_symbol").contains("[E0035]"));
    }

    #[test]
    fn missing_symbol_deep() {
        assert!(link_err("missing_symbol_deep").contains("[E0035]"));
    }

    #[test]
    fn missing_module() {
        assert!(link_err("missing_module").contains("[E0038]"));
    }

    #[test]
    fn spawn_lib_init() {
        link_err("spawn_lib_init");
    }
}
