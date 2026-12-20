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
- 4.7. `RAW` and `RAWTRG` can accept multiple objects in an object string
- 4.10. `TSPAWN` argset aligned with group beginning convention
- 5.1. Level labels show `module::name` instead of absolute file paths
- 5.2. Only routines reachable from the program are linked, and linked routines are named after the module that defines them
- 5.4. All errors are TasmErrors that are emitted from the compiler
- 5.7. An imported alias whose value is a routine of its module resolves to that r  outine; an imported alias of another module's routine is an error (E0050)
- 5.8. The MSRV is 1.91.1, which `PathBuf::add_extension` needs
- 5.9. Paths in output no longer show the Windows `\\?\` prefix or Debug escaping
- 5.10. Local routines with the same name in different modules no longer collide while linking (routines are keyed by defining module)
- 5.11. Symbol lookup is done in one place (`find_symbol`)
- 5.13. `scan_referenced_symbols` has one filter and no dead lines
- 5.14. `post_link_processing` takes `&self` and `&Path`
- 6.1. `tasmc` exits with a non-zero status on errors
- 6.2. Errors on the first line of a file keep their location (`line` is an `Option`)
- 6.3. Error messages are more helpful
- 6.4. Error codes are not reused for different situations
- 6.5. Fixed inaccurate error docs
- 6.6. The linker's logging flag is named `verbose`
- 6.7. Errors go to stderr
- 6.8. Warning for floats with too much precision
- 7.1. A missing savefile is reported as an error
- 7.2. `--clipboard` no longer panics
- 7.3. Some export options are mutually exclusive
- 7.4. Default export path is better
- 7.5. Levels use the latest GD version instead of a hard-coded one
- 7.6. The WSLive payload is valid JSON
- 7.7. The `-e` flag is no longer misused
- 7.8. `--gmd`/`--gdlvl` write to the given file path, keeping its directory
- 8.1. `RAW` and `RAWTRG` can accept multiple objects in an object string
- 9.1. `math::modulo_fork` no longer remaps its own inputs
- 9.2. `consts::NEG_INT_LIMIT` is -2147483648
- 9.3. Programs that need `--group-offset` are documented with it 
- 9.4. Fixed logic in example_programs/list_search.tasm
- 9.5. The legacy examples that used the removed `LM*` memory instructions are removed
- 9.6. Stdlib naming follows CONTRIBUTING.md
- 9.7. stdlib/compare.tasm is finished
- 9.8. `mem_14bit` is replaced by `mem_13bit`, which documents its real range (1–8,192)
- 9.9. The off-by-one `slow_shift_left`/`slow_shift_right` are replaced by `fast_shift_*`/`raw_shift_*`
- 9.10. `math::sign` spawns its compares with `delay:0`, so it reads their results on the same tick
- 9.11. Fixed stdlib docs
- 9.12. The `programs/` directory, which no longer compiled, is removed
- 9.13. Example program comments and headers are fixed
- 10.1. `tests/all_instructions.tasm` no longer uses removed instructions
- 10.3. All files in directories `stdlib` and `example_programs` are tested
- 10.4. Stale test infrastructure is removed
- 11.1. There is one reference page
- 11.3. The README links to the book instead of a tutorial built on removed instructions
- 11.4. The Retype config has the real site URL
- 12.1. Installers validate input and download before removing the existing install
- 12.2. Installers work non-interactively (`-Toolchain`/`--toolchain`, `-Force`/`--yes`), accept versions without `v`, use private temp dirs, and edit PATH safely (Windows keeps `%VAR%` entries; Linux uses marked lines, supports fish and `set -euo pipefail`); `linux.sh` is executable
- 12.2. Linux installs into `~/.local/share/tasm` (or `$XDG_DATA_HOME/tasm`) with `tasmc`/`tasm-lsp` links in `~/.local/bin`, and migrates `~/.local/bin/tasm`. `tasmc` and `tasm-lsp` look for `stdlib/` next to the executable first, and `--stdlib` is no longer ignored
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

### 4.8 🟡 `EVENT` silently truncates and defaults its flags
**File:** `rtasm/src/instr/fns.rs:1096-1128`

**Problem:**
- `extra1` is cast with `as i16` (no range check).
- An invalid `extra2` becomes the default via `unwrap_or_default()` with no error.
- Only one event per trigger is supported, although GD event triggers accept several.

<!-- ### 4.9 ⚪ Misleading internal names
**File:** `rtasm/src/instr/mod.rs:477-497`, `rtasm/src/instr/fns.rs`

**Problem:**
- `LowerCompOp::le` means **less than** and `leq` means less-or-equal (likewise `ge`/`geq`). `le` conventionally means `<=`.
- `KILL` maps to `stop`, and `TOGGLEON`/`TOGGLEOFF` map to `ton`/`toff`.
- `GROUP_SPAWN_DELAY` (0.0044 s) is documented as "length of 1 game tick", but a tick is 1/240 ≈ 0.004167 s.
- `placeholder_panic_fn` doesn't panic (it returns an error with code `-1`, which prints as `[E-001]`). 

wontfix -->

---

## 5. Compiler: linker and modules

### 5.3 🟠 Module identity is the file stem, and it is global
**Files:** `rtasm/src/linker.rs:136-137, 650-688`

**Problem:**
- `import a/utils` and `import b/utils` can't both be used: `resolve_dependency_path` picks the first stem match.
- `dependency_map` is keyed by stem across *all* modules. If two different modules each import a different `utils.tasm`, remap resolution in `post_link_processing` can use the wrong one.
- There is no `import ... as name`.

**Potential fixes:** Key dependencies by `(importing module, stem)` or by canonical path, add `IMPORT path AS name`, and error on ambiguous stems.

<!-- ### 5.4 🟠 Linker errors stop at the first error and use ad-hoc formats
**Files:** `rtasm/src/linker.rs` (many `anyhow!` returns), `rtasm/src/main.rs:199-230`

**Problem:**
- Linking stops at the first error in `parse_module` (`?`).
- Errors are formatted strings with hand-written `[E00NN]`, no line numbers or routine names, in three different styles.

**Potential fixes:** Return `Vec<TasmError>` from the linker, and include the file, line and routine of the referencing instruction. -->

### 5.5 🟠 Errors in imported modules can be reported against the wrong file
**File:** `rtasm/src/linker.rs:508`

**Problem:** `find_handler_for_instr(&instr, &module.fname, ...)` uses the *main* module's file name for instructions that came from a library, together with the library's line number.

**Potential fixes:** Store the source file on each `Routine` (or `Instruction`).

### 5.6 🟠 Duplicate removal relies on unique group numbers
**File:** `rtasm/src/linker.rs:364-365`

**Problem:** Routines are deduplicated with `dedup_by(|a, b| a.group == b.group)`. This silently drops a routine if two distinct routines ever share a group (see 1.2).

**Potential fixes:** Deduplicate by mangled identity, and assert that groups are unique.

### 5.12 ⚪ `parse_module` scans the references twice and keeps the scans in step with an index
**File:** `rtasm/src/linker.rs:69-89, 93, 170-176, 589-607` (`scan_referenced_symbols_mut`)

**Problem:**
- `parse_module` first collects every referenced symbol immutably (`all_ext_symbols`, line 69). It then collects mutable references to the external argument symbols (`ext_symbols`, line 85), and copies the routines (`module_routines_clone`, line 82) so it can search them while `ext_symbols` borrows the module.
- `mut_symbols_array_idx` (lines 93, 170-175) assumes that the non-flag entries of the first list line up one-to-one with the second. That only holds because both scans happen to skip local arguments in the same order. A change to either scan breaks the pairing silently.

**Potential fixes:**
- Resolve first, then assign. Walk `all_ext_symbols` and store each result in a `HashMap<RoutineKey, SymbolValue>`, keyed by the module the symbol resolves to.
- Then do one `iter_mut` pass over `module.routines`, setting `assigned_value` on every external `RoutineRef` from the map.
- This removes `scan_referenced_symbols_mut`, `mut_symbols_array_idx` and `module_routines_clone`, since the local-flag branch at line 98 can search `module.routines` directly once nothing borrows it mutably.

<!-- ### 5.16 ⚪ `index_routine_deps` skips the circular-import check
**File:** `rtasm/src/linker.rs:305-309, 226-260`

**Problem:** `cache_module` reports E0045 when the module it is asked for is still being parsed (`is_done == false`). `index_routine_deps` only calls `cache_module` when the module isn't in the cache at all (line 305). So when a routine reaches a module that is still being parsed, there's no error. Line 309 then reads the half-finished entry inserted at lines 64-65, whose external references aren't resolved yet. Not verified with a program. It may be relied on for modules that reference each other's routines, in which case it needs a comment instead.

**Potential fixes:** Decide whether mutual references between modules are allowed.
- If not, call `cache_module` unconditionally at line 305, since it already returns early for finished modules.
- If they are, document it here, and make sure routines read from an in-progress module are resolved later (see 5.17). wontfix -->

### 5.17 🟡 Arguments of linked routines are resolved in two places
**File:** `rtasm/src/linker.rs:136-137, 170-176, 395-503`

**Problem:**
- External arguments of the module being parsed are resolved in `parse_module` (lines 170-176), using that module's own imports.
- Routines copied in from dependencies keep their unresolved references. These are resolved later, in `post_link_processing` (flags at line 407, arguments at lines 466-503), through `dependency_map`. That map is a single map from module name to path for the whole program (filled at line 136), so it has the 5.3 problem: two modules that import different files with the same stem resolve to whichever was inserted last.
- The comment at line 472 ("this only happens for **ONLY** external symbols in specific routines") describes this second path, but it is the normal path for every library routine with an external reference.

**Potential fixes:** Resolve the module of every external symbol once, while linking, when the importing module's `imports` are known: in `index_routine_deps`, `routine_dependency_path` at lines 296-297 is exactly this. Store it on the symbol (for example a `module_path: Option<PathBuf>` on `SymbolPath`, or by setting `assigned_value` in the mangled copy). `post_link_processing` then looks modules up by path in `module_cache`, and `dependency_map` can be removed. This fixes the linker half of 5.3.

---

## 6. Compiler: errors and diagnostics

All issues in this section are fixed.

<!-- ### 6.4 🟡 Error codes reused for different situations, or missing docs
**Files:** `rtasm/src/lexer.rs:372, 568`, `rtasm/src/linker.rs:337, 850`, `rtasm/src/instr/fns.rs:1017, 1060`, `rtasm/src/core/structs.rs:143`, `rtasm/src/core/mod.rs:273`, `rtasm/src/core/error.rs:132, 157, 176, 211, 216, 243, 270`

**Problem:**
- E0027 and E0042 are the same error.
- E0016 and E0022 are both "trailing comma".
- E0036 and E0037 have the same title.

**Potential fixes:** One code per situation. Generate `ERROR_DOCS` from an enum so that every emitted code is documented. 

Some of these are still "valid", but I will not fix those cases since error codes help me figure out where in the code a specific error was emitted. -->

---

## 7. Compiler: CLI and export

All problems in this section are fixed

---

## 8. Language design and syntax

All issues in this section are fixed.

<!-- ### 8.3 🟡 Remaps apply to every ID type, and the language doesn't help
**Files:** `stdlib/*`, `docs`

**Problem:** GD remaps are ID-type agnostic, so `remap: {1 = 3}` changes counter 1, timer 1 and group 1. Libraries pass arguments by remapping low IDs, which can hit routine groups (see 9.1). There is no warning when a remap key equals a group that the spawned routine uses.

**Potential fixes:** Have the compiler warn when a remap key collides with a group used inside the target routine, or its dependencies. Document the convention of reserving high argument IDs. 

wontfix -->

<!-- ### 8.5 🟡 `_init` instructions behave differently when imported
**Files:** `rtasm/src/linker.rs`, docs

**Problem:** Only `ALIAS`/`IMPORT` survive when a module is imported. `PERS`, `DISPLAY`, `EVENT` and `IOBLOCK` are silently dropped, with no warning.

**Potential fixes:** Warn when an imported module's `_init` contains instructions that will be ignored. 

wontfix -->

---

## 9. Standard library and example programs

All issues in this section are fixed.

---

## 10. Tests

### 10.2 🟡 Tests only check whether compilation succeeds or fails
**File:** `rtasm/src/tests.rs`

**Problem:** No test inspects the generated objects: group IDs, flags, modifier direction, positions.

**Potential fixes:** Add snapshot tests of the linker output (`-l`) and of serialized objects for small programs. Add property tests such as "all groups are unique" and "every spawn target exists".

---

## 11. Documentation

All issues in this section are fixed.

---

## 12. Install scripts, CI and tooling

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
