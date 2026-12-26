#requires -Version 7.4
[CmdletBinding(DefaultParameterSetName='Sign')]
param(
    [Parameter(Mandatory,ParameterSetName='Init')][switch]$Initialize,
    [Parameter(Mandatory,ParameterSetName='Sign')][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory,ParameterSetName='Sign')][string]$Binary
)
$ErrorActionPreference='Stop'
$root=Join-Path $env:LOCALAPPDATA 'RustyMangaSigning'
$key=Join-Path $root 'signing-key.dpapi'
$public=Join-Path $PSScriptRoot 'update-key.der'
$rsa=[Security.Cryptography.RSA]::Create()
try {
    if ($Initialize) {
        if ((Test-Path $public) -or (Test-Path $key)) { throw 'Refusing to overwrite an existing signing key' }
        $rsa.KeySize=3072
        [void][IO.Directory]::CreateDirectory($root)
        $raw=$rsa.ExportPkcs8PrivateKey()
        $sealed=[Security.Cryptography.ProtectedData]::Protect($raw,$null,'CurrentUser')
        $out=[IO.File]::Open($key,'CreateNew','Write','None')
        try { $out.Write($sealed,0,$sealed.Length) } finally { $out.Dispose() }
        [IO.File]::WriteAllBytes($public,$rsa.ExportRSAPublicKey())
        return
    }
    $raw=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($key),$null,'CurrentUser')
    $read=0
    $rsa.ImportPkcs8PrivateKey($raw,[ref]$read)
    if ([Convert]::ToBase64String($rsa.ExportRSAPublicKey()) -cne [Convert]::ToBase64String([IO.File]::ReadAllBytes($public))) { throw 'Signing key mismatch' }
    $hash=(Get-FileHash -LiteralPath $Binary -Algorithm SHA256).Hash.ToLowerInvariant()
    $message=[Text.Encoding]::UTF8.GetBytes("RustyManga/windows-x64/app/$Version/$hash")
    $signature=$rsa.SignData($message,[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)
    if (!$rsa.VerifyData($message,$signature,[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)) { throw 'Invalid signature' }
    [IO.File]::WriteAllBytes("$Binary.sig",$signature)
} finally {
    if ($raw) { [Array]::Clear($raw,0,$raw.Length) }
    $rsa.Dispose()
}
