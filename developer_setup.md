# Developer setup
> [!NOTE]
> This file is intended for developers of the compiler. If you are just using TASM, you do not need to read this file.
Instructions for setting up your environment to work on the latest commit of the compiler.

## 0. Folder for TASM
Create a directory for the compiler files somewhere (preferably in `%APPDATA%` or `~/.local`), and add it to your path.

## 1. installing the compiler
Compile the compiler in `rtasm/` with `cargo build --release`. 
> [!NOTE]
> This step might fail if you are compiling on the `dev` branch, since commits on that branch are not guaranteed to have working code due to being an incomplete feature or having an unresolved issue. The rest of this document assumes the compilation step succeeded.

The compiled binary is now in `rtasm/target/release/` with the filename `tasmc` or `tasmc.exe` (depending on the OS).

Move the binary into the folder you have created for TASM in step 0.

## 2. Extension support
Repeat step 1 for the LSP server in `tasm-lsp/`. The compiled binary is in `tasm-lsp/target/release/tasm-lsp.exe` once it is finished compiling.

> The following step is for VSCode only. Other editors do not have extension support yet.
Go to `vscode-ext/` and build the extension with `build_package.ps1`. 

Then, import the extension into vscode.
* Press Ctrl+Shift+X to go to extensions
* Click on the selector dots on the top-right of the extensions panel
* Select `Install from VSIX...`
* Select the extension (which is in `vscode-ext/`)
* Restart the extension host to load the TASM extension.