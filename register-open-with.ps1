param(
    [switch]$Unregister
)

$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "target\release\3d-sonic-viewer.exe"

if (-not (Test-Path $exe)) {
    Write-Host "Release binary not found. Building first..." -ForegroundColor Yellow
    cargo build --release -p sonic-viewer-desktop
}

if ($Unregister) {
    & $exe --unregister-open-with
    Write-Host "Unregistered 'Open with 3D Sonic Viewer' from Windows Explorer." -ForegroundColor Cyan
} else {
    & $exe --register-open-with
    Write-Host "Registered 'Open with 3D Sonic Viewer' for .glb, .gltf, .obj, .stl, .ply in Windows Explorer!" -ForegroundColor Green
}
