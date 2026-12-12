use paste::paste;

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

    // // file in the `example_programs` directory without an entry point
    // ($file:literal, example_no_entry_point) => {
    //     paste! {
    //         #[test]
    //         fn [<example _ $file>]() {
    //             let (mut res, group) = crate::parse_main(&crate::Args::test_args(
    //                 format!("../example_programs/{}.tasm", $file),
    //                 false
    //             ))
    //             .unwrap();
    //             match res.handle_routines_inner("", group, false, false) {
    //                 Ok(_) => return,
    //                 Err(e) => {
    //                     print_errors(e, "errors");
    //                     panic!()
    //                 }
    //             }
    //         }
    //     }
    // };

    // tests compiler-defined implementations located in `tests/compdef_{ident}.tasm`
    // todo: move these to stdlib
    ($file:literal, compdef) => {
        paste! {
            #[test]
            fn [<compdef _ $file>]() {
                let (mut res, group) = crate::parse_main(&crate::Args::test_args(
                    format!("../tests/compdef_{}.tasm", $file),
                    false,
                ))
                .unwrap();
                res.handle_routines_inner("", group, false, false).unwrap();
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

// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("fetch", example_no_entry_point);
// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("fib_in_memory", example);
tasm_test!("coin_counter", example);
tasm_test!("collatz", example);
tasm_test!("incrementer", example);
tasm_test!("is_c1_prime", example);
tasm_test!("list_search", example);
// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("pointer_test", example);
// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// tasm_test!("pointer_test1", example);
tasm_test!("memory_basics", example);
tasm_test!("proc_control", example);
tasm_test!("project_euler_1", example);
tasm_test!("project_euler_2", example);
tasm_test!("project_euler_6", example);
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
tasm_test!("unlinked_alias_routine", false);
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
tasm_test!("tab_spacing", true);
tasm_test!("timer_not_counter", false);
tasm_test!("timerops", true);
tasm_test!("trailing_comma", false);
tasm_test!("values", true);
tasm_test!("vec_test", true);
// compdef: internal compiler-defined implementation
tasm_test!("swap", compdef);
tasm_test!("min", compdef);
tasm_test!("max", compdef);
// stdlib
tasm_test!("mem_8bit", stdlib);
tasm_test!("mem_13bit", stdlib);
tasm_test!("math", stdlib);
tasm_test!("compare", stdlib);
tasm_test!("bits", stdlib);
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

// this benchmark is no longer valid because the file uses deprecated syntax which is no longer supported by the compiler
// #[test]
// fn parse_tasm() -> anyhow::Result<()> {
//     let mut parse_start = Instant::now();
//     let (mut res, group) = crate::parse_main(&crate::Args::test_args(
//         "../programs/nuclear_reactor.tasm".into(),
//         true,
//     ))
//     .unwrap();

//     println!(
//         "Parse time: {:.3}ms",
//         parse_start.elapsed().as_micros() as f64 / 1000.0
//     );

//     parse_start = Instant::now();
//     let _level = match res.handle_routines_inner("", group, false, false) {
//         Ok(m) => m,
//         Err(e) => {
//             print_errors(e, "errors");
//             panic!()
//         }
//     };
//     println!(
//         "Serialise time: {:.3}ms",
//         parse_start.elapsed().as_micros() as f64 / 1000.0
//     );

//     // level.export_to_gmd("test.gmd")?;
//     Ok(())
// }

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
    let spaces = |seconds: f32, is_release: bool| {
        crate::instr::fns::waits(HandlerArgs {
            args: &[TasmValue::Number(seconds)],
            is_release,
            ..Default::default()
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
