//! Diagnostics: the compiler's own lexer errors, plus the checks that the linker and the
//! object-placement stage would do for this file.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
};

use gdlib::cclocallevels::gdobj::{meta::GDObjConfig, structs::ItemType};
use lsp_types::{Diagnostic, DiagnosticSeverity, Url};
use tasmc::{
    core::{
        flags::{FlagValue, UnparsedFlagInt},
        structs::{
            HandlerArgs, HandlerData, InstrType, Instruction, TasmValue, fits_arg_signature,
        },
    },
    instr::{capped_modifier_warning, capped_modifiers, get_item_spec, placeholder_panic_fn},
};

use crate::{
    index::DocIndex,
    spec::prim_name,
    text::{display_path, range, split_lines, trimmed_span},
    world::{CodedError, External, World, external_error, lex},
};

struct Sink<'a> {
    file: String,
    lines: Vec<&'a str>,
    out: Vec<Diagnostic>,
}

impl Sink<'_> {
    fn push(&mut self, line: usize, code: i32, details: &str) {
        self.push_with(line, code, details, DiagnosticSeverity::ERROR);
    }

    fn warn(&mut self, line: usize, code: i32, details: &str) {
        self.push_with(line, code, details, DiagnosticSeverity::WARNING);
    }

    fn push_with(&mut self, line: usize, code: i32, details: &str, severity: DiagnosticSeverity) {
        let text = self.lines.get(line).copied().unwrap_or_default();
        let (start, end) = trimmed_span(text);
        let message = if code > 0 {
            format!("{}:{}\n[E{code:0>4}]: {details}", self.file, line + 1)
        } else {
            format!("{}:{}\n{details}", self.file, line + 1)
        };
        let diag = Diagnostic {
            range: range(line, text, start, end),
            severity: Some(severity),
            source: Some("tasm".into()),
            message,
            ..Default::default()
        };
        if !self.out.contains(&diag) {
            self.out.push(diag);
        }
    }
}

pub fn diagnostics(world: &World, uri: &Url, text: &str) -> Vec<Diagnostic> {
    let path = uri.to_file_path().ok();
    let file = path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| uri.to_string());
    let fname = path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.clone());
    let mut sink = Sink {
        file,
        lines: split_lines(text),
        out: vec![],
    };

    let index = world.index_for(uri, text);
    let tasm = match lex(text, &fname, world.require_entry_point) {
        Ok(t) => t,
        Err(e) => {
            sink.push(0, e.errcode, &e.details);
            return sink.out;
        }
    };
    for e in &tasm.errors {
        sink.push(e.line.unwrap_or(0), e.errcode, &e.details);
    }

    for import in &index.imports {
        let module = import.path.as_ref().and_then(|p| world.module(p));
        match module {
            None => sink.push(
                import.line,
                43,
                &format!(
                    "Unable to resolve path for module {} ({}).",
                    import.raw,
                    import
                        .path
                        .as_ref()
                        .map(|p| display_path(p))
                        .unwrap_or_else(|| "file is not saved".into())
                ),
            ),
            Some(m) if !m.errors.is_empty() => {
                let first = &m.errors[0];
                sink.push(
                    import.line,
                    44,
                    &format!(
                        "Unable to compile {} ({} error(s)). First error, line {}: [E{:0>4}] {}",
                        display_path(&m.path),
                        m.errors.len(),
                        first.line.unwrap_or(0) + 1,
                        first.errcode,
                        first.details
                    ),
                );
            }
            Some(_) => {
                if let Some(chain) = path
                    .as_deref()
                    .and_then(|p| world.import_cycle(p, &index, &import.module))
                {
                    sink.push(
                        import.line,
                        45,
                        &format!(
                            "Circular dependency between modules: {}",
                            chain.join(" -> ")
                        ),
                    );
                }
            }
        }
    }

    for routine in &tasm.routines {
        for instr in &routine.instructions {
            match check_instruction(world, &index, instr) {
                Ok(Some(warning)) => sink.warn(instr.line_number, 48, &warning),
                Ok(None) => {}
                Err((code, msg)) => sink.push(instr.line_number, code, &msg),
            }
        }
    }

    sink.out
}

/// Returns the text of a warning (E0048) if the instruction compiles but GD would change it.
fn check_instruction(
    world: &World,
    index: &DocIndex,
    instr: &Instruction,
) -> Result<Option<String>, CodedError> {
    let data = place_instruction(world, index, instr)?;
    let capped = capped_modifiers(&data.objects);
    Ok((!capped.is_empty()).then(|| capped_modifier_warning(&capped)))
}

/// Links an instruction's external references and runs its handler, mirroring
/// `linker::post_link_processing` and `Tasm::handle_instruction`. Returns the objects it is made of.
pub fn place_instruction(
    world: &World,
    index: &DocIndex,
    instr: &Instruction,
) -> Result<HandlerData, CodedError> {
    let mut args = instr.args.clone();
    for arg in args.iter_mut() {
        if let TasmValue::RoutineRef(symbol) = arg {
            *arg = match symbol.is_local {
                true => TasmValue::Group(symbol.get_group().unwrap_or(1)),
                false => match world.lookup(index, &symbol.root, &symbol.ident) {
                    External::Routine { .. } => TasmValue::Group(1),
                    External::Alias { alias, .. } => crate::index::safe_to_value(&alias.value)?,
                    other => return Err(external_error(other, &symbol.root, &symbol.ident)),
                },
            };
        }
    }

    let mut handler = instr.handler_fn;
    if handler as usize == placeholder_panic_fn as *const () as usize {
        handler = match instr
            .ident
            .argsets()
            .find(|(sig, _)| fits_arg_signature(&args, sig))
        {
            Some((_, h)) => h,
            None => {
                let types = args
                    .iter()
                    .map(|a| prim_name(&a.get_type()))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err((
                    42,
                    format!(
                        "Instruction {} has no argument handler for the argset [{types}]",
                        instr.ident
                    ),
                ));
            }
        };
    }

    let mut flags = instr.flags.clone();
    for flag in flags.iter_mut() {
        match &flag.value {
            FlagValue::ExternRefsDict(entries) => {
                let mut dict = vec![];
                for (k, v) in entries {
                    dict.push((flag_entry(world, index, k)?, flag_entry(world, index, v)?));
                }
                flag.value = FlagValue::Dict(dict);
            }
            FlagValue::ExternRefsList(entries) => {
                let mut list = vec![];
                for entry in entries {
                    list.push(flag_entry(world, index, entry)?);
                }
                flag.value = FlagValue::List(list);
            }
            _ => {}
        }
    }

    if instr.itype == InstrType::Arithmetic
        && let Some(item) = args.first().and_then(get_item_spec)
        && matches!(item.get_type(), ItemType::Attempts | ItemType::MainTime)
    {
        return Err((
            4,
            format!("Cannot overwrite value of {:?}.", item.get_type()),
        ));
    }

    let flag_by_ident = &flags
        .iter()
        .map(|f| (f.ident.clone(), f))
        .collect::<HashMap<_, _>>();
    let handler_args = HandlerArgs {
        args: &args,
        cfg: GDObjConfig::default(),
        curr_group: 1,
        displayed_items: 0,
        flag_by_ident,
        unordered_start: false,
        line: instr.line_number,
        is_release: false,
    };
    match catch_unwind(AssertUnwindSafe(|| handler(handler_args))) {
        Ok(Ok(data)) => Ok(data),
        Ok(Err(e)) => Err((e.errcode, e.details)),
        // handlers unwrap flag values of the wrong type, e.g. `delay:{...}`
        Err(_) => Err((
            -1,
            "The compiler crashed while building this instruction.".into(),
        )),
    }
}

/// Resolves an entry of a dict (`remap`) or list (`groups`) flag.
fn flag_entry(world: &World, index: &DocIndex, entry: &UnparsedFlagInt) -> Result<i32, CodedError> {
    match entry {
        UnparsedFlagInt::Int(i) | UnparsedFlagInt::Item(i) => Ok(*i),
        UnparsedFlagInt::Path(p) => match p.is_local {
            true => Ok(p.get_group().unwrap_or(1) as i32),
            false => world.resolve_dict_entry(index, &format!("{}::{}", p.root, p.ident)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_flag_entries_are_resolved() {
        let world = World::new(std::path::PathBuf::new(), false);
        let path = std::env::temp_dir().join("tasm_lsp_list_flag.tasm");
        let uri = Url::from_file_path(&path).unwrap();
        let text = "_init:\n    alias extra, g7\n\n_start:\n    add c1, 1 | groups:[5, extra, done]\n    add c1, 1 | groups:[5, nolib::x]\n\ndone:\n    event done, 71\n";
        let lines = diagnostics(&world, &uri, text)
            .iter()
            .map(|d| d.range.start.line)
            .collect::<Vec<_>>();
        assert_eq!(lines, [5]);
    }

    #[test]
    fn large_modifiers_are_warnings() {
        let world = World::new(std::path::PathBuf::new(), false);
        let path = std::env::temp_dir().join("tasm_lsp_modifier_limit.tasm");
        let uri = Url::from_file_path(&path).unwrap();
        let text = "_start:\n    mov c1, 1000000000\n    div t1, 4294967296\n    se done, c1, c2 | rmod:2000000000\n\ndone:\n    nop\n";
        let diags = diagnostics(&world, &uri, text);
        let found = diags
            .iter()
            .map(|d| (d.range.start.line, d.severity))
            .collect::<Vec<_>>();
        assert_eq!(
            found,
            vec![
                (2, Some(DiagnosticSeverity::WARNING)),
                (3, Some(DiagnosticSeverity::WARNING)),
            ]
        );
    }
}
