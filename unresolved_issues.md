# Unresolved issues

An audit of the TASM codebase. It covers the compiler (`rtasm/src`, excluding `decomp.rs`), the standard library, example programs, docs, install scripts, CI and the VS Code extension. The decompiler and `tasm-lsp` were excluded as experimental.

The compiler audit reflects the working tree as of 2026-10-10, including the uncommitted removal of `ADDM`/`SUBM`/`ADDD`/`SUBD` and the `IMPORTSTD` path fix. Items marked **(verified)** were reproduced by compiling a small probe program. The rest come from reading the code.

Severity: 🔴 wrong output or crash · 🟠 confusing or silently wrong behaviour · 🟡 design/consistency · ⚪ cosmetic/cleanup.

## Contents
1. [Compiler: group allocation](#1-compiler-group-allocation)
2. [Compiler: lexer and value parsing](#2-compiler-lexer-and-value-parsing)
3. [Compiler: flags](#3-compiler-flags)
4. [Compiler: instruction handlers](#4-compiler-instruction-handlers)
5. [Compiler: linker and modules](#5-compiler-linker-and-modules)
6. [Compiler: errors and diagnostics](#6-compiler-errors-and-diagnostics)
7. [Compiler: CLI and export](#7-compiler-cli-and-export)
8. [Language design and syntax](#8-language-design-and-syntax)
9. [Standard library and example programs](#9-standard-library-and-example-programs)
10. [Tests](#10-tests)
11. [Documentation](#11-documentation)
12. [Install scripts, CI and tooling](#12-install-scripts-ci-and-tooling)

---

<!--
## Fixed issues 
- 1.1. Auxiliary groups no longer collide with routine groups or with each other
- 1.2. An empty `_init` no longer gives the next routine group 0
- 1.3. Empty routines get no group, and referencing one is an error (E0047)
- 1.4. The group limit (E0001) is checked after auxiliary groups are allocated
- 1.5. Imported modules no longer leave gaps in the group range
- 1.6. `Using groups X - Y` includes auxiliary groups
- 1.7. `--group-offset` rejects negative values and values above the group limit
- 2.1. `ALIAS` with one argument reports E0012 instead of panicking
- 2.2. Non-ASCII characters after `C`/`T`/`G`/`b` no longer panic
- 2.3. Instructions without arguments accept flags
- 2.4. Unterminated dict flags are reported as errors
- 2.5. Dict flags emit useful errors
- 2.6. Routine names are validated
- 2.7. Aliases can't shadow routines (E0046) or built-ins
- 2.8. Indented lines before the first routine are an error
- 2.9. Item, group and collision block IDs are range-checked
- 2.10. Float flags and arguments are no longer restricted inconsistently
- 2.11. Hex syntax is consistent
- 2.12. `\`-escaped strings are literals and never resolve to routines
- 2.14. Import failures are flagged as errors
- 2.16. stdlib directory is now error-resistant
- 2.17. The module docs in `lexer.rs` are up to date
- 3.1. Flags are accepted per instruction and unknown flags are rejected
- 3.2. `COLL`'s `nospawn` and `onexit` flags are registered
- 3.3. Roundsign flag parsing is fixed with error handling
- 3.4. Duplicate flags are rejected
- 3.5. Flag parsing errors are helpful
- 3.6. Flags can use alias values
- 4.1. 3-argument `DIV`/`FLDIV` with a number divides
- 4.2. References to the removed `ADDM`/`SUBM`/`ADDD`/`SUBD` are gone
- 4.3. `WAITS` follows the spawn-order speed and rounds instead of truncating
- 4.6. `RAWTRG` in `_init` no longer adds group 0
- 4.10. `TSPAWN` argset aligned with group beginning convention
- 5.1. Level labels show `module::name` instead of absolute file paths
- 5.2. Only routines reachable from the program are linked, and linked routines are named after the module that defines them
- 6.1. `tasmc` exits with a non-zero status on errors
- 6.3. Error messages are more helpful
- 6.5. Fixed inaccurate error docs
- 7.1. A missing savefile is reported as an error
- 7.2. `--clipboard` no longer panics
- 7.5. Levels use the latest GD version instead of a hard-coded one
- 7.6. The WSLive payload is valid JSON
- 7.7. The `-e` flag is no longer misused
- 7.8. `--gmd`/`--gdlvl` write to the given file path, keeping its directory
- 9.1. `math::modulo_fork` no longer remaps its own inputs
- 9.2. `consts::NEG_INT_LIMIT` is -2147483648
- 9.5. The legacy examples that used the removed `LM*` memory instructions are removed
- 9.6. Stdlib naming follows CONTRIBUTING.md
- 9.7. stdlib/compare.tasm is finished
- 9.8. `mem_14bit` is replaced by `mem_13bit`, which documents its real range (1–8,192)
- 9.9. The off-by-one `slow_shift_left`/`slow_shift_right` are replaced by `fast_shift_*`/`raw_shift_*`
- 10.1. `tests/all_instructions.tasm` no longer uses removed instructions
- 10.3. All files in directories `stdlib` and `example_programs` are tested
- 10.4. Stale test infrastructure is removed
- 11.1. There is one reference page
- 11.3. The README links to the book instead of a tutorial built on removed instructions
- 11.4. The Retype config has the real site URL
- 12.1. Installers validate input and download before removing the existing install
- 12.2. Installers work non-interactively (`-Toolchain`/`--toolchain`, `-Force`/`--yes`), accept versions without `v`, use private temp dirs, and edit PATH safely (Windows keeps `%VAR%` entries; Linux uses marked lines, supports fish and `set -euo pipefail`); `linux.sh` is executable
- 12.4. `.gitattributes` forces LF for shell scripts, and `.gitignore` is cleaned up
- 12.5. `scripts/stdlib_memory.py` matches the stdlib
- 12.6. The VS Code extension's metadata, README and grammar are fixed
-->

## 1. Compiler: group allocation

All issues in this section are fixed.

---

## 2. Compiler: lexer and value parsing

All issues in this section are fixed.

<!-- not really, but the ones below I decided are not worth to fix -->

<!-- ### 2.13 🟡 Nested `::` paths silently become strings (verified)
**File:** `rtasm/src/core/structs.rs:182-189, 374-390`

**Problem:** `a::b::c` fails `split_at_str_once` and falls through to `String`, giving E0027 `[String]` instead of "nested module paths are not supported". 

wontfix -->

<!-- ### 2.15 🟡 Byte-based keyword stripping
**File:** `rtasm/src/lexer.rs:124-131, 193-197`

**Problem:** `IMPORT`/`IMPORTSTD`/`ALIAS` detection uses `to_uppercase().starts_with("IMPORT ")` and then slices fixed byte offsets (7/10/6). It works for ASCII, but it's fragile and duplicates the instruction tokenizer. `~ALIAS` (concurrent alias) is silently accepted.

**Potential fixes:** Tokenize directives with the same code path as instructions. 

wontfix -->

<!-- ### 2.18 ⚪ Dead or misleading code in `structs.rs`
**File:** `rtasm/src/core/structs.rs`

**Problem:**
- `TasmValue::UnresolvedAlias` is a "temporary state" that is never constructed.
- `Routine::empty` and the "legacy: N" comments on `RoutineData` are leftovers.
- `HandlerData` comments mention `malloc`.
- `InstrType::Debug` says "only used by the emulator" (the emulator is legacy).
- `Tasm.lines` keeps the whole file.  
- The `unsafe { unreachable_unchecked() }` calls (lines 201, 235) are unnecessary and become undefined behaviour if the match arms are ever edited. Use `unreachable!()`. 

wontfix -->

---

## 3. Compiler: flags

All issues in this section are fixed.

<!-- ### 3.7 ⚪ `From<FlagValue>` impls `unwrap`
**File:** `rtasm/src/core/flags.rs:95-119`

**Problem:** These panic if the stored type doesn't match. They are only safe because `get_flag_type` maps names to types globally; a flag reused with a different type would crash. Prefer `TryFrom`. 

wontfix -->

---

## 4. Compiler: instruction handlers

<!-- ### 4.4 🟡 IOBlock positions aren't validated
**File:** `rtasm/src/instr/fns.rs:763-790`

**Problem:** Negative positions, position 0 (which overlaps the automatic `start` block) and duplicate positions are accepted silently.

**Potential fixes:** Error or warn on position ≤ 0 and duplicates. 

wontfix -->

### 4.7 🟡 `RAW`/`RAWTRG` can't contain `;` or `|`, and tabs are rewritten
**Files:** `rtasm/src/lexer.rs:858-863`, `rtasm/src/instr/fns.rs:866-901`

**Problem:** Comment stripping happens before tokenizing, so object strings keep only one object. The handlers' `.split(';')` is dead code. Tabs are also converted to spaces inside raw strings. Malformed object strings are passed to `GDObject::parse_str` unchecked.

**Potential fixes:** Strip comments only outside raw arguments (e.g. `RAW` takes the rest of the raw line), or support a quoted or block form. Validate the object strings.

### 4.8 🟡 `EVENT` silently truncates and defaults its flags
**File:** `rtasm/src/instr/fns.rs:993-1024`

**Problem:**
- `extra1` is cast with `as i16` (no range check).
- An invalid `extra2` becomes the default via `unwrap_or_default()` with no error.
- Only one event per trigger is supported, although GD event triggers accept several.
- E0019 is reused here while `structs.rs:241` says "errcode 18 and 19 are defunct".

<!-- ### 4.9 ⚪ Misleading internal names
**File:** `rtasm/src/instr/mod.rs:477-497`, `rtasm/src/instr/fns.rs`

**Problem:**
- `LowerCompOp::le` means **less than** and `leq` means less-or-equal (likewise `ge`/`geq`). `le` conventionally means `<=`.
- `KILL` maps to `stop`, and `TOGGLEON`/`TOGGLEOFF` map to `ton`/`toff`.
- `GROUP_SPAWN_DELAY` (0.0044 s) is documented as "length of 1 game tick", but a tick is 1/240 ≈ 0.004167 s.
- `placeholder_panic_fn` doesn't panic (it returns an error with code `-1`, which prints as `[E-001]`). 

wontfix -->

<!-- ### 4.10 🟡 Inconsistent argument order across instructions
**File:** `rtasm/src/instr/mod.rs:353-357`

**Problem:** Most instructions take the target group first (`SE g, a, b`, `COLL g, h1, h2`), but `TSPAWN` takes it last (`TSPAWN T1, start, end, g`). `IOBLOCK` takes `group, position, label`, while `EVENT` takes `group, id`. Arithmetic puts the result first.

**Potential fixes:** Document the convention ("targets first"), and consider reordering `TSPAWN` in a minor release with a deprecation path. -->

---

## 5. Compiler: linker and modules

### 5.3 🟠 Module identity is the file stem, and it is global
**Files:** `rtasm/src/linker.rs:251, 398-434`

**Problem:**
- `import a/utils` and `import b/utils` can't both be used: `resolve_dependency_path` picks the first stem match.
- `dependency_map` is keyed by stem across *all* modules. If two different modules each import a different `utils.tasm`, remap resolution in `post_link_processing` can use the wrong one.
- There is no `import ... as name`.

**Potential fixes:** Key dependencies by `(importing module, stem)` or by canonical path, add `IMPORT path AS name`, and error on ambiguous stems.

### 5.4 🟠 Linker errors stop at the first error and use ad-hoc formats
**Files:** `rtasm/src/linker.rs` (many `anyhow!` returns), `rtasm/src/main.rs:161-186`

**Problem:**
- Linking stops at the first error (`?`).
- Errors are formatted strings with hand-written `[E00NN]`, no line numbers or routine names, in three different styles.
- The final message always says `Unable to parse main module: lexing failed`, even when linking failed.

**Potential fixes:** Return `Vec<TasmError>` from the linker, and include the file, line and routine of the referencing instruction.

### 5.5 🟠 Errors in imported modules can be reported against the wrong file
**File:** `rtasm/src/linker.rs:718`

**Problem:** `find_handler_for_instr(&instr, &module.fname, ...)` uses the *main* module's file name for instructions that came from a library, together with the library's line number.

**Potential fixes:** Store the source file on each `Routine` (or `Instruction`).

### 5.6 🟠 Duplicate removal relies on unique group numbers
**File:** `rtasm/src/linker.rs:660-662`

**Problem:** Routines are deduplicated with `dedup_by(|a, b| a.group == b.group)`. This silently drops a routine if two distinct routines ever share a group (see 1.2).

**Potential fixes:** Deduplicate by mangled identity, and assert that groups are unique.

### 5.7 🟡 Imported aliases aren't resolved like local ones
**Files:** `rtasm/src/linker.rs:295-316, 686-707`

**Problem:** External alias values go through `TasmValue::to_value` only. An alias in a library whose value is a routine name becomes a `String`, not that library's routine. Local aliases do resolve to routines.

<!-- ### 5.8 🟡 `PathBuf::add_extension` may need a newer Rust than declared
**File:** `rtasm/src/linker.rs:413`, `rtasm/Cargo.toml` (`rust-version = "1.88"`)

**Problem:** `PathBuf::add_extension` was stabilized after 1.88 (believed to be 1.91), so the MSRV in `Cargo.toml` and README may be wrong. Not verified here.

**Potential fixes:** Run `cargo +1.88 check`, then either bump `rust-version` or use `set_extension` / `with_extension`. -->

### 5.9 ⚪ Windows verbatim paths in output
**Files:** `rtasm/src/main.rs:145`, `rtasm/src/linker.rs:414`

**Problem:** `canonicalize()` produces `\\?\C:\...` paths, which appear in every error message. Error headers also print them Debug-escaped (`"\\\\?\\C:\\..."`).

**Potential fixes:** Use the `dunce` crate, or strip the prefix for display. Print paths with `Display`.

### 5.10 🔴 Local routines with the same name in different modules collide during linking (verified)
**File:** `rtasm/src/linker.rs:150, 296, 312, 316-319, 329-331, 398-401` (`routine_cache` in `parse_module` and `index_routine_deps`)

**Problem:** `index_routine_deps` records the routines it has visited in `routine_cache`, keyed by `symbol.hashable()`, which is only `(root, ident)`. A local reference has `root = None`, so a local `helper` in module `a` and a local `helper` in module `b` both get the key `(None, "helper")`. The check at line 329 then skips whichever is reached second, and it never gets linked:

```
; main.tasm: _init: import a       _start: spawn a::used
; a.tasm:    _init: import b       used: spawn helper / spawn b::x       helper: add c1, 1
; b.tasm:    x: spawn helper       helper: add c2, 1
```

This fails with `[E0040] Routine helper is referenced but was not linked into the program`, because `b::helper` was skipped. If the two spawns in `used` are swapped, `a::helper` is the one left out.

The same key problem also works the other way. `b::x` reached from another module has the key `(Some("b"), "x")`, but reached from inside `b` it has the key `(None, "x")`, so the same routine is walked and copied twice. Only the sort-and-dedup by group at line 420 hides this (see 5.6).

Two smaller problems with `routine_cache`:
- The `bool` in `(Routine, bool)` is never read. Lines 329 and 170 only check whether the key is there, or read the routine.
- `Routine::default()` at line 312 is a placeholder that only marks a routine as in progress.

**Potential fixes:**
- Key visited routines by the module that defines them: `HashSet<(PathBuf, String)>`, from `(dependency_path.clone(), routine.ident.clone())`. Insert the key before recursing, as line 312 does now, so cycles between routines still terminate. Collect the output in a separate `Vec<Routine>`, pushing `mangled(routine, dependency_path)` once a routine is done (lines 316-319 and 398-401). The type at lines 150 and 296 becomes `(&mut HashSet<(PathBuf, String)>, &mut Vec<Routine>)`, or a small struct holding both.
- At line 329, build the key from the symbol's resolved module: `dependency_path` for a local symbol, or `routine_dependency_path` from line 336 for an external one. That means the check moves after line 336 in the external branch.
- Line 170 (`routine_cache.get(&symbol.hashable()).unwrap().0.group`) can become `r.group` (line 156): mangling doesn't change the group.
- Line 210 becomes `added_routines.extend(linked)`.
- Add the three files above as a `tests/` regression test that must compile, alongside `only_reachable_routines_are_linked`.

### 5.11 ⚪ Symbol lookup is written four times
**File:** `rtasm/src/linker.rs:151-196` (`parse_module`), `343-394` (`index_routine_deps`), `486-512` (`resolve_unparsed_entry` in `post_link_processing`), `540-569` (routine arguments in `post_link_processing`)

**Problem:** "Find the routine with this name in module X, otherwise the alias, otherwise an error" is implemented separately in each place, with different error codes (E0035, E0036, E0037, E0040, E0043) and slightly different alias handling. Two of the four copy whole lists just to search them: lines 343-344 and 540-541 clone `routines` and `defined_aliases`. Line 160 clones the dependency's routines to satisfy the borrow checker.

**Potential fixes:** Add one lookup, for example on `Tasm`:

```rust
pub enum Symbol<'a> { Routine(&'a Routine), Alias(&'a String) }

impl Tasm {
    pub fn find_symbol(&self, ident: &str) -> Option<Symbol<'_>> {
        self.routines.iter().find(|r| r.ident == ident).map(Symbol::Routine)
            .or_else(|| self.defined_aliases.get(ident).map(Symbol::Alias))
    }
}
```

Each call site then matches on `Symbol`. Where the result is passed to a `&mut self` method (`index_routine_deps`), clone only the one routine that was found, not the whole list. This makes 5.7 (imported aliases) a fix in one place.

### 5.12 ⚪ `parse_module` scans the references twice and keeps the scans in step with an index
**File:** `rtasm/src/linker.rs:66-90, 94, 198-207, 631-649` (`scan_referenced_symbols_mut`)

**Problem:**
- `parse_module` first collects every referenced symbol immutably (`all_ext_symbols`, line 66). It then collects mutable references to the external argument symbols (`ext_symbols`, line 84), and copies the routines (`module_routines_clone`, line 81) so it can search them while `ext_symbols` borrows the module.
- `mut_symbols_array_idx` (lines 94, 203-206) assumes that the non-flag entries of the first list line up one-to-one with the second. That only holds because both scans happen to skip local arguments in the same order. A change to either scan breaks the pairing silently.

**Potential fixes:**
- Resolve first, then assign. Walk `all_ext_symbols` and store each result in a `HashMap<SymbolPathIdentifier, SymbolValue>` (or the `(PathBuf, String)` key from 5.10).
- Then do one `iter_mut` pass over `module.routines`, setting `assigned_value` on every external `RoutineRef` from the map.
- This removes `scan_referenced_symbols_mut`, `mut_symbols_array_idx` and `module_routines_clone`, since the local-flag branch at line 102 can search `module.routines` directly once nothing borrows it mutably.

### 5.13 ⚪ `scan_referenced_symbols` duplicates its branch, and dead lines remain
**File:** `rtasm/src/linker.rs:72, 91, 652-701`

**Problem:** The two branches of `if ignore_local_symbols_in_args` (lines 660-678) differ only in the match guard. The flag scan (lines 681-697) builds a `Vec` per instruction and then flattens it. Lines 72 and 91 are commented-out `retain` calls.

**Potential fixes:** Use one filter, `TasmValue::RoutineRef(r) if r.is_external() || !ignore_local_symbols_in_args`, and push directly into `symbols` with `extend` over iterators. Delete lines 72 and 91.

### 5.14 ⚪ `post_link_processing` takes `&mut self` but never changes the linker
**File:** `rtasm/src/linker.rs:406-410, 537-541`

**Problem:** It only reads `module_cache` and `dependency_map`. `&mut self` stops it from holding references into the cache while also using closures that capture `self`, which is part of why lines 540-541 clone `routines` and `defined_aliases`. `module_path: PathBuf` is taken by value but only used for error messages.

**Potential fixes:** Take `&self` and `module_path: &Path`, and drop the clones at lines 540-541, borrowing `dep_module` directly. If nothing is needed from the linker after linking, `fn finish(self, module: &mut Tasm)` would also say that linking is over.

### 5.16 🟠 `index_routine_deps` skips the circular-import check
**File:** `rtasm/src/linker.rs:338-342, 264-286`

**Problem:** `cache_module` reports E0045 when the module it is asked for is still being parsed (`is_done == false`). `index_routine_deps` only calls `cache_module` when the module isn't in the cache at all (line 338). So when a routine reaches a module that is still being parsed, there's no error. Line 342 then reads the half-finished entry inserted at line 61, whose external references aren't resolved yet. Not verified with a program. It may be relied on for modules that reference each other's routines, in which case it needs a comment instead.

**Potential fixes:** Decide whether mutual references between modules are allowed.
- If not, call `cache_module` unconditionally at line 338, since it already returns early for finished modules.
- If they are, document it here, and make sure routines read from an in-progress module are resolved later (see 5.17).

### 5.17 🟡 Arguments of linked routines are resolved in two places
**File:** `rtasm/src/linker.rs:138-139, 198-207, 529-570`

**Problem:**
- External arguments of the module being parsed are resolved in `parse_module` (lines 198-207), using that module's own imports.
- Routines copied in from dependencies keep their unresolved references. These are resolved later, in `post_link_processing` (lines 529-570), through `dependency_map`. That map is a single map from module name to path for the whole program (filled at line 138), so it has the 5.3 problem: two modules that import different files with the same stem resolve to whichever was inserted last.
- The comment at line 530 ("this only happens for **ONLY** external symbols in specific routines") describes this second path, but it is the normal path for every library routine with an external reference.

**Potential fixes:** Resolve the module of every external symbol once, while linking, when the importing module's `imports` are known: in `index_routine_deps`, `routine_dependency_path` at line 336 is exactly this. Store it on the symbol (for example a `module_path: Option<PathBuf>` on `SymbolPath`, or by setting `assigned_value` in the mangled copy). `post_link_processing` then looks modules up by path in `module_cache`, and `dependency_map` can be removed. This fixes the linker half of 5.3.

---

## 6. Compiler: errors and diagnostics

All issues in this section are fixed.

<!-- ### 6.2 🟠 Errors on the first line of a file lose their location (verified)
**File:** `rtasm/src/core/error.rs:223-245`

**Problem:** `line == 0` means "no line", but line numbers are 0-based, so an error on line 1 prints without file position or routine.

**Potential fixes:** Make `line: Option<usize>`. -->

<!-- ### 6.3 🟠 Unhelpful messages
**Files:** `rtasm/src/lexer.rs:341, 466, 664`, `rtasm/src/core/error.rs`

**Problem:**
- `Bad token.` (E0029) doesn't show the token or explain what was expected.
- E0024 doesn't name the bad argument, and is pushed *in addition to* the specific error.
- E0027/E0032 print Rust `Debug` type names (`[Item, Number]`, `Float`).

**Potential fixes:** Include the offending text and a hint, and use TASM type names (`<item>`, `<number>`). -->

### 6.4 🟡 Error codes reused for different situations, or missing docs
**Files:** `rtasm/src/lexer.rs:144, 159, 210`, `rtasm/src/linker.rs:211, 418, 701`, `rtasm/src/instr/fns.rs:916, 958`, `rtasm/src/core/error.rs`

**Problem:**
- E0043 is used for "flag references a missing routine", "unable to resolve module path" and "unable to find routine".
- E0034 is used for "import outside `_init`" and "argument is not a module path" (whose message wrongly says "must only have one argument").
- E0027 and E0042 are the same error.
- E0016 and E0022 are both "trailing comma".
- E0036 and E0037 have the same title.
- E0048 (bad hitbox pair) is emitted but missing from `ERROR_DOCS`, so `tasmc -e 48` prints nothing useful.
- E0014 is documented but never emitted.
- Placeholder codes E0005, E0007–E0010 and E0018 are not marked deprecated.

**Potential fixes:** One code per situation. Generate `ERROR_DOCS` from an enum so that every emitted code is documented.

<!-- ### 6.6 🟡 Verbose and normal logging are tangled
**Files:** `rtasm/src/lexer.rs:874-878`, `rtasm/src/linker.rs:144, 163, 364, 455`

**Problem:** `log!(silent, ...)` is called with `silent = verbose && !no_log`, so the variable name says the opposite of what it means. Some debug prints (`called cache module with symbol ...`) are user-facing in verbose mode. With `--no-log`, a failed compile prints nothing and still exits 0.

**Potential fixes:** Rename the variable to `verbose`, use a logging crate (`log`/`env_logger`), and always print errors to stderr. -->

### 6.7 🟡 Errors go to stdout
**Files:** `rtasm/src/core/mod.rs:305-310`, `rtasm/src/main.rs`

**Problem:** All diagnostics use `println!`. Use `eprintln!` so that `tasmc -d file > out.tasm` and similar redirections stay clean.

### 6.8 🟠 Floats with more than 6 sigfigs are silently written
**Problem:** Floats with more than 6 sigfigs of precision are written to the level without any warning or error, which is a problem since GD will not save them correctly when saving the level - `1234567` is saved as `1.23456e6`.
  - A float will be saved correctly if it meets the condition: `format!("{num:.6}").parse::<f32>() == num` 

**Potential fixes:** Throw an error or warning when there is a float that will not be saved by GD corretly.

---

## 7. Compiler: CLI and export

### 7.3 🟡 Export options are mutually exclusive but not declared as such
**File:** `rtasm/src/main.rs` (`Args`)

**Problem:** `--clipboard` wins over `--wslive`, which wins over `--gmd`. Passing two of them silently ignores the others.

**Potential fixes:** Use a clap `ArgGroup` with `multiple(false)`, or a single `--output <savefile|gmd|clipboard|wslive>` option.

### 7.4 🟡 `--gmd` output name and location
**File:** `rtasm/src/main.rs:241-244, 300`

**Problem:** The level name defaults to the input path *as typed* (e.g. `../example_programs/x.tasm`). The `.gmd` file is then written as `<that>.gmd` relative to the current directory, and the level is named with the full relative path.

**Potential fixes:** Default the level name to the file stem, and add an `-o/--output` path.

**Partly fixed:** `--gmd` and `--gdlvl` now take an optional output path (`--gmd <out_path>`). The level name still defaults to the input path as typed. A file path loses its directory, see 7.8.
<!-- 
### 7.5 🟡 Platformer mode and GD version are hard-coded
**Files:** `rtasm/src/main.rs:275-280`, `rtasm/src/core/mod.rs:74`

**Problem:** Every level is forced into platformer mode, and the version is fixed to `GD22081`. Neither is configurable. -->

<!-- ### 7.8 🟠 `--gmd`/`--gdlvl` drop the directory of a file path (verified)
**File:** `rtasm/src/main.rs` (`export_path`)

**Problem:** For an output path that isn't an existing directory, `export_path` keeps only `path.file_name()`. `tasmc x.tasm --gmd out/x.gmd` writes `x.gmd` into the current directory instead of `out/`, and reports success (`Exported to x.gmd`). `--gdlvl` behaves the same (both call `export_path`; verified for both). The `--help` text says the level is exported "to OUT_PATH". A directory on its own (`--gmd out/`) works, because it takes the other branch.

**Potential fixes:** Return the path as given (`Some(path) => path.clone()`), and create missing parent directories or report them as an error. -->

---

## 8. Language design and syntax

### 8.1 🟡 `;` comments make object strings and some labels impossible
**File:** `rtasm/src/lexer.rs:858-863`

**Problem:** See 4.7. GD object strings are `;`-separated, so `RAW` can only take one object at a time.

### 8.2 🟡 Case sensitivity is inconsistent
**Files:** `rtasm/src/core/structs.rs:190-200`, `rtasm/src/lexer.rs`, `rtasm/src/core/flags.rs`

**Problem:**
- Case-insensitive: instruction names and item prefixes (`c5` = `C5`).
- Case-sensitive: built-ins (`POINTS`), flag names (lowercase only), flag values (`true`), aliases, and routine names.

**Potential fixes:** Pick a rule (e.g. "keywords are case-insensitive, user identifiers are case-sensitive") and apply it to built-ins and flag names too.

### 8.3 🟡 Remaps apply to every ID type, and the language doesn't help
**Files:** `stdlib/*`, `docs`

**Problem:** GD remaps are ID-type agnostic, so `remap: {1 = 3}` changes counter 1, timer 1 and group 1. Libraries pass arguments by remapping low IDs, which can hit routine groups (see 9.1). There is no warning when a remap key equals a group that the spawned routine uses.

**Potential fixes:** Have the compiler warn when a remap key collides with a group used inside the target routine, or its dependencies. Document the convention of reserving high argument IDs.

### 8.4 🟡 No real calling convention or return mechanism
**Files:** `stdlib/core.tasm`, `stdlib/math.tasm`

**Problem:** Calls are "spawn, then `wait n` and hope". The stdlib mixes conventions: `@0tick` unordered spawns, `wait 2` after memory calls, `return_signal` polling in `core::wait_until`, and branch targets passed by remap. Unordered (`ordered:false`) routines also rely on GD activating triggers in placement order, which the docs say isn't guaranteed.

**Potential fixes:** Define a convention for continuations (pass a "continue" group), and possibly add a compiler-supported `CALL routine, continuation` that wires it up.

### 8.5 🟡 `_init` instructions behave differently when imported
**Files:** `rtasm/src/linker.rs`, docs

**Problem:** Only `ALIAS`/`IMPORT` survive when a module is imported. `PERS`, `DISPLAY`, `EVENT` and `IOBLOCK` are silently dropped, with no warning.

**Potential fixes:** Warn when an imported module's `_init` contains instructions that will be ignored.

### 8.6 ⚪ Routine and label syntax limits
**File:** `rtasm/src/lexer.rs:597-654`

**Problem:** A label must be alone on its line. The `_init` routine can't be named in some places (E0033), but it can be referenced by name in remaps without an error.

---

## 9. Standard library and example programs

Every file in `stdlib/`, `example_programs/` and `programs/` was compiled and read. All stdlib files compile with `--no-entry-point`.

### 9.3 🟡 Programs that need `--group-offset` don't say so
**Files:** `example_programs/fib_in_memory.tasm`, `example_programs/list_search.tasm`

**Problem:** `mem_8bit` requires `--group-offset 128` (`mem_14bit` requires 8192), but these examples don't mention it, and the tests compile them without it.

**Potential fixes:** Add a comment to the examples. Better, have the compiler or library enforce it (e.g. a module-level `REQUIRE_OFFSET 128` directive, or automatically offset libraries that need it).

### 9.4 🟡 `list_search.tasm` logic oddities
**File:** `example_programs/list_search.tasm`

**Problem:** `C1` (list start) is set to 20 while the data starts at `C30`. `add C5, C1, C2` computes the end address and is immediately overwritten by `mov C5, 50`. The `found` routine needs `kill` twice (see 1.1).
<!-- ### 9.10 🟠 `math::sign` reads the result of an unordered spawn on the next tick
**File:** `stdlib/math.tasm:31-37`

**Problem:** `spawn compare::greater | ordered:false` is immediately followed by `mov c4, c3`. The spawn has a ~1-tick delay, so `greater` and the `mov` probably run on the same tick, which is a race. `stdlib_modulo.tasm` and `fib_in_memory.tasm` wait after similar calls. Plausible from reading the code; not verified in GD.

**Potential fixes:** Add a wait after each spawn, or restructure as a continuation. -->

### 9.11 🟡 Stdlib documentation mismatches
**Files:** `stdlib/math.tasm`, `stdlib/compare.tasm`, `stdlib/bits.tasm`, `stdlib/vec.tasm`, `stdlib/debug.tasm`

**Problem:**
- `math.tasm`: the `@param g3/g4` lines contradict the code (see 9.1). "TODO: implement these in branchless" sits above `sign`, which is documented as branchless.
- `compare.tasm`: the TODO list is stale. `less_eq` overwrites `C4` without documenting it. `greater`/`less` rely on bug 4.1.
- `bits.tasm`: the operations are only correct for 0/1 inputs, but are documented as bitwise (`c1 & c2`). `nor`/`xnor` have no doc comment.
- `vec.tasm`:
  - It says C4 returns `-2147483648` on an invalid index, but the failure path never writes C4.
  - The `__check_bounds` comment says "C1: length, C2: index", but the remap passes length/index through C9992/C9993 → C2/C3.
  - It uses unaliased IDs 9991–9994.
  - It calls the other module's internal `debug::__fail`.
  - It imports `mem_8bit` without noting the group-offset requirement.
  - Typo "maintainance".
- `debug.tasm`: typo "if tre", and the `rawtrg` payloads are unaliased magic numbers.
- Doc styles differ between files (`@param`/`@returns` vs "returns (c3):" vs prose).
- Typo "offest" in `mem_8bit.tasm:8` and `mem_14bit.tasm:8`. The usage comment in `mem_14bit.tasm:22,25` shows `ordered: false` (with a space), which the parser rejects if copied.

**Potential fixes:** Agree on one doc-comment format (e.g. `@param`, `@returns`, `@clobbers`, `@ticks`, `@requires-offset`) and apply it.

### 9.12 🟡 Programs in `programs/` don't compile
**Files:** `programs/bubble_sort.tasm`, `programs/reverse.tasm`, `programs/nuclear_reactor.tasm` (134 errors)

**Problem:** They use the removed `LMALLOC`/`LFMALLOC`/`INITMEM`/`LM*`/`MEMSIZE` instructions. README calls `programs/` "valid TASM". `nuclear_reactor.tasm` also has stale comments (they refer to T16–T18 and C4/C8/C10, while the code uses T2016–T2018 and C2004–C2011), a truncated comment at line 259, leftover `BREAKPOINT`s, and same-tick races at lines 90-91 and 483-493. `bubble_sort.tasm` has a comment array that doesn't match its data and leftover debug code (`test_routine`). `overflow.tasm` and `sleep_test.tasm` have no header comments. `sine.tasm` has typos ("jsut", "accurarcy").

**Potential fixes:** Port them to `mem_8bit`, or move them to `old/`.

<!-- ### 9.13 ⚪ Example program comments and minor logic
**Files:** `example_programs/*.tasm`

**Problem:**
- `is_c1_prime.tasm`: the comment "compute c4 = c1 % c3" is wrong (it computes `c3 * floor(c1 / c3)`), every even number including 2 is reported as not prime, and it mixes the `check_factor` alias with raw `c3`.
- `project_euler_1.tasm`: the comment says "while c1 < 1000", but the code compares with 999. The result is still correct.
- `project_euler_2.tasm`: the routine name `add` shadows the instruction name visually. The even-sum check runs before the bound check, so it is only correct because the first term above the bound is odd.
- `proc_control.tasm`: the header describes a spawner loop that doesn't exist (instances come from repeatedly touching `start`). The label is "cont.".
- `rng.tasm`: `8388608` and the output range and precision are unexplained.
- `incrementer.tasm` and `shapes.tasm` have no header notes (`shapes` is a library and needs `--no-entry-point` to compile on its own). -->

---

## 10. Tests

### 10.2 🟡 Tests only check whether compilation succeeds or fails
**File:** `rtasm/src/tests.rs`

**Problem:** No test inspects the generated objects: group IDs, flags, modifier direction, positions. Bugs 1.1, 1.2, 1.3 and 4.1 all pass the current suite.

**Potential fixes:** Add snapshot tests of the linker output (`-l`) and of serialized objects for small programs. Add property tests such as "all groups are unique" and "every spawn target exists".

---

## 11. Documentation

All issues have been fixed in this section
---

## 12. Install scripts, CI and tooling

### 12.2 🟡 Linux install location
**Files:** `install/linux.sh`, `install/developer-setup.sh`, `rtasm/src/lexer.rs` (`stdlib_dir`)

**Problem:** Linux installs into `~/.local/bin/tasm/` (a directory inside `bin`). `~/.local/share/tasm`, with `tasmc`/`tasm-lsp` symlinks in `~/.local/bin`, is conventional. Moving it means changing `stdlib_dir()` (2.16), the LSP/extension defaults and both Linux scripts together. Releases up to then look for the stdlib in the old place, so installing an older version into the new location would break `IMPORTSTD` unless the installer keeps a link at the old path.

### 12.3 🟠 CI gaps
**Files:** `.github/workflows/pr.yml`, `.github/workflows/release.yml`

**Problem:**
- `pr.yml` only runs for `master`, but development happens on `dev`. There is no `cargo fmt --check` or `clippy` (CONTRIBUTING requires `cargo fmt`), and no caching.
- `release.yml`:
  - It has a leftover debug step (`pwd; ls -R`).
  - It builds `windows-gnu` on Ubuntu without configuring the MinGW linker (`CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`), so that build will likely fail (not verified).
  - It uses `softprops/action-gh-release@v1` (deprecated) and the unpinned `dtolnay/rust-toolchain@master`.
  - There is no test gate before publishing.
  - glibc builds are made on `ubuntu-latest`, which ties them to a new glibc.
  - The musl build includes `cli-clipboard`, which may not link (not verified).

