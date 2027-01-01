# Changelog

## v0.3.4
- arithmetic and compare instructions show what they compute or check at the end of their line (setting: `tasm.inlayHints.enabled`)
- list flags and the `groups:[...]` flag: highlighting, bracket matching, completion, hover, go to definition and diagnostics
- `event` is accepted in any routine, not just `_init`
- `@mustwait` doc comments are highlighted and shown on hover
- descriptions for the `tol`, `nospawn` and `onexit` flags
- new setting `tasm.compiler.twoPlayer`, which compiles with `--two-player`

## v0.0.1
test build to make sure that the extension's LSP works