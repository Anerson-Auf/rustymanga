#requires -Version 7.4
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = 'Anerson-Auf/rustymanga'
$tag = "v$Version"
if ((git rev-parse HEAD) -cne $Commit -or (gh api "repos/$repo/commits/$tag" --jq .sha) -cne $Commit) {
    throw 'Android candidate must match the local checkout and remote tag'
}
$deadline = [DateTime]::UtcNow.AddMinutes(10)
do {
    $runs = gh run list --repo $repo --workflow android-release.yml --commit $Commit --json databaseId,headBranch,headSha,status,conclusion,url,event | ConvertFrom-Json
    $run = $runs | Where-Object {
        $_.headBranch -ceq $tag -and $_.headSha -ceq $Commit -and $_.event -in 'push','workflow_dispatch'
    } | Select-Object -First 1
    if (!$run) { throw "No Android workflow for $tag" }
    if ($run.status -eq 'completed') {
        if ($run.conclusion -ne 'success') { throw "Android workflow failed: $($run.url)" }
        break
    }
    if ([DateTime]::UtcNow -ge $deadline) { throw "Android workflow still pending: $($run.url)" }
    Write-Host "Waiting for Android candidate $tag"
    Start-Sleep -Seconds 20
} while ($true)

$dest = Join-Path $Directory "android-$($run.databaseId)-$([guid]::NewGuid())"
gh run download $run.databaseId --repo $repo --name android-candidate --dir $dest | Out-Null
if ((Get-Content -Raw -LiteralPath "$dest/commit.txt").Trim() -cne $Commit) { throw 'Wrong Android candidate revision' }
& "$PSScriptRoot/signing.ps1" -Version $Version -Candidate "$dest/app-release-unsigned.apk"
