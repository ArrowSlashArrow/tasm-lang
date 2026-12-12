<#
.SYNOPSIS
Builds TASM from this repository and installs it for development (see developer_setup.md).

.DESCRIPTION
1. Builds tasmc (rtasm/) and tasm-lsp (tasm-lsp/) in release mode.
2. Copies both binaries and stdlib/ into the TASM folder and adds that folder to the user PATH.
3. Builds the VS Code extension (vscode-ext/) and installs it with the `code` CLI.

This overwrites any release installed with windows.ps1, since both use the same folder.

.PARAMETER Dir
TASM folder. Default: %APPDATA%\tasm, which is also where tasmc looks for the stdlib.

.PARAMETER SkipExtension
Don't build or install the VS Code extension.

.PARAMETER Yes
Don't ask before replacing an existing installation.

.EXAMPLE
.\install\developer-setup.ps1
.\install\developer-setup.ps1 -SkipExtension -Yes
#>
param (
    [string]$Dir = (Join-Path $env:APPDATA "tasm"),
    [switch]$SkipExtension,
    [switch]$Yes,
    [switch]$Help
)

if ($Help) {
    Get-Help $MyInvocation.MyCommand.Path -Detailed
    exit 0
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$defaultDir = Join-Path $env:APPDATA "tasm"

function Write-Step ($msg) {
    Write-Host ""
    Write-Host "==> $msg" -ForegroundColor Cyan
}

function Stop-Setup ($msg) {
    Write-Host "Error: $msg" -ForegroundColor Red
    exit 1
}

function Test-Command ($name) {
    return [bool](Get-Command $name -ErrorAction SilentlyContinue)
}

function Test-LspRunning {
    # editors keep tasm-lsp.exe running, and a running exe can't be overwritten
    $running = Get-Process -Name "tasm-lsp" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($Dir, [System.StringComparison]::OrdinalIgnoreCase) }
    return [bool]$running
}

function Invoke-ReleaseBuild ($crate) {
    Write-Step "Building $crate (cargo build --release)"
    Push-Location (Join-Path $repo $crate)
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            Stop-Setup "cargo build failed in $crate/. Commits on the dev branch may not compile; try another commit. Nothing was installed."
        }
    }
    finally {
        Pop-Location
    }
}

# --- checks, before anything is built or changed ---
if (-not (Test-Command "cargo")) {
    Stop-Setup "cargo was not found. Install Rust from https://rustup.rs and try again."
}

$existing = Join-Path $Dir "tasmc.exe"
if ((Test-Path $existing) -and -not $Yes) {
    Write-Host "An installation of tasm already exists in $Dir" -ForegroundColor Yellow
    try { & $existing --version } catch { }
    $confirm = Read-Host "> Replace it with a build of this repository? (y/n)"
    if ($confirm -ne "y") {
        Write-Host "Aborted. Nothing was changed."
        exit 0
    }
}

if (Test-LspRunning) {
    Stop-Setup "The TASM language server in $Dir is running. Close your editor (e.g. VS Code) and try again."
}

# --- 1. build ---
Invoke-ReleaseBuild "rtasm"
Invoke-ReleaseBuild "tasm-lsp"

# --- 2. install binaries and stdlib ---
Write-Step "Installing to $Dir"
try {
    New-Item -ItemType Directory -Force $Dir -ErrorAction Stop | Out-Null
    Copy-Item (Join-Path $repo "rtasm\target\release\tasmc.exe") $Dir -Force -ErrorAction Stop
    Copy-Item (Join-Path $repo "tasm-lsp\target\release\tasm-lsp.exe") $Dir -Force -ErrorAction Stop

    # replace the whole stdlib so files removed from the repo don't linger
    $stdlibDest = Join-Path $Dir "stdlib"
    if (Test-Path $stdlibDest) {
        Remove-Item $stdlibDest -Recurse -Force -ErrorAction Stop
    }
    Copy-Item (Join-Path $repo "stdlib") $stdlibDest -Recurse -Force -ErrorAction Stop
}
catch {
    Stop-Setup "unable to copy files to $Dir ($_)."
}
Write-Host "Installed tasmc.exe, tasm-lsp.exe and stdlib\"

if ($Dir.TrimEnd('\') -ne $defaultDir) {
    Write-Host "Note: tasmc looks for the stdlib in $defaultDir\stdlib. Pass --stdlib `"$Dir\stdlib`" to use this one." -ForegroundColor Yellow
}

$userPath = [System.Environment]::GetEnvironmentVariable("PATH", "User")
$paths = $userPath -split ";" | ForEach-Object { $_.TrimEnd('\') }
if ($Dir.TrimEnd('\') -notin $paths) {
    $newPath = if ($userPath) { "$userPath;$Dir" } else { $Dir }
    [System.Environment]::SetEnvironmentVariable("PATH", $newPath, "User")
    Write-Host "Added $Dir to PATH. Restart your shell for this to take effect."
}

# --- 3. VS Code extension ---
if ($SkipExtension) {
    Write-Host ""
    Write-Host "Skipped the VS Code extension." -ForegroundColor Green
    exit 0
}

Write-Step "Building the VS Code extension"
$ext = Join-Path $repo "vscode-ext"
$missing = @("npm", "npx", "code") | Where-Object { -not (Test-Command $_) }
if ($missing) {
    Write-Host "Skipping the extension: $($missing -join ', ') not found on PATH." -ForegroundColor Yellow
    Write-Host "Install Node.js (for npm/npx) and enable the 'code' command in VS Code (Command Palette > 'Shell Command: Install code command in PATH'), then run this script again."
    exit 0
}

Push-Location $ext
try {
    if (-not (Test-Path "node_modules")) {
        npm install
        if ($LASTEXITCODE -ne 0) { Stop-Setup "npm install failed in vscode-ext/." }
    }
    # build_package.ps1 bundles tasm-lsp into server/ and runs vsce package
    & (Join-Path $ext "build_package.ps1")
}
finally {
    Pop-Location
}

$version = (Get-Content (Join-Path $ext "package.json") -Raw | ConvertFrom-Json).version
$vsix = Join-Path $ext "tasm-lang-gd-$version.vsix"
if (-not (Test-Path $vsix)) {
    Stop-Setup "packaging the extension failed: $vsix was not created."
}

Write-Step "Installing $(Split-Path $vsix -Leaf) into VS Code"
code --install-extension $vsix --force
if ($LASTEXITCODE -ne 0) {
    Stop-Setup "code --install-extension failed. Install $vsix manually (Extensions > ... > Install from VSIX...)."
}

Write-Host ""
Write-Host "Done. In VS Code, run 'Developer: Restart Extension Host' (or reload the window) to load the extension." -ForegroundColor Green
