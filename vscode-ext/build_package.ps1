cd "$PSScriptRoot/../tasm-lsp"
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# bundle the server, so the extension doesn't fall back to an older tasm-lsp on PATH
cd $PSScriptRoot
New-Item -ItemType Directory -Force server | Out-Null
$exe = if ($IsLinux -or $IsMacOS) { "tasm-lsp" } else { "tasm-lsp.exe" }
Copy-Item "../tasm-lsp/target/release/$exe" "server/$exe" -Force

echo "y" | npx @vscode/vsce package
