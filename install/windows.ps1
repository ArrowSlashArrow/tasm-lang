param (
    [Parameter(Position = 0)]
    [string]$action,

    [Parameter(Position = 1)]
    [string]$version

)

$appname = "tasm";
$tasmdir = Join-Path $env:APPDATA $appname; 

$help = @"
This is the install script for the TASM language.
One of these actions must be specified as the first argument:
- "remove": to remove the current installed version of tasm if it exists
- "install <version>": install the specified version. overwrites (with permission) any other version 
"@

$installprompt = @"
Which version would you like to install? 
[0] Using MSVC toolchain (requires MSVC)
[1] Using GNU toolchiain 
"@

# stdlib is only bundled in releases newer than v0.3.2
function Test-RequiresStdlib ($version) {
    if ($version -match '^v?(\d+)\.(\d+)\.(\d+)') {
        $parsed = [version]"$($Matches[1]).$($Matches[2]).$($Matches[3])"
        return $parsed -gt [version]"0.3.2"
    }
    # unparseable version string: assume it's new enough to ship stdlib
    return $true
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

function install ($version) {
    # validate everything before touching the existing installation
    if (-not $version) {
        Write-Host "Specify a version: .\windows.ps1 install <version>";
        return;
    }

    Write-Host $installprompt
    $choice = Read-Host "> Option number"
    switch ($choice) {
        "0" {
            $triple = "x86_64-pc-windows-msvc"
        }
        "1" {
            $triple = "x86_64-pc-windows-gnu"
        }
        default {
            Write-Host "Invalid option. Aborting..."
            return
        }
    }

    # download and unpack into a temporary directory first
    $url = "https://github.com/ArrowSlashArrow/tasm-lang/releases/download/$version/tasm-$version-$triple.zip"
    $outdir = Join-Path $env:TEMP "tasm-$version"
    $outfile_zip = Join-Path $env:TEMP "tasm-$version.zip"
    $cleanup = {
        Remove-Item $outdir -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item $outfile_zip -Force -ErrorAction SilentlyContinue
    }
    try {
        Invoke-WebRequest -Uri $url -OutFile $outfile_zip
    }
    catch {
        Write-Host "Unable to download $url. Check that the version exists. Nothing was changed." -ForegroundColor Red
        & $cleanup
        return;
    }

    # remove stale temp dir
    if (Test-Path $outdir) {
        Remove-Item $outdir -Recurse -Force -ErrorAction SilentlyContinue
    }
    try {
        Expand-Archive -Path $outfile_zip -DestinationPath $outdir -Force -ErrorAction Stop
    }
    catch {
        Write-Host "Unable to extract the downloaded archive. Nothing was changed." -ForegroundColor Red
        & $cleanup
        return
    }

    $needsStdlib = Test-RequiresStdlib($version)

    # verify the archive before replacing anything (v0.3.2 and older don't ship the stdlib)
    if (-not (Test-Path (Join-Path $outdir "tasmc.exe"))) {
        Write-Host "Error: tasmc.exe not found in downloaded archive. Nothing was changed." -ForegroundColor Red
        & $cleanup
        return
    }
    if ($needsStdlib -and -not (Test-Path (Join-Path $outdir "stdlib"))) {
        Write-Host "Error: stdlib not found in downloaded archive. Nothing was changed." -ForegroundColor Red
        & $cleanup
        return
    }

    # only now deal with an existing installation
    $paths = [System.Environment]::GetEnvironmentVariable("PATH", "User") -split ";"
    $backup = "$tasmdir.old"
    if (($tasmdir -in $paths) -or (Test-Path $tasmdir)) {
        Write-Host "Detected an already installed version of tasm" -ForegroundColor Yellow
        try {
            # try to print the installed version
            & (Join-Path $tasmdir "tasmc.exe") --version
        } 
        catch {
            # the old installation may be incomplete
        }

        # ask user for permission to replace the old version
        $confirm = Read-Host "> Confirm replacing this version with $appname $version (y/n)"
        if ($confirm -ne "y") {
            & $cleanup
            return;
        }
        if (Test-LspRunning) {
            & $cleanup
            return
        }
    }

    # swap: move the old installation aside, and put it back if copying the new one fails
    if (Test-Path $backup) {
        Remove-Item $backup -Recurse -Force
    }
    if (Test-Path $tasmdir) {
        Rename-Item $tasmdir $backup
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
        & $cleanup
        return
    }
    if (Test-Path $backup) {
        Remove-Item $backup -Recurse -Force -ErrorAction SilentlyContinue
    }
    & $cleanup

    # language server for editor support (only bundled in newer releases)
    if (Test-Path (Join-Path $tasmdir "tasm-lsp.exe")) {
        Write-Host "Installed language server (tasm-lsp)."
    }
    else {
        Write-Host "This release does not include the language server (tasm-lsp)."
    }

    if ($tasmdir -notin $paths) {
        $oldpath = [System.Environment]::GetEnvironmentVariable("PATH", "User")
        $newpath = "$oldpath;$tasmdir"
        [System.Environment]::SetEnvironmentVariable("PATH", $newpath, "User")
        Write-Host "Added executable path to PATH"
    }

    Write-Host "$appname $version [$triple] has been installed."
    Write-Host "Restart your shell for PATH changes to take effect."
}

# returns $true if tasm is no longer installed
function remove {
    if (Test-Path $tasmdir) {
        if (Test-LspRunning) {
            return $false
        }

        # update $PATH
        $old = [System.Environment]::GetEnvironmentVariable("PATH", "User")
        $new = ($old -split ";" | Where-Object { $_ -ne $tasmdir }) -join ';'
        [System.Environment]::SetEnvironmentVariable("PATH", $new, "User")
        # remove install dir
        Remove-Item -Recurse $tasmdir
        Write-Host "$appname was removed." -ForegroundColor Green
    }
    else {
        Write-Host "$appname is already removed."
    }
    return $true
}

switch ($action) {
    "install" { install $version }
    "remove" { remove | Out-Null }
    default {
        Write-Host $help
    }
}