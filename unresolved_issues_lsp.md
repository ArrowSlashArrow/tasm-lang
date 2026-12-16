# Unresolved issues: language server

An audit of the TASM language server (`tasm-lsp/src`), which `unresolved_issues.md` left out as experimental. It covers the server and its interaction with the compiler, the VS Code client and CI.

The audit reflects commit `d2a4657` as of 2026-12-11. `tasm-lsp/src` has no uncommitted changes. The working tree's `rtasm` doesn't build at the moment (the `TasmError.line` change is in progress), so the probes ran against a build of `d2a4657`. Items marked **(verified)** were reproduced by sending LSP messages to that build over stdio. The rest come from reading the code.

Severity: 🔴 wrong output or crash · 🟠 confusing or silently wrong behaviour · 🟡 design/consistency · ⚪ cosmetic/cleanup.

## Contents
1. [Crashes and robustness](#1-crashes-and-robustness)
2. [Diagnostics](#2-diagnostics)
3. [Hover, completion and go to definition](#3-hover-completion-and-go-to-definition)
4. [Code, docs and tooling](#4-code-docs-and-tooling)

---

## 1. Crashes and robustness

### 1.1 🔴 Flag completion and hover crash the server on unknown mnemonics (verified)
**Files:** `tasm-lsp/src/completion.rs:525-527`, `tasm-lsp/src/hover.rs:429-437`

**Problem:** `complete_flags` and the flag branch of `hover` call `INSTR_SPEC.get(mnemonic).unwrap()`. `INSTR_SPEC` doesn't contain the pseudo-instructions (`ALIAS`, `IMPORT`, `IMPORTSTD`), unknown mnemonics, or a half-typed one. `|` is a completion trigger character, so typing `    foo |` or `    alias x, 1 |` is enough to make the server panic. Hovering a word after the `|` on such a line does the same. The panic hook logs the panic, but nothing catches it, so the process exits (see 1.2). Probe output:

```
tasm-lsp: caught panic: panicked at src\completion.rs:527:10:
called `Option::unwrap()` on a `None` value
tasm-lsp: caught panic: panicked at src\hover.rs:103:10:
called `Option::unwrap()` on a `None` value
```

VS Code restarts a crashed server a few times, then stops ("The server crashed 5 times in the last 3 minutes"). After that, diagnostics stay stale until the window is reloaded.

**Potential fixes:** Use `instr_info(&mnemonic).map(|i| i.flags).unwrap_or(&[])`, which already handles pseudo-instructions and unknown names. Add tests that complete and hover in the flag region of `alias`, `import` and an unknown mnemonic.

### 1.2 🟠 Request handlers aren't isolated from panics
**File:** `tasm-lsp/src/main.rs:94-113`

**Problem:** Only `world::lex`, `index::safe_to_value` and the instruction handlers in `check_instruction` run inside `catch_unwind`. A panic anywhere else in completion, hover, definition or `publish_all` takes the whole server down instead of failing one request. 1.1 is one such case. Any future indexing or slicing bug would be another.

**Potential fixes:** Wrap `handle_request` in `catch_unwind` and answer with `ErrorCode::InternalError`. Wrap the per-document `diagnostics::diagnostics` call in `publish_all` the same way, so one bad document doesn't stop diagnostics for the others.

---

## 2. Diagnostics

### 2.1 🟠 Every open document is re-checked on every keystroke
**Files:** `tasm-lsp/src/main.rs:104-107, 209-230`, `tasm-lsp/src/world.rs:341-363`

**Problem:** Any `didOpen`/`didChange`/`didClose` re-runs `diagnostics` for every open document, synchronously on the only thread. Each run lexes the file, builds its index, loads every import, checks for import cycles and runs every instruction handler. Several things make this more expensive than it needs to be:
- `World::module` returns a freshly built module (index plus a full lex) for imports that are open in the editor. Only modules read from disk are cached.
- Each `World::module` call canonicalizes the URI of every open document to find a match, which is one filesystem call per open document per lookup.
- There's no debounce, and requests (completion, hover) queue up behind the diagnostics run.

With a few open files that import each other, typing gets noticeably laggy. This item is from reading the code, not measured.

**Potential fixes:** Debounce diagnostics (for example 150-300 ms after the last change). Re-check only the changed document and the open documents that import it. Cache modules built from open documents, keyed by document version. Store each document's canonical path once in `didOpen`.

### 2.2 🟠 Changes to imported files on disk aren't picked up
**Files:** `tasm-lsp/src/main.rs:174-207`, `vscode-ext/client/extension.js`

**Problem:** The server only reacts to `didOpen`/`didChange`/`didClose`. If an imported file that isn't open changes on disk (edited in another editor, `git checkout`, a stdlib update), open files keep showing stale diagnostics, such as E0044 for an error that's already fixed. They only update after the next edit. The modification-time check in the module cache works, but nothing triggers a re-check.

**Potential fixes:** Have the client watch `**/*.tasm` (`synchronize.fileEvents`). Handle `workspace/didChangeWatchedFiles` and `textDocument/didSave` by republishing.

### 2.3 🟠 E0048 is used for both a warning and an error
**Files:** `rtasm/src/instr/fns.rs:1007, 1049`, `rtasm/src/core/error.rs:252`, `tasm-lsp/src/diagnostics.rs:145-147`

**Problem:** E0048 is documented as "(warning): Modifier is larger than 1e9", and the server reports capped modifiers as E0048 warnings. The `COLL` handlers also return E0048 as an *error* for "Cannot detect collision between ...". In the editor the same code appears with both severities, and `tasmc -e 48` explains the wrong one. This is a compiler issue, but the server is where the two meanings meet.

**Potential fixes:** Give the collision error its own code and document it in `ERROR_DOCS`.

### 2.4 🟡 Linker and placement checks aren't mirrored
**File:** `tasm-lsp/src/diagnostics.rs`

**Problem:** The server mirrors the lexer and the instruction handlers. It doesn't mirror the remap warning E0049 (`linker.rs:860-912`, which runs during `post_link_processing`) or the group limit E0001 (`core/mod.rs:128`). A program can look clean in the editor and still warn or fail in `tasmc`.

**Potential fixes:** Make the remap analysis in `linker.rs` a `pub` function that takes the linked routines, and call it from the server. For E0001, a rough count of routine groups plus each handler's `used_extra_groups` would catch most cases.

### 2.5 🟡 Diagnostics cover the whole line and repeat the location in the message (verified)
**File:** `tasm-lsp/src/diagnostics.rs:43-61`

**Problem:**
- The message starts with `file.tasm:2\n` (for example `probe.tasm:2\n[E0027]: Instruction ADD has no argument handler ...`). The editor already shows the file and line, so the prefix is noise in the Problems panel and in hovers.
- The error code is part of the message text, but `Diagnostic.code` isn't set. The code can't be filtered on, and it doesn't link to the error docs.
- The range is always the whole trimmed line, even when only one argument or flag is wrong.

**Potential fixes:** Drop the prefix. Set `code` to `E0027` and `code_description` to the matching section of the error reference. Precise ranges need column information in `TasmError`. Until then, for handler errors (E0042, E0027, flag errors) the server could at least underline the argument or flag region using `line::parse_instr_line`.

### 2.6 🟡 The `is_warn` flag on lexer errors is ignored
**File:** `tasm-lsp/src/diagnostics.rs:89-91`

**Problem:** Every `TasmError` from the lexer is reported with `sink.push`, which means error severity. The lexer doesn't produce warnings today (only `core/mod.rs:270` and `linker.rs:928` set `is_warn`), so this has no visible effect yet. It will be wrong as soon as the lexer adds a warning.

**Potential fixes:** `if e.is_warn { sink.warn(..) } else { sink.push(..) }`.

### 2.7 ⚪ Errors without a line are shown on line 1
**Files:** `tasm-lsp/src/diagnostics.rs:85, 90, 118`, `tasm-lsp/src/world.rs:587-595`

**Problem:** E0011, E0001 and the server's own "The compiler crashed while parsing this file" use `line: 0`. They show up on the first line of the file, looking the same as a real error on line 1. The E0044 message ("First error, line {first.line + 1}") has the same ambiguity for imported modules. This is the same problem as the `TasmError.line` change in progress in the compiler. Once that lands, `world.rs:591` and the `e.line`/`first.line` uses here need updating anyway.

**Potential fixes:** Map a missing line to an empty range at 0:0, and leave "line N" out of the E0044 message when there is no line.

### 2.8 ⚪ Smaller diagnostics issues
**Files:** `tasm-lsp/src/main.rs:217-221`, `tasm-lsp/src/diagnostics.rs:177-178`

**Problem:**
- `PublishDiagnosticsParams.version` is always `None`, so the client can't tell when diagnostics are older than the document.
- `check_instruction` detects an unresolved handler by comparing function pointers (`handler as usize == placeholder_panic_fn as *const () as usize`). Rust doesn't guarantee that function addresses are unique or stable, because the linker may merge identical functions. It works today because `placeholder_panic_fn` has a unique body.

**Potential fixes:** Store each document's version and send it back. Have the compiler mark unresolved instructions explicitly (for example `handler_fn: Option<...>`, or a `needs_handler` bool set by the lexer).

---

## 3. Hover, completion and go to definition

### 3.1 🟠 `COLL`'s `nospawn` and `onexit` flags have no docs (verified)
**File:** `tasm-lsp/src/spec.rs:99-138`

**Problem:** `get_flag_info` has no entries for `nospawn` and `onexit`, so they fall through to `FLAG_UNKNOWN`. Hovering `nospawn:true` shows `**unknown**: ?` / `Unknown flag` / `Default: ???` (note the name `unknown`, not `nospawn`). Flag completion for `COLL` shows the same, with the default `???`. The test `flag_tables_match_compiler` only checks flags against `get_flag_type`, not against `get_flag_info`, so it didn't catch this.

**Potential fixes:** Add the two entries. Make `get_flag_info` return `Option`, or extend the test to assert `get_flag_info(f).name == f` for every flag in `INSTR_SPEC`.

### 3.2 🟠 Auto-import completion scans and lexes the whole folder on each keystroke
**Files:** `tasm-lsp/src/completion.rs:423-454, 637-702, 716-763`

**Problem:** Once two characters of an argument or dict entry are typed, `import_candidates` lists every `.tasm` file up to 4 directories deep (and up to ~500 files) under the current file's folder, plus the stdlib. It then calls `World::module` on each one, which canonicalizes the path, reads its metadata, scans every open document and, the first time, lexes the whole file. This happens again on every keystroke. Opening a `.tasm` file in a large folder (home, Downloads, a repo with many samples) makes completion slow. Only the index is needed here; the lex result (`Module.errors`) is thrown away.

**Potential fixes:** Cache the file listing per directory and refresh it on file events (2.2). Restrict the scan to the workspace folders the client sends. Add a `World::index_of(path)` that builds and caches only the `DocIndex`, without the lex.

### 3.3 🟡 Imports are parsed differently from the compiler
**File:** `tasm-lsp/src/index.rs:385-412`

**Problem:** The index takes the `IMPORT`/`IMPORTSTD` argument as raw text. The compiler parses it with `TasmValue::to_value`, then `parse_to_pathbuf`/`to_module_path`, and rejects invalid paths (E0005) and extra arguments (E0012) (`rtasm/src/lexer.rs:105-150`). For an import the compiler rejects, the index still records a module (for example `import a, b` becomes the path `a, b.tasm`). Completion and hover then use it, and the server may also add an E0043 on the same line. The module docs say the index "follows the same rules" as the compiler, which isn't fully true here.

**Potential fixes:** Expose the compiler's argument-to-path conversion as a `pub` function and use it in `DocIndex::build`. Skip imports it rejects, since the lexer already reports them.

### 3.4 ⚪ Imports of unsaved files can't be resolved
**Files:** `tasm-lsp/src/world.rs:341-349`, `tasm-lsp/src/index.rs:395-404`

**Problem:** `World::module` starts by canonicalizing the path, which fails for files that exist only in the editor. A new module that hasn't been saved yet gives E0043, with no completion or hover for its symbols, even though the server has its text. Untitled documents have no folder, so their relative imports report "file is not saved". That's correct, but the message could explain what to do.

**Potential fixes:** If canonicalizing fails, match the import path against open documents by their non-canonical path. Reword the message, for example "save this file to resolve relative imports".

---

## 4. Code, docs and tooling

### 4.1 🟠 `tasm-lsp` isn't built or tested in CI
**Files:** `.github/workflows/pr.yml`, `.github/workflows/release.yml:62-64`

**Problem:** `pr.yml` only runs `cargo test` in `rtasm`. The server depends on the compiler's internals (`Tasm`, `TasmError`, `INSTR_SPEC`, `HandlerArgs`, `fits_arg_signature`, ...), so compiler changes can break it without anyone noticing. The in-progress `TasmError.line` change is an example: it will break `world.rs:591` and the `e.line` uses in `diagnostics.rs`. The first build of the server is in `release.yml`, so a break shows up as a failed release. The server's own tests (including the flag-table check that CLAUDE.md relies on) never run in CI.

**Potential fixes:** Add a `cargo test` step in `tasm-lsp/` to `pr.yml`. Consider a Cargo workspace for `rtasm` and `tasm-lsp`, so that one `cargo test` from the root covers both and they share one lockfile and target directory.

### 4.2 🟡 Stale docs about where flag lists live
**Files:** `tasm-lsp/src/spec.rs:1-5, 88-95`, `.agents/CLAUDE.md:54`

**Problem:** The `spec.rs` module docs say which flags each instruction reads "is not recorded in the compiler, so it is listed here". CLAUDE.md says the list is `spec.rs::flags_for` and has to be kept in sync with `instr/fns.rs`. `flags_for` no longer exists: the flags now come from the fourth field of each `INSTR_SPEC` entry. The only thing in `spec.rs` that still needs syncing by hand is `get_flag_info` (see 3.1). There's also a leftover comment block (`// sx: ord, nor, lmo, ...`) at lines 88-95.

**Potential fixes:** Update both docs to say that flags come from `INSTR_SPEC` and that `get_flag_info` holds the hover/completion text. Delete the comment block.

### 4.3 ⚪ Version and dependency drift
**Files:** `tasm-lsp/Cargo.toml`, `.agents/CLAUDE.md` (Conventions)

**Problem:**
- The server is at version `0.1.0` (`tasm-lsp --version` prints `tasm-lsp 0.1.0`), while it ships in the `0.3.3` release archives and inside the `0.3.3` extension. The version-bump checklist in CLAUDE.md doesn't mention it.
- It declares `gdlib = "0.4.3"` while `rtasm` declares `0.4.4`. Cargo picks one compatible version, so this works, but the two versions have to stay semver-compatible by hand. Otherwise the gdlib types the server passes to compiler functions stop matching.

**Potential fixes:** Keep the server's version in step with the compiler (or use `version.workspace = true` with a workspace, see 4.1), and add it to the version checklist. Use gdlib through a re-export from `tasmc` (`pub use gdlib;`) instead of a separate dependency.
