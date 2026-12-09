# Adds a directory to the user's PATH, or takes it out, for the gitk-rs
# installer (gitk-rs.nsi):
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File path.ps1 add|remove <dir>
#
# The PATH is edited in the registry as it is stored: its variables (such as
# %USERPROFILE%) stay unexpanded, and its type is kept. The installer cannot
# do it itself: its strings hold at most 1024 characters, and a PATH is often
# longer. The other entries are left as they are.
param(
    [Parameter(Mandatory = $true)] [ValidateSet('add', 'remove')] [string] $Action,
    [Parameter(Mandatory = $true)] [string] $Dir
)
$ErrorActionPreference = 'Stop'

$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
try {
    $exists = $key.GetValueNames() -contains 'Path'
    $path = if ($exists) { [string] $key.GetValue('Path', '', 'DoNotExpandEnvironmentNames') } else { '' }
    $kind = if ($exists) { $key.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
    $dir = $Dir.TrimEnd('\')
    # Entries are compared without case, and without a final backslash.
    $entries = $path -split ';'
    $ours = @($entries | Where-Object { $_ -ne '' -and $_.TrimEnd('\') -eq $dir })
    if ($Action -eq 'add') {
        if ($ours.Count -gt 0) { exit 0 }
        $rest = $path.TrimEnd(';')
        $new = if ($rest -eq '') { $dir } else { "$rest;$dir" }
    } else {
        if ($ours.Count -eq 0) { exit 0 }
        $new = @($entries | Where-Object { $_ -eq '' -or $_.TrimEnd('\') -ne $dir }) -join ';'
    }
    if ($new.Trim(';') -ne '') {
        $key.SetValue('Path', $new, $kind)
    } else {
        $key.DeleteValue('Path')
    }
} finally {
    $key.Close()
}
