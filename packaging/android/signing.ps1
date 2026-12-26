#requires -Version 7.4
[CmdletBinding(DefaultParameterSetName='Sign')]
param(
    [Parameter(Mandatory,ParameterSetName='Init')][switch]$Initialize,
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check,
    [Parameter(Mandatory,ParameterSetName='Backup')][string]$Backup,
    [Parameter(Mandatory,ParameterSetName='Restore')][string]$Restore,
    [Parameter(ParameterSetName='Backup')]
    [Parameter(ParameterSetName='Restore')][securestring]$BackupPassword,
    [Parameter(Mandatory,ParameterSetName='Sign')][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory,ParameterSetName='Sign')][string]$Candidate,
    [string]$KeyDirectory = ($env:RUSTYMANGA_ANDROID_SIGNING ?? 'D:\RustyMangaSigning'),
    [string]$Sdk = ($env:ANDROID_HOME ?? 'D:\Android'),
    [string]$Jdk = ($env:JAVA_HOME ?? 'C:\Program Files\Java\jdk-17.0.3')
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
if (!$IsWindows) { throw 'The local key is protected by Windows DPAPI' }
$pin = Join-Path $PSScriptRoot 'certificate.sha256'
$key = Join-Path $KeyDirectory 'rustymanga.p12'
$secret = Join-Path $KeyDirectory 'password.dpapi'
$keytool = Join-Path $Jdk 'bin/keytool.exe'
$java = Join-Path $Jdk 'bin/java.exe'
$tools = Join-Path $Sdk 'build-tools/35.0.0'
$signer = Join-Path $tools 'lib/apksigner.jar'
$aapt = Join-Path $tools 'aapt.exe'
foreach ($path in @($java,$keytool,$signer,$aapt)) {
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required Android tool missing: $path" }
}

function Copy-AndroidKey([string]$From,[string]$To,[string]$OldPass,[string]$NewPass) {
    if (Test-Path -LiteralPath $To) { throw 'Refusing to overwrite a keystore' }
    # keytool prompts for the new password twice, then for the original.
    $NewPass,$NewPass,$OldPass | & $keytool -importkeystore -srckeystore $From -srcstoretype PKCS12 -srcalias rustymanga -destkeystore $To -deststoretype PKCS12 -destalias rustymanga -noprompt | Out-Null
    if (!(Test-Path -LiteralPath $To -PathType Leaf)) { throw 'Key import failed' }
}
if ($Backup -or $Restore) {
    if (!$BackupPassword) { $BackupPassword = Read-Host 'Portable backup password' -AsSecureString }
    $portable = [Net.NetworkCredential]::new('', $BackupPassword).Password
    if ($portable -notmatch '^[!-~]{16,}$') { throw 'Use 16 or more printable ASCII characters without spaces' }
}
if ($Restore) {
    $passCheck = $portable | & $keytool -list -keystore $Restore -alias rustymanga '-J-Duser.language=en'
    $expected = (Get-Content -LiteralPath $pin -Raw).Trim()
    if (($passCheck -join ' ' -replace ':','') -notmatch $expected) { throw 'Backup certificate mismatch' }
}
if ($Initialize -or $Restore) {
    if (($Initialize -and (Test-Path -LiteralPath $pin)) -or (Test-Path -LiteralPath $KeyDirectory)) {
        throw 'Refusing to overwrite the Android signing identity'
    }
    $folder = New-Item -ItemType Directory -Path $KeyDirectory
    $acl = Get-Acl -LiteralPath $folder.FullName
    $acl.SetAccessRuleProtection($true,$false)
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($sid,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
    Set-Acl -LiteralPath $folder.FullName -AclObject $acl
    $bytes = [Security.Cryptography.RandomNumberGenerator]::GetBytes(36)
    [IO.File]::WriteAllBytes($secret,[Security.Cryptography.ProtectedData]::Protect($bytes,$null,'CurrentUser'))
    $pass = [Convert]::ToBase64String($bytes)
    [Array]::Clear($bytes)
    if ($Restore) {
        Copy-AndroidKey $Restore $key $portable $pass
    } else {
        $pass,$pass | & $keytool -genkeypair -storetype PKCS12 -keystore $key -alias rustymanga -dname 'CN=RustyManga Android' -keyalg RSA -keysize 3072 -validity 15000 | Out-Null
    }
}
$raw = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($secret),$null,'CurrentUser')
$pass = [Convert]::ToBase64String($raw)
[Array]::Clear($raw)
$cert = Join-Path $KeyDirectory ('public-' + [guid]::NewGuid() + '.der')
try {
    $pass | & $keytool -exportcert -keystore $key -alias rustymanga -file $cert 2>$null | Out-Null
    $digest = (Get-FileHash -LiteralPath $cert -Algorithm SHA256).Hash.ToLowerInvariant()
} finally {
    if (Test-Path -LiteralPath $cert) { Remove-Item -LiteralPath $cert }
}
if ($Initialize) { Set-Content -LiteralPath $pin -Value $digest -Encoding ascii }
if ($digest -cne (Get-Content -LiteralPath $pin -Raw).Trim()) { throw 'Android signing key mismatch' }
if ($Backup) { Copy-AndroidKey $key $Backup $pass $portable; return }
if ($Check -or $Initialize -or $Restore) { Write-Host "Android signing certificate SHA-256: $digest"; return }

$file = Get-Item -LiteralPath $Candidate
if ($file.Length -lt 1MB -or $file.Length -gt 256MB -or $file.LinkType) { throw 'Unexpected APK candidate' }
$major,$minor,$patch = $Version.Split('.') -as [int[]]
if ($minor -gt 999 -or $patch -gt 999) { throw 'Invalid Android version' }
$code = 1000000L * $major + 1000L * $minor + $patch + 1
$info = & $aapt dump badging $file.FullName
if (!$info[0].StartsWith("package: name='dev.rustymanga' versionCode='$code' versionName='$Version' ") -or
    ($info -match '^application-debuggable') -or !($info -match "^native-code: 'arm64-v8a'\s*$")) {
    throw 'Wrong Android package, version, ABI or debug status'
}
$archive = [IO.Compression.ZipFile]::OpenRead($file.FullName)
try {
    foreach ($entry in @('lib/arm64-v8a/librustymanga_mobile.so','lib/arm64-v8a/libjnidispatch.so','assets/reader.js')) {
        if ($archive.GetEntry($entry).Length -le 0) { throw "Missing Android component: $entry" }
    }
} finally { $archive.Dispose() }
$apk = Join-Path $file.DirectoryName "RustyManga-$Version-android-arm64.apk"
$pass | & $java -Xmx256m -jar $signer sign --ks $key --ks-key-alias rustymanga --ks-pass stdin --v4-signing-enabled false --out $apk $file.FullName | Out-Null
$verification = & $java -Xmx256m -jar $signer verify --print-certs $apk
if (!($verification -ccontains "Signer #1 certificate SHA-256 digest: $digest")) { throw 'APK signature mismatch' }
Write-Output $apk
