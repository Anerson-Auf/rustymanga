#requires -Version 7.4
[CmdletBinding()]
param([switch]$Check, [switch]$Next, [switch]$PushOnly)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    if (!$Next) {
        $remote = git remote get-url origin
        if ($remote -notmatch '^https://github.com/Anerson-Auf/rustymanga(\.git)?$') { throw 'Unexpected remote' }
        $changes = git status --short
        if ((git branch --show-current) -ne 'main') { throw 'Switch to main first' }
        git fetch origin --prune --tags
        $changesets = (git rev-list --left-right --count HEAD...origin/main) -split '\s+'
        if ($changesets[1] -ne '0') { throw 'Sync main first' }
        if ($changes -and !$Check) { throw 'Commit your changes first' }
    }
    $last = git tag --list | Where-Object { $_ -cmatch '^v\d+\.\d+\.\d+$' } |
        ForEach-Object { [version]$_.Substring(1) } | Sort-Object -Descending | Select-Object -First 1
    if (!$last) { $last = [version]'0.1.0' }
    $version = '{0}.{1}.{2}' -f $last.Major,$last.Minor,($last.Build+1)
    if ($Next) { return $version }
    $head = git rev-parse HEAD
    $existing = git tag --points-at HEAD | Where-Object { $_ -cmatch '^v\d+\.\d+\.\d+$' }
    if ($Check) {
        Write-Host "RustyManga main $head / next v$version / tagged $existing"
        if ($changes) { Write-Host 'Working tree has changes' }
        try { & "$PSScriptRoot/../android/signing.ps1" -Check }
        catch { Write-Warning "Android signing unavailable: $($_.Exception.Message)" }
        return
    }
    if ($existing) {
        if (@($existing).Count -ne 1) { throw 'Multiple tags' }
        $version = $existing.Substring(1)
    } else {
        if ((git ls-remote --tags origin "refs/tags/v$version")) { throw 'Tag exists' }
        git push --atomic origin "${head}:refs/heads/main" "${head}:refs/tags/v$version"
        git fetch origin --tags
    }
    if ($PushOnly) { return }
    & "$PSScriptRoot/finish.ps1" -Version $version -Commit $head
} finally {
    Pop-Location
}
