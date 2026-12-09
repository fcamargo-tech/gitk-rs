# Makes Git for Windows' gitk start gitk-rs, or puts Git's gitk back, for
# the gitk-rs installer (gitk-rs.nsi):
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File gitk.ps1 replace -Program <gitk-rs.exe> -Template <gitk>
#   powershell -NoProfile -ExecutionPolicy Bypass -File gitk.ps1 restore
#
# Git for Windows has gitk as the Tcl script <environment>\bin\gitk in its
# folder, the environment being ucrt64 (formerly mingw64; clangarm64 on ARM).
# Git Bash runs it by name, and Git's cmd\gitk.exe and git gui run it with
# wish. replace moves it to gitk-tcl, beside it, and writes in its place the
# template (packaging/windows/gitk) filled in with where gitk-rs.exe is.
# restore moves gitk-tcl back.
#
# Git for Windows is found in the registry, where its installer notes its
# folder, and from git.exe on the PATH. Installed for all users, in Program
# Files, it can only be changed with administrator rights: this script then
# starts itself again with them (a UAC prompt), naming the folders to change
# with -Folders. That copy writes what it did to the file -Log, which this
# one prints.
#
# Exit status: 0 when done, or when there was nothing to do; 2 when Git for
# Windows was not found (replace); 3 when administrator rights were refused;
# 1 on other errors.
param(
    [Parameter(Mandatory = $true)] [ValidateSet('replace', 'restore')] [string] $Action,
    [string] $Program,
    [string] $Template,
    # The bin folders to change, separated by '|', instead of looking for them.
    [string] $Folders,
    [string] $Log
)
$ErrorActionPreference = 'Stop'

# The second line of the scripts that replace writes.
$Marker = '# gitk, provided by gitk-rs.'
$Environments = 'ucrt64', 'mingw64', 'clangarm64', 'mingw32'

function Say([string] $Text) {
    [Console]::Out.WriteLine($Text)
    if ($Log) { Add-Content -LiteralPath $Log -Value $Text }
}

# Whether $Path is a gitk that replace wrote.
function Test-Ours([string] $Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $head = @(Get-Content -LiteralPath $Path -TotalCount 2 -ErrorAction SilentlyContinue)
    return @($head | Where-Object { $_.StartsWith($Marker) }).Count -gt 0
}

# $Text in single quotes, for sh.
function ConvertTo-Sh([string] $Text) {
    return "'" + $Text.Replace("'", "'\''") + "'"
}

# $Text in double quotes, for Tcl, in ASCII: Tcl reads a script in the
# system's code page, not in UTF-8.
function ConvertTo-Tcl([string] $Text) {
    $chars = foreach ($c in $Text.ToCharArray()) {
        if ('\"$[]{}'.IndexOf($c) -ge 0) { '\' + $c }
        elseif ([int] $c -lt 0x20 -or [int] $c -gt 0x7e) { '\u{0:x4}' -f [int] $c }
        else { [string] $c }
    }
    return '"' + ($chars -join '') + '"'
}

# The template filled in, with Unix line ends, as Git Bash needs them.
function Get-Script {
    # Both sh (MSYS2) and Tcl take C:/... paths.
    $exe = $Program.Replace('\', '/')
    $text = [IO.File]::ReadAllText($Template).Replace("`r`n", "`n")
    return $text.Replace('@SH_GITK_RS@', (ConvertTo-Sh $exe)).Replace('@TCL_GITK_RS@', (ConvertTo-Tcl $exe))
}

# Git for Windows' folders, as its installer notes them (for all users or
# for the current one), and of git.exe on the PATH: in cmd, bin or
# <environment>\bin of the folder.
function Get-GitRoots {
    foreach ($hive in 'LocalMachine', 'CurrentUser') {
        foreach ($view in 'Registry64', 'Registry32') {
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
            try {
                $key = $base.OpenSubKey('SOFTWARE\GitForWindows')
                if ($key) {
                    [string] $key.GetValue('InstallPath')
                    $key.Close()
                }
            } finally {
                $base.Close()
            }
        }
    }
    foreach ($git in @(Get-Command git.exe -CommandType Application -All -ErrorAction SilentlyContinue)) {
        $up = Split-Path -Parent (Split-Path -Parent $git.Source)
        $up
        Split-Path -Parent $up
    }
}

# The bin folders to change: with Git's gitk for replace, with what replace
# did for restore. Folders with cmd\git.exe only: those of Git for Windows,
# not of MSYS2.
function Find-Folders {
    $seen = @{}
    foreach ($root in @(Get-GitRoots)) {
        if (-not $root) { continue }
        $root = $root.TrimEnd('\')
        if (-not (Test-Path -LiteralPath (Join-Path $root 'cmd\git.exe'))) { continue }
        foreach ($environment in $Environments) {
            $bin = Join-Path $root "$environment\bin"
            if ($seen.ContainsKey($bin.ToLowerInvariant())) { continue }
            $seen[$bin.ToLowerInvariant()] = $true
            $gitk = Join-Path $bin 'gitk'
            $kept = Test-Path -LiteralPath (Join-Path $bin 'gitk-tcl')
            if ($Action -eq 'replace') {
                if ($kept -or (Test-Path -LiteralPath $gitk)) { $bin }
            } elseif ($kept -or (Test-Ours $gitk)) {
                $bin
            }
        }
    }
}

function Test-Writable([string] $Dir) {
    try {
        $probe = Join-Path $Dir ".gitk-rs-$PID.tmp"
        [IO.File]::Create($probe, 1, [IO.FileOptions]::DeleteOnClose).Dispose()
        return $true
    } catch {
        return $false
    }
}

function Test-Administrator {
    $principal = New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# Runs this script again with administrator rights, for $Bins; returns its
# exit status.
function Start-Elevated([string[]] $Bins) {
    $copyLog = [IO.Path]::GetTempFileName()
    $arguments = @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
        '-File', "`"$PSCommandPath`"", $Action,
        '-Folders', "`"$($Bins -join '|')`"", '-Log', "`"$copyLog`"")
    if ($Action -eq 'replace') {
        $arguments += '-Program', "`"$Program`"", '-Template', "`"$Template`""
    }
    try {
        $process = Start-Process -FilePath (Get-Process -Id $PID).Path -ArgumentList ($arguments -join ' ') `
            -Verb RunAs -WindowStyle Hidden -PassThru
    } catch {
        Say "Administrator rights were not given: $($_.Exception.Message)"
        Remove-Item -LiteralPath $copyLog
        return 3
    }
    # The exit status is kept only if the handle was asked for before.
    $null = $process.Handle
    $process.WaitForExit()
    Get-Content -LiteralPath $copyLog | ForEach-Object { [Console]::Out.WriteLine($_) }
    Remove-Item -LiteralPath $copyLog
    return $process.ExitCode
}

function Set-Gitk([string] $Bin, [string] $Text) {
    $gitk = Join-Path $Bin 'gitk'
    $kept = Join-Path $Bin 'gitk-tcl'
    $new = Join-Path $Bin 'gitk.gitk-rs'
    [IO.File]::WriteAllText($new, $Text, (New-Object Text.UTF8Encoding $false))
    if (Test-Ours $gitk) {
        Remove-Item -LiteralPath $gitk -Force
    } elseif (Test-Path -LiteralPath $gitk) {
        # Git's gitk, newer than gitk-tcl if Git was updated since.
        if (Test-Path -LiteralPath $kept) { Remove-Item -LiteralPath $kept -Force }
        Move-Item -LiteralPath $gitk -Destination $kept
    }
    Move-Item -LiteralPath $new -Destination $gitk
    if (Test-Path -LiteralPath $kept) {
        Say "$gitk now starts gitk-rs. Git's gitk is $kept."
    } else {
        Say "$gitk now starts gitk-rs."
    }
}

function Restore-Gitk([string] $Bin) {
    $gitk = Join-Path $Bin 'gitk'
    $kept = Join-Path $Bin 'gitk-tcl'
    $ours = Test-Ours $gitk
    if ($ours) { Remove-Item -LiteralPath $gitk -Force }
    if (-not (Test-Path -LiteralPath $kept)) {
        if ($ours) { Say "Removed $gitk. Git's gitk was not found: reinstall Git for Windows to get it back." }
    } elseif (Test-Path -LiteralPath $gitk) {
        # Updating Git put its gitk back: gitk-tcl is an older one.
        Remove-Item -LiteralPath $kept -Force
        Say "Removed $kept, an older copy of Git's gitk."
    } else {
        Move-Item -LiteralPath $kept -Destination $gitk
        Say "Put Git's gitk back: $gitk."
    }
}

try {
    $text = $null
    if ($Action -eq 'replace') {
        if (-not $Program -or -not $Template) { throw 'replace needs -Program and -Template.' }
        $Template = (Resolve-Path -LiteralPath $Template).ProviderPath
        $text = Get-Script
    }
    if ($Folders) {
        $bins = @($Folders -split '\|')
    } else {
        $bins = @(Find-Folders)
        if ($bins.Count -eq 0) {
            if ($Action -eq 'replace') {
                Say 'Git for Windows was not found.'
                exit 2
            }
            exit 0
        }
        if (@($bins | Where-Object { -not (Test-Writable $_) }).Count -gt 0 -and -not (Test-Administrator)) {
            exit (Start-Elevated $bins)
        }
    }
    foreach ($bin in $bins) {
        if ($Action -eq 'replace') { Set-Gitk $bin $text } else { Restore-Gitk $bin }
    }
    exit 0
} catch {
    Say "error: $($_.Exception.Message)"
    exit 1
}
