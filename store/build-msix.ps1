param(
    [string]$DisplayName,
    [string]$IdentityName,
    [string]$Publisher,
    [string]$PublisherDisplayName,
    [string]$Version = '1.0.0.0',
    [string]$ConfigPath,
    [switch]$SkipRustBuild,
    [switch]$TestSign
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$storeDir = $PSScriptRoot

if (-not $ConfigPath) {
    $defaultLocal = Join-Path $storeDir 'store-identity.local.json'
    if (Test-Path -LiteralPath $defaultLocal) {
        $ConfigPath = $defaultLocal
    }
}
if ($ConfigPath) {
    $cfg = Get-Content -Raw -LiteralPath $ConfigPath | ConvertFrom-Json
    if (-not $DisplayName -and $cfg.displayName) { $DisplayName = [string]$cfg.displayName }
    if (-not $IdentityName -and $cfg.identityName) { $IdentityName = [string]$cfg.identityName }
    if (-not $Publisher -and $cfg.publisher) { $Publisher = [string]$cfg.publisher }
    if (-not $PublisherDisplayName -and $cfg.publisherDisplayName) { $PublisherDisplayName = [string]$cfg.publisherDisplayName }
    if ($PSBoundParameters.ContainsKey('Version') -eq $false -and $cfg.version) { $Version = [string]$cfg.version }
}

if (-not $DisplayName) { $DisplayName = 'Sonic 3D Viewer' }
$isPlaceholder = $false
if (-not $IdentityName) {
    $IdentityName = 'MohammadRAZOOQI.Sonic3DViewer'
    $isPlaceholder = $true
}
if (-not $Publisher) {
    $Publisher = 'CN=3A93C4B0-8416-4418-B33B-343E73FC7704'
    $isPlaceholder = $true
}
if (-not $PublisherDisplayName) {
    $PublisherDisplayName = 'Mohammad RAZOOQI'
}

if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "MSIX Version must use four numeric parts (e.g. 1.0.0.0). Got: $Version"
}

$sdkRoot = 'C:\Program Files (x86)\Windows Kits\10\bin'
$sdkBin = $null
if (Test-Path -LiteralPath $sdkRoot) {
    foreach ($dir in (Get-ChildItem -LiteralPath $sdkRoot -Directory | Sort-Object Name -Descending)) {
        $x64 = Join-Path $dir.FullName 'x64'
        if ((Test-Path -LiteralPath (Join-Path $x64 'makeappx.exe')) -and (Test-Path -LiteralPath (Join-Path $x64 'makepri.exe'))) {
            $sdkBin = $x64
            break
        }
    }
}
if (-not $sdkBin) { throw 'Windows 10/11 SDK (makeappx.exe / makepri.exe) not found.' }
$makeAppx = Join-Path $sdkBin 'makeappx.exe'
$makePri = Join-Path $sdkBin 'makepri.exe'
$signTool = Join-Path $sdkBin 'signtool.exe'

$assetsSource = Join-Path $storeDir 'assets'
if (-not (Test-Path -LiteralPath (Join-Path $assetsSource 'StoreLogo.png'))) {
    throw 'Missing store/assets. Run: python store/generate-store-assets.py'
}

$builtExe = Join-Path $root 'target\release\3d-sonic-viewer.exe'
if (-not $SkipRustBuild) {
    Push-Location -LiteralPath $root
    try {
        Write-Host 'Building 3D Sonic Viewer release executable...' -ForegroundColor Cyan
        & cargo build --release -p sonic-viewer-desktop
        if ($LASTEXITCODE -ne 0) { throw "Cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}
if (-not (Test-Path -LiteralPath $builtExe)) {
    throw "Expected executable not found: $builtExe"
}

$outDir = Join-Path $root "output\msix\$Version"
$stagingDir = Join-Path $outDir 'staging'
$stagingAssets = Join-Path $stagingDir 'Assets'
if (Test-Path -LiteralPath $stagingDir) {
    Remove-Item -LiteralPath $stagingDir -Recurse -Force
}
New-Item -ItemType Directory -Path $stagingAssets -Force | Out-Null

Copy-Item -LiteralPath $builtExe -Destination (Join-Path $stagingDir '3d-sonic-viewer.exe') -Force
Copy-Item -Path (Join-Path $assetsSource '*.png') -Destination $stagingAssets -Force
foreach ($doc in @('LICENSE', 'PRIVACY.md')) {
    $srcDoc = Join-Path $root $doc
    if (Test-Path -LiteralPath $srcDoc) {
        Copy-Item -LiteralPath $srcDoc -Destination (Join-Path $stagingDir $doc) -Force
    }
}

function Escape-Xml([string]$value) {
    return [System.Security.SecurityElement]::Escape($value)
}

$template = Get-Content -Raw -LiteralPath (Join-Path $storeDir 'AppxManifest.template.xml')
$manifestXml = $template.
    Replace('{{DISPLAY_NAME}}', (Escape-Xml $DisplayName)).
    Replace('{{IDENTITY_NAME}}', (Escape-Xml $IdentityName)).
    Replace('{{PUBLISHER}}', (Escape-Xml $Publisher)).
    Replace('{{PUBLISHER_DISPLAY_NAME}}', (Escape-Xml $PublisherDisplayName)).
    Replace('{{VERSION}}', (Escape-Xml $Version))

$manifestOut = Join-Path $stagingDir 'AppxManifest.xml'
[System.IO.File]::WriteAllText($manifestOut, $manifestXml, (New-Object System.Text.UTF8Encoding($false)))

$priConfig = Join-Path $outDir 'priconfig.xml'
$priOut = Join-Path $stagingDir 'resources.pri'
& $makePri createconfig /cf $priConfig /dq en-US /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed ($LASTEXITCODE)" }
$priXml = Get-Content -Raw -LiteralPath $priConfig
$priXml = [regex]::Replace($priXml, '(?s)\s*<packaging>.*?</packaging>', '')
[System.IO.File]::WriteAllText($priConfig, $priXml, (New-Object System.Text.UTF8Encoding($false)))
& $makePri new /pr $stagingDir /cf $priConfig /mn $manifestOut /of $priOut /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri new failed ($LASTEXITCODE)" }

$msixName = "Sonic3DViewer_${Version}_x64.msix"
$msixPath = Join-Path $outDir $msixName
if (Test-Path -LiteralPath $msixPath) { Remove-Item -LiteralPath $msixPath -Force }
& $makeAppx pack /v /o /d $stagingDir /p $msixPath
if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed ($LASTEXITCODE)" }

$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $msixPath).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText((Join-Path $outDir 'SHA256SUMS.txt'), "$hash  $msixName`n", (New-Object System.Text.UTF8Encoding($false)))

if ($TestSign) {
    $testMsix = Join-Path $outDir "Sonic3DViewer_${Version}_x64_test-signed.msix"
    Copy-Item -LiteralPath $msixPath -Destination $testMsix -Force
    $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object {
        $_.Subject -eq $Publisher -and $_.EnhancedKeyUsageList.FriendlyName -contains 'Code Signing'
    } | Sort-Object NotAfter -Descending | Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature -FriendlyName 'Sonic 3D Viewer Local MSIX Test' -CertStoreLocation 'Cert:\CurrentUser\My' -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    }
    Export-Certificate -Cert $cert -FilePath (Join-Path $outDir 'Sonic3DViewer-Local-Test.cer') -Force | Out-Null
    & $signTool sign /fd SHA256 /sha1 $cert.Thumbprint $testMsix
    if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
}

Write-Host ''
Write-Host "MSIX ready: $msixPath" -ForegroundColor Green
Write-Host "SHA-256:    $hash"
Write-Host "Identity:   $DisplayName | $IdentityName | $Publisher | $PublisherDisplayName | $Version"
if ($isPlaceholder) {
    Write-Warning 'Built with placeholder IdentityName. Update store/store-identity.local.json with the exact Partner Center Identity before uploading.'
}
