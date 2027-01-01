//! Inlay hints: what an arithmetic instruction computes, or what a compare checks, at the end of its line.
//!
//! The text is made from the trigger that the compiler's handler builds, so that flags and the defaults
//! of each instruction are always included.

use gdlib::cclocallevels::gdobj::{
    ItemCompareTrigger, ItemEditTrigger, ObjectProperties,
    structs::{CompareOp, CompareOperand, Item, Op, RoundMode, SignMode},
};
use lsp_types::{InlayHint, InlayHintLabel, Position, Range, Url};

use crate::{
    diagnostics::place_instruction,
    line::parse_instr_line,
    text::{split_lines, utf16_col},
    world::{World, lex},
};

/// Hints for the lines in `range`. Lines with errors have none.
pub fn hints(world: &World, uri: &Url, text: &str, range: Range) -> Vec<InlayHint> {
    let Ok(tasm) = lex(text, uri.path(), false) else {
        return vec![];
    };
    let index = world.index_for(uri, text);
    let lines = split_lines(text);
    let visible = range.start.line as usize..=range.end.line as usize;

    tasm.routines
        .iter()
        .flat_map(|r| &r.instructions)
        .filter(|i| visible.contains(&i.line_number))
        .filter(|i| !tasm.errors.iter().any(|e| e.line == Some(i.line_number)))
        .filter_map(|instr| {
            let line = *lines.get(instr.line_number)?;
            // items are shown as they are written, e.g. with the name of their alias
            let args: Vec<String> = parse_instr_line(line)?
                .args
                .into_iter()
                .map(|(_, arg)| arg)
                .collect();
            let trigger = place_instruction(world, &index, instr).ok()?;
            let trigger = trigger.objects.first()?;
            let label = match ItemEditTrigger::from_object(trigger) {
                Some(edit) => describe_edit(&edit, &args),
                None => describe_compare(&ItemCompareTrigger::from_object(trigger)?, &args),
            }?;
            Some(InlayHint {
                // after the comment, so that the code isn't moved
                position: Position::new(instr.line_number as u32, utf16_col(line, line.len())),
                label: InlayHintLabel::String(label),
                kind: None,
                text_edits: None,
                tooltip: None,
                padding_left: Some(true),
                padding_right: None,
                data: None,
            })
        })
        .collect()
}

fn op_symbol(op: Op) -> &'static str {
    match op {
        Op::Set => "=",
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Div => "/",
    }
}

/// GD rounds first, then sets the sign.
fn rounded(rounding: RoundMode, sign: SignMode, text: String) -> String {
    let text = match rounding {
        RoundMode::None => text,
        RoundMode::Nearest => format!("round({text})"),
        RoundMode::Floor => format!("floor({text})"),
        RoundMode::Ceiling => format!("ceil({text})"),
    };
    match sign {
        SignMode::None => text,
        SignMode::Absolute => format!("|{text}|"),
        SignMode::Negative => format!("-|{text}|"),
    }
}

/// `target = target <assign_op> ((a <id_op> b) <modifier>)`. The part on the right is rounded by
/// `resmode`, and the whole by `finmode`.
fn describe_edit(edit: &ItemEditTrigger, args: &[String]) -> Option<String> {
    let target = args.first()?;
    let modify = if edit.multiply_mod { Op::Mul } else { Op::Div };
    let modified = |text: String| match edit.modifier {
        1.0 => text,
        m => format!("{text} {} {m}", op_symbol(modify)),
    };

    let value = match (edit.operand1, edit.operand2) {
        (None, None) => edit.modifier.to_string(),
        (Some(_), Some(_)) => {
            // `=` isn't an operator between two items
            if edit.id_op == Op::Set {
                return None;
            }
            let both = format!(
                "{} {} {}",
                args.get(1)?,
                op_symbol(edit.id_op),
                args.get(2)?
            );
            match edit.modifier {
                1.0 => both,
                _ => modified(format!("({both})")),
            }
        }
        _ => modified(args.get(1)?.clone()),
    };
    let value = rounded(edit.id_rounding, edit.id_sign, value);

    // GD applies the final rounding to `=` too, unlike gdlib's `ItemEditTrigger::eval_result`
    let finish = |text| rounded(edit.result_rounding, edit.result_sign, text);
    let unrounded = edit.result_rounding == RoundMode::None && edit.result_sign == SignMode::None;
    Some(match edit.assign_op {
        Op::Set => format!("{target} = {}", finish(value)),
        op if unrounded => format!("{target} {}= {value}", op_symbol(op)),
        op => {
            // `a + (b + c)`, but `a + b` and `a + floor(b + c)`
            let bare = edit.id_rounding == RoundMode::None && edit.id_sign == SignMode::None;
            let value = match bare && (value.contains(' ') || value.starts_with('-')) {
                true => format!("({value})"),
                false => value,
            };
            format!(
                "{target} = {}",
                finish(format!("{target} {} {value}", op_symbol(op)))
            )
        }
    })
}

fn describe_compare(compare: &ItemCompareTrigger, args: &[String]) -> Option<String> {
    // <routine> [<routine>] <left> <right>
    let (routines, sides) = args.split_at_checked(args.len().checked_sub(2)?)?;
    let side = |operand: &CompareOperand, name: &String| {
        let text = match (operand.operand_item, operand.modifier) {
            // a number is stored as the modifier of item 0
            (Item::Counter(0), number) => number.to_string(),
            (_, 1.0) if matches!(operand.mod_op, Op::Mul | Op::Div | Op::Set) => name.clone(),
            (_, m) => {
                // GD treats `=` as `*` here
                let op = match operand.mod_op {
                    Op::Set => Op::Mul,
                    op => op,
                };
                format!("{name} {} {m}", op_symbol(op))
            }
        };
        rounded(operand.rounding, operand.sign, text)
    };
    let operator = match compare.compare_op {
        CompareOp::Equals => "==",
        CompareOp::Greater => ">",
        CompareOp::GreaterOrEquals => ">=",
        CompareOp::Less => "<",
        CompareOp::LessOrEquals => "<=",
        CompareOp::NotEquals => "!=",
    };
    let mut text = format!(
        "if {} {operator} {}",
        side(&compare.lhs, &sides[0]),
        side(&compare.rhs, &sides[1])
    );
    if compare.tolerance != 0.0 {
        text += &format!(" (±{})", compare.tolerance);
    }
    text += &format!(" → {}", routines.first()?);
    if let Some(otherwise) = routines.get(1) {
        text += &format!(", else → {otherwise}");
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hint of each line of a routine, or "" for lines without one.
    fn hints_of(body: &[&str]) -> Vec<String> {
        let world = World::new(std::path::PathBuf::new(), false);
        let uri = Url::from_file_path(std::env::temp_dir().join("tasm_lsp_inlay.tasm")).unwrap();
        let head = "_init:\n    alias total, c5\n    alias HALF, 0.5\n\na:\n    nop\nb:\n    nop\n_start:\n";
        let text = format!("{head}    {}\n", body.join("\n    "));
        let all = Range::new(Position::new(0, 0), Position::new(1000, 0));
        let found = hints(&world, &uri, &text, all);
        let first = head.lines().count() as u32;
        (0..body.len() as u32)
            .map(|i| {
                let hint = found.iter().find(|h| h.position.line == first + i);
                match hint.map(|h| &h.label) {
                    Some(InlayHintLabel::String(s)) => s.clone(),
                    _ => String::new(),
                }
            })
            .collect()
    }

    fn check(cases: &[(&str, &str)]) {
        let lines: Vec<&str> = cases.iter().map(|c| c.0).collect();
        for ((line, expected), found) in cases.iter().zip(hints_of(&lines)) {
            assert_eq!(found, *expected, "{line}");
        }
    }

    #[test]
    fn arithmetic() {
        check(&[
            ("mov c1, 5", "c1 = 5"),
            ("mov c1, -5", "c1 = -5"),
            ("mov c1, c1 | resmode:+", "c1 = |c1|"),
            ("add total, 1 ; comment", "total += 1"),
            ("sub c1, c2", "c1 -= c2"),
            ("mul total, HALF", "total *= 0.5"),
            ("div c3, c1, c2", "c3 = c1 / c2"),
            ("mul c3, c1, 2", "c3 = c1 * 2"),
            ("div c3, c1, 2", "c3 = c1 / 2"),
            (
                "add c3, c1, c2 | itemmod:2 divmod:true",
                "c3 = (c1 + c2) / 2",
            ),
            ("add c3, c1, c2 | op:* iter:-", "c3 -= c1 * c2"),
            // flooring: of the item result with 3 arguments, and of the final result with 2
            ("fldiv c3, c1, c2", "c3 = floor(c1 / c2)"),
            ("fldiv c3, c1, 2", "c3 = floor(c1 / 2)"),
            ("fldiv c3, 2", "c3 = floor(c3 / 2)"),
            // finmode applies to `=` in GD
            (
                "div c3, c1, c2 | resmode:+ finmode:ceil",
                "c3 = ceil(|c1 / c2|)",
            ),
            (
                "add c3, c1 | itemmod:3 finmode:round-",
                "c3 = -|round(c3 + (c1 * 3))|",
            ),
            ("add c3, -2 | finmode:+", "c3 = |c3 + (-2)|"),
            ("~add c1, POINTS", "c1 += POINTS"),
        ]);
    }

    #[test]
    fn compares() {
        check(&[
            ("se a, c1, 5", "if c1 == 5 → a"),
            ("isne a, c1, total", "if c1 != total → a"),
            ("sl a, c1, HALF", "if c1 < 0.5 → a"),
            ("fge a, b, c1, c2", "if c1 >= c2 → a, else → b"),
            ("ifle a, g9, c1, c2", "if c1 <= c2 → a, else → g9"),
            (
                "sg a, c1, c2 | lmod:2 lmode:+ rmod:3 rmodop:- rmode:floor",
                "if |c1 * 2| > floor(c2 - 3) → a",
            ),
            // adding 1 is not the same as multiplying by it
            ("se a, c1, c2 | lmodop:+", "if c1 + 1 == c2 → a"),
            // rmod replaces the number
            ("se a, c1, 10 | rmod:2", "if c1 == 2 → a"),
            ("se a, t1, 1 | tol:0.5", "if t1 == 1 (±0.5) → a"),
        ]);
    }

    #[test]
    fn other_lines_have_none() {
        check(&[
            ("spawn a", ""),
            ("wait 2", ""),
            ("add c1", ""),
            ("add c1, 1 | nope:1", ""),
            ("mov ATTEMPTS, 1", ""),
            ("se nowhere::a, c1, 1", ""),
            ("add c1, 1", "c1 += 1"),
        ]);
    }
}
