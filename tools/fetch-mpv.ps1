# Stage mpv + its runtime dependencies into installer/mpv for packaging.
$ErrorActionPreference = "Stop"
$dest = Join-Path $PSScriptRoot "..\installer\mpv"
New-Item -ItemType Directory -Force $dest | Out-Null

$mpv = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Recurse -Filter mpv.exe -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $mpv) {
    throw "mpv.exe not found. Install it first: winget install mpv-player.mpv-CI.MSVC"
}

Copy-Item $mpv.FullName $dest -Force

$mpvDir = $mpv.DirectoryName
foreach ($name in 'mpv.com', 'vulkan-1.dll') {
    $src = Join-Path $mpvDir $name
    if (Test-Path $src) { Copy-Item $src $dest -Force }
}

foreach ($dll in 'MSVCP140.dll', 'MSVCP140_1.dll', 'MSVCP140_2.dll', 'VCRUNTIME140.dll', 'VCRUNTIME140_1.dll') {
    $src = Join-Path $env:WINDIR "System32\$dll"
    if (Test-Path $src) { Copy-Item $src $dest -Force }
}

Write-Output "mpv staged in $dest"
