param (
    [Parameter(Position = 0)]
    [string]$action,

    [Parameter(Position = 1)]
    [string]$version,

    # skip the toolchain prompt
    [ValidateSet("msvc", "gnu", "")]
    [string]$Toolchain,

    # replace an existing installation without asking
    [Alias("y", "Yes")]
    [switch]$Force
)

$appname = "tasm";
$repo = "ArrowSlashArrow/tasm-lang";
$tasmdir = Join-Path $env:APPDATA $appname;

$help = @"
This is the install script for the TASM language.
Run it without arguments to be asked what to do, or give one of these actions:
- "install [version]": install the given version (e.g. v0.3.3 or 0.3.3), replacing any installed
  version. Without a version, it asks which one, suggesting the latest release.
- "remove": remove the installed version of tasm, if there is one
- "help": show this text

Options for "install":
-Toolchain msvc|gnu   build to install, instead of asking (msvc needs the MSVC runtime)
-Force (or -y)        replace an existing installation without asking

To run it without downloading it first:
& ([scriptblock]::Create((iwr -useb https://tasm.mntpoint.org/install.ps1))) install v0.3.3 -Toolchain msvc
"@

$menuprompt = @"
What would you like to do?
[0] Install or update tasm
[1] Remove tasm
"@

$installprompt = @"
Which version would you like to install?
[0] Using MSVC toolchain (requires MSVC)
[1] Using GNU toolchain
"@

# GitHub requires TLS 1.2, which Windows PowerShell 5.1 doesn't always enable
function Enable-Tls12 {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
}

# the tag of the latest release (e.g. v0.3.3), or $null if it can't be found
function Get-LatestVersion {
    try {
        Enable-Tls12
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -UseBasicParsing -ErrorAction Stop
        return $release.tag_name
    }
    catch {
        return $null
    }
}

# stdlib is only bundled in releases newer than v0.3.2
function Test-RequiresStdlib ($version) {
    if ($version -match '^v?(\d+)\.(\d+)\.(\d+)') {
        $parsed = [version]"$($Matches[1]).$($Matches[2]).$($Matches[3])"
        return $parsed -gt [version]"0.3.2"
    }
    # unparseable version string: assume it's new enough to ship stdlib
    return $true
}

# release tags start with `v`; accept the version with or without it
function ConvertTo-Tag ($version) {
    $version = $version.Trim()
    if ($version -match '^\d') {
        return "v$version"
    }
    return $version
}

function Test-LspRunning {
    # editors keep tasm-lsp.exe running, and a running exe can't be deleted
    $running = Get-Process -Name "tasm-lsp" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($tasmdir, [System.StringComparison]::OrdinalIgnoreCase) }
    if ($running) {
        Write-Host "The TASM language server is running. Close your editor (e.g. VS Code) and try again." -ForegroundColor Yellow
        return $true
    }
    return $false
}

# Read-Host fails in non-interactive sessions; returns $null there
function Read-Answer ($prompt) {
    try {
        return Read-Host $prompt
    }
    catch {
        return $null
    }
}

# --- user PATH ---
# The user PATH is read and written through the registry, without expanding it:
# [Environment]::GetEnvironmentVariable expands entries such as %USERPROFILE%\bin, and writing
# that back would replace them with fixed paths.

function Get-UserPath {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment")
    try {
        return [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    }
    finally {
        $key.Close()
    }
}

function Set-UserPath ($value) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
    try {
        if ($value) {
            $key.SetValue("Path", $value, [Microsoft.Win32.RegistryValueKind]::ExpandString)
        }
        else {
            $key.DeleteValue("Path", $false)
        }
    }
    finally {
        $key.Close()
    }
    Send-EnvironmentChanged
}

# tell Explorer (and so newly started shells) that the environment changed, like
# [Environment]::SetEnvironmentVariable does
function Send-EnvironmentChanged {
    try {
        if (-not ("TasmInstaller.Native" -as [type])) {
            Add-Type -Namespace TasmInstaller -Name Native -MemberDefinition @"
[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
"@
        }
        $result = [UIntPtr]::Zero
        # HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG
        [TasmInstaller.Native]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, "Environment", 2, 5000, [ref]$result) | Out-Null
    }
    catch {
        # not fatal: the change is picked up at the next sign-in
    }
}

# whether a PATH entry refers to the TASM folder (ignoring case, quotes, a trailing `\` and
# unexpanded variables)
function Test-IsTasmDir ($entry) {
    $expanded = [Environment]::ExpandEnvironmentVariables($entry.Trim().Trim('"')).TrimEnd('\')
    return $expanded -ieq $tasmdir.TrimEnd('\')
}

# callers wrap the result in @(): PowerShell unrolls a one-element array into a plain string
function Get-PathEntries ($path) {
    return $path -split ";" | Where-Object { $_.Trim() -ne "" }
}

# returns $true if the folder was added
function Add-TasmToPath {
    $entries = @(Get-PathEntries (Get-UserPath))
    if ($entries | Where-Object { Test-IsTasmDir $_ }) {
        return $false
    }
    Set-UserPath (($entries + $tasmdir) -join ";")
    # also make it available in this session
    if (-not (Get-PathEntries $env:Path | Where-Object { Test-IsTasmDir $_ })) {
        $env:Path = (@(Get-PathEntries $env:Path) + $tasmdir) -join ";"
    }
    return $true
}

# returns $true if an entry was removed
function Remove-TasmFromPath {
    $entries = @(Get-PathEntries (Get-UserPath))
    $kept = @($entries | Where-Object { -not (Test-IsTasmDir $_) })
    if ($kept.Count -eq $entries.Count) {
        return $false
    }
    Set-UserPath ($kept -join ";")
    $env:Path = @(Get-PathEntries $env:Path | Where-Object { -not (Test-IsTasmDir $_) }) -join ";"
    return $true
}

# returns $true on success
function install ($version) {
    # validate everything before touching the existing installation
    if (-not $version) {
        $latest = Get-LatestVersion
        $prompt = "> Version to install"
        if ($latest) {
            $prompt += " (press Enter for the latest, $latest)"
        }
        $version = Read-Answer $prompt
        if ($null -eq $version) {
            Write-Host "Can't ask which version to install in a non-interactive session. Specify one: install <version>" -ForegroundColor Red
            return $false
        }
        if (-not $version.Trim()) {
            if (-not $latest) {
                Write-Host "Couldn't find the latest release. Specify a version, e.g. v0.3.3." -ForegroundColor Red
                return $false
            }
            $version = $latest
        }
    }
    $version = ConvertTo-Tag $version

    if (-not $Toolchain) {
        Write-Host $installprompt
        $choice = Read-Answer "> Option number"
        if ($null -eq $choice) {
            Write-Host "Can't ask which build to install in a non-interactive session. Pass -Toolchain msvc or -Toolchain gnu." -ForegroundColor Red
            return $false
        }
        switch ($choice.Trim()) {
            "0" { $Toolchain = "msvc" }
            "1" { $Toolchain = "gnu" }
            default {
                Write-Host "Invalid option. Aborting..."
                return $false
            }
        }
    }
    $triple = "x86_64-pc-windows-$Toolchain"

    # download and unpack into a fresh temporary directory, removed however this function exits
    $url = "https://github.com/ArrowSlashArrow/tasm-lang/releases/download/$version/tasm-$version-$triple.zip"
    $work = Join-Path ([System.IO.Path]::GetTempPath()) "tasm-install-$([guid]::NewGuid())"
    $outfile_zip = Join-Path $work "tasm.zip"
    $outdir = Join-Path $work "tasm"
    try {
        New-Item -ItemType Directory $work -ErrorAction Stop | Out-Null

        Write-Host "Downloading $url..."
        $oldProgress = $ProgressPreference
        try {
            Enable-Tls12
            # the progress bar makes Invoke-WebRequest many times slower in Windows PowerShell
            $ProgressPreference = "SilentlyContinue"
            Invoke-WebRequest -Uri $url -OutFile $outfile_zip -UseBasicParsing -ErrorAction Stop
        }
        catch {
            Write-Host "Unable to download $url. Check that the version exists. Nothing was changed." -ForegroundColor Red
            return $false
        }
        finally {
            $ProgressPreference = $oldProgress
        }

        try {
            Expand-Archive -Path $outfile_zip -DestinationPath $outdir -Force -ErrorAction Stop
        }
        catch {
            Write-Host "Unable to extract the downloaded archive. Nothing was changed." -ForegroundColor Red
            return $false
        }

        # verify the archive before replacing anything (v0.3.2 and older don't ship the stdlib)
        if (-not (Test-Path (Join-Path $outdir "tasmc.exe"))) {
            Write-Host "Error: tasmc.exe not found in downloaded archive. Nothing was changed." -ForegroundColor Red
            return $false
        }
        if ((Test-RequiresStdlib $version) -and -not (Test-Path (Join-Path $outdir "stdlib"))) {
            Write-Host "Error: stdlib not found in downloaded archive. Nothing was changed." -ForegroundColor Red
            return $false
        }

        # only now deal with an existing installation
        $backup = "$tasmdir.old"
        if (Test-Path $tasmdir) {
            Write-Host "Detected an already installed version of tasm" -ForegroundColor Yellow
            try {
                # try to print the installed version
                & (Join-Path $tasmdir "tasmc.exe") --version | Out-Host
            }
            catch {
                # the old installation may be incomplete
            }

            if (-not $Force) {
                # ask user for permission to replace the old version
                $confirm = Read-Answer "> Confirm replacing this version with $appname $version (y/n)"
                if ($null -eq $confirm) {
                    Write-Host "Can't ask for confirmation in a non-interactive session. Pass -Force to replace the installed version." -ForegroundColor Red
                    return $false
                }
                if ($confirm.Trim() -ne "y") {
                    Write-Host "Nothing was changed."
                    return $false
                }
            }
            if (Test-LspRunning) {
                return $false
            }
        }

        # swap: move the old installation aside, and put it back if copying the new one fails
        try {
            if (Test-Path $backup) {
                Remove-Item $backup -Recurse -Force -ErrorAction Stop
            }
            if (Test-Path $tasmdir) {
                Rename-Item $tasmdir $backup -ErrorAction Stop
            }
        }
        catch {
            Write-Host "Error: unable to move the installed version aside ($_). Close programs that use files in $tasmdir and try again. Nothing was changed." -ForegroundColor Red
            return $false
        }
        try {
            New-Item -ItemType Directory $tasmdir -ErrorAction Stop | Out-Null
            Copy-Item -Path (Join-Path $outdir "*") -Destination $tasmdir -Recurse -Force -ErrorAction Stop
        }
        catch {
            Write-Host "Error: unable to copy files to $tasmdir ($_)." -ForegroundColor Red
            Remove-Item $tasmdir -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path $backup) {
                Rename-Item $backup $tasmdir
                Write-Host "The previous installation was restored."
            }
            return $false
        }
        if (Test-Path $backup) {
            Remove-Item $backup -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    finally {
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }

    # language server for editor support (only bundled in newer releases)
    if (Test-Path (Join-Path $tasmdir "tasm-lsp.exe")) {
        Write-Host "Installed language server (tasm-lsp)."
    }
    else {
        Write-Host "This release does not include the language server (tasm-lsp)."
    }

    Write-Host "$appname $version [$triple] has been installed." -ForegroundColor Green
    if (Add-TasmToPath) {
        Write-Host "Added $tasmdir to PATH. It works in this window now; restart other open shells and editors to use it there."
    }
    return $true
}

# returns $true if tasm is no longer installed
function remove {
    $removedPath = $false
    if (Test-Path $tasmdir) {
        if (Test-LspRunning) {
            return $false
        }
        try {
            Remove-Item -Recurse -Force $tasmdir -ErrorAction Stop
        }
        catch {
            Write-Host "Error: unable to remove $tasmdir ($_)." -ForegroundColor Red
            return $false
        }
        $removedPath = Remove-TasmFromPath
        Write-Host "$appname was removed." -ForegroundColor Green
    }
    else {
        # the folder may have been deleted by hand, leaving the PATH entry behind
        $removedPath = Remove-TasmFromPath
        Write-Host "$appname is already removed."
    }
    if ($removedPath) {
        Write-Host "Removed $tasmdir from PATH."
    }
    return $true
}

# asks what to do when no action is given; -Toolchain and -Force still apply to install
function Show-Menu {
    Write-Host $menuprompt
    $choice = Read-Answer "> Option number"
    if ($null -eq $choice) {
        # non-interactive session
        Write-Host $help
        return $true
    }
    switch ($choice.Trim()) {
        "0" { return install $null }
        "1" { return remove }
        default {
            Write-Host "Invalid option. Aborting..."
            return $false
        }
    }
}

$ok = switch ($action) {
    "install" { install $version }
    "remove" { remove }
    { $_ -in "help", "-h", "--help", "/?" } {
        Write-Host $help
        $true
    }
    "" { Show-Menu }
    default {
        Write-Host "Unknown action $action" -ForegroundColor Red
        Write-Host $help
        $false
    }
}

# a failed install should fail the command, but `exit` inside a script block run with
# `& ([scriptblock]::Create(...))` would close the user's shell, so only exit from a script file
if (-not ($ok | Select-Object -Last 1) -and $PSCommandPath) {
    exit 1
}
