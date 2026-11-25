# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is
TASM ("Trigger Assembly") is an assembly-like language that compiles to Geometry Dash trigger objects. The compiler `tasmc` lives in `rtasm/` (Rust, edition 2024, uses the `gdlib` crate for level/object encoding). Everything else in the repo is TASM source, docs, or tooling around it.

## Commands
All cargo commands run from `rtasm/` (tests use paths like `../tests/x.tasm`, so they must run from there).

```bash
cargo build --release                 # -> target/release/tasmc[.exe]
cargo test                            # what CI runs (.github/workflows/pr.yml)
cargo test example_rng                # single test; names come from the tasm_test! macro (see below)
cargo fmt                             # required by CONTRIBUTING.md
cargo run -- ../example_programs/collatz.tasm --no-export     # compile-check a program
cargo run -- <file> --no-export -l    # print linker output (routines, groups, resolved args/flags)
cargo run -- -e 27                    # print docs for error E0027
```

The savefile is not to be touched unless explicitly asked by the user. Pass `--no-export` or `--gmd`/`--gdlvl` to the compiler to prevent writing to the user's savefile.

Useful `tasmc` flags when verifying behaviour: `--no-export` (don't touch the GD savefile), `--no-entry-point` (libraries/stdlib), `-l/--linker-output`, `-D/--dependencies`, `-r/--release`, `--group-offset N`, `-d/--decompile <gmd>` (experimental). Without `--no-export`/`--gmd`/`--clipboard`, compiling writes a new level into the local GD savefile.

## Tests
`rtasm/src/tests.rs` is driven by the `tasm_test!` macro, one line per `.tasm` file:
- `tasm_test!("x", true)` → `compile_success_x`, file `tests/x.tasm` must compile.
- `tasm_test!("x", false)` → `fileparse_fail_x`, must fail in lexing/linking.
- `tasm_test!("x", false, compile)` → `translate_fail_x`, must lex but fail when placing objects.
- `tasm_test!("x", example)` → `example_x`, file in `example_programs/`.
- `tasm_test!("x", stdlib)` → `stdlib_x`, file in `stdlib/` (no entry point).
- `tasm_test!("x", compdef)` → `compdef_x`, file `tests/compdef_x.tasm`.

To add a test, add the `.tasm` file and one macro line. `tests/` intentionally contains invalid programs; don't treat them as examples of good TASM. Tests only check that compilation succeeds/fails, not in-game behaviour.

## Compiler architecture (`rtasm/src`)
`rtasm` is both a library (`lib.rs`: `core`, `instr`, `lexer`, shared with `tasm-lsp`) and the `tasmc` binary (`main.rs`, `linker.rs`, `decomp.rs`). Items the binary or the LSP use must be `pub`, not `pub(crate)`.

Pipeline: `main.rs::parse_main` → `linker::parse_module` (recursive) → `linker::post_link_processing` → `Tasm::handle_routines_inner` (`core/mod.rs`) → export (savefile / `.gmd` / clipboard / WSLive).

- **`lexer.rs`** (`impl Tasm`): per-file parsing. Order matters: imports and aliases are pulled from `_init` first (`get_imports_from_init`, `get_aliases_from_init`), then routines are indexed (`index_routines`, assigning group IDs), then each instruction line is parsed (`parse_instr_line`): split args on `,`, flags after a single `|`, comments on `;`. Also holds `stdlib_dir()` for `IMPORTSTD`.
- **`core/structs.rs`**: `Tasm`, `Routine`, `TasmValue` and argument-type matching (`fits_arg_signature`). `TasmValue` parsing order decides how ambiguous tokens are read: `\`-escape → `module::sym` → built-in aliases (`POINTS`, `COLL_P1`, ...) → `bN` → `C/T/G` literals → number → `0x` hex → routine name or string.
- **`core/flags.rs`**: `get_flag_type` is the registry of valid flag names → value type. A flag read by a handler but missing here fails with E0031.
- **`instr/mod.rs`**: `INSTR_SPEC`, a `phf` map from instruction name → (init-only?, list of argsets → handler fn, `InstrType`). Overloads are selected by argument types. **`instr/fns.rs`**: the handlers, which build gdlib trigger objects and report extra groups used.
- **`linker.rs`**: module system. Module id = file stem; symbols are mangled as `<canonical path>::<ident>`; a module cache (keyed by canonical path) handles diamond imports, circular imports give E0045. Dict flags (`remap`) referencing `module::sym` are resolved in `post_link_processing` after aliases are known.
- **`core/mod.rs`**: object placement. Each routine is a row (y from its group), instructions laid out left→right from x=105 with spacing 1 (release) or 30 (debug); `_init` triggers go at negative x without a group; `DISPLAY`/`IOBLOCK` structures and the auto `start` IOBlock are placed here. Auxiliary groups for compares are allocated from `curr_group` after routine groups. Group limit check (E0001) lives here.
- **`core/error.rs`**: `TasmError` plus `ERROR_DOCS` (the text printed by `-e`); error codes are `E00NN` and are referenced from the docs, so keep them stable.

## Other directories
- `stdlib/`: TASM standard library (`mem_8bit`, `mem_14bit`, `math`, `bits`, `compare`, `core`, `consts`, `debug`, `vec`). Conventions per CONTRIBUTING.md: thoroughly documented, no magic IDs (alias them), no `PERS`/`DISPLAY`/`IOBLOCK`, no deprecated instructions, internal routines prefixed (`__name` or `_std_{file}_`), **no AI-generated code** in stdlib contributions. Remaps apply to every ID type (groups, counters, timers), which is why stdlib routines pass arguments through high IDs; `mem_8bit` needs callers compiled with `--group-offset 128` (`mem_14bit`: 8192).
- `example_programs/`, `programs/`: valid sample programs. `fetch.tasm`, `pointer_test*.tasm` use the removed `LM*` memory instructions and no longer compile (their tests are commented out).
- `docs/`: Retype site (`retype.yml`). `index.md` is the language reference; `docs/book/` is a tutorial that uses `example_programs/`. Docs claims should be checked against the compiler source and a compile, not against older docs.
- `install/`: `windows.ps1` / `linux.sh` installers (`install <version>` / `remove`), installing to `%APPDATA%\tasm` / `~/.local/bin/tasm`.
- `tasm-lsp/`: language server (Rust, `lsp-server`), depends on `rtasm` as a path dependency. Diagnostics run the compiler's lexer (`world::lex`) and then mirror the linker/handler checks in `diagnostics.rs`; completion/hover/go-to-definition (`definition.rs`) use a tolerant index (`index.rs`), which also collects routine doc comments (`@param`, `@returns`, `@0tick`, `@no0tick`; rendered in `hover.rs::routine_markdown`). Which flags each instruction reads is listed in `spec.rs::flags_for` and must be kept in sync with `instr/fns.rs`. `cargo test` there checks the flag table against `get_flag_type`.
- `vscode-ext/`: VS Code extension: grammar, snippets and a JS client (`client/extension.js`, needs `npm install`) that starts `tasm-lsp` and adds the compile commands and the `_start` CodeLens, which run `tasmc` in the file's directory. `tasm-core/` only contains build output.
- `old/`: deprecated Python compiler (pytasm) and interpreter. Not maintained; don't use for modern TASM.

## Conventions
- PR titles: `[TASMC] ...` for compiler changes, `[STDLIB] ...` for stdlib changes. Keep PRs small.
- Releases are built by `.github/workflows/release.yml` for `x86_64-pc-windows-{msvc,gnu}` and `x86_64-unknown-linux-{gnu,musl}`.
- When changing the version, update `rtasm/Cargo.toml` and the `<!-- Version number -->` markers in the docs.
