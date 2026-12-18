Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = $PSScriptRoot
$VersionMatch = Select-String -Path (Join-Path $Root "crates\mirrly-desktop\Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $VersionMatch) { throw "Cannot determine version from crates\mirrly-desktop\Cargo.toml" }
$Version = $VersionMatch.Matches[0].Groups[1].Value

Write-Host "=== [1/4] Building WebView2 Frontend UI ==="
Push-Location (Join-Path $Root "ui")
try {
    npm run typecheck
    if ($LASTEXITCODE -ne 0) { throw "UI typecheck failed" }
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "UI build failed" }
} finally {
    Pop-Location
}

Write-Host "=== [2/4] Building Release Core Binaries ==="
& (Join-Path $Root "build_windows.ps1") build --release `
    -p mirrly-vpn-service `
    -p mirrly-desktop `
    -p mirrly-uninstaller
if ($LASTEXITCODE -ne 0) { throw "Release core build failed" }

Write-Host "=== [3/4] Building Bespoke MirrlyUI Installer (with embedded payloads) ==="
& (Join-Path $Root "build_windows.ps1") build --release `
    -p mirrly-installer `
    --features embed-payloads
if ($LASTEXITCODE -ne 0) { throw "Installer build failed" }

Write-Host "=== [4/4] Packaging Installer & Portable v$Version ==="
$DistDir = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

$SetupSrc = Join-Path $Root "target\release\MirrlyProxy-Setup.exe"
$SetupDest = Join-Path $DistDir "MirrlyProxy-Setup.exe"
Copy-Item -Force $SetupSrc $SetupDest

$PortableZip = Join-Path $DistDir ("MirrlyProxy-v{0}-Portable.zip" -f $Version)
$StageDir = Join-Path $DistDir "_portable_stage"
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

$ProxyExe = Join-Path $Root "target\release\mirrly-proxy.exe"
$VpnSvcExe = Join-Path $Root "target\release\mirrly-vpn-service.exe"
$UninstExe = Join-Path $Root "target\release\mirrly-proxy-uninstall.exe"
$WintunDll = Join-Path $Root "third_party\wintun-0.14.1\wintun\bin\amd64\wintun.dll"

Copy-Item -Force $ProxyExe (Join-Path $StageDir "mirrly-proxy.exe")
Copy-Item -Force $VpnSvcExe (Join-Path $StageDir "mirrly-vpn-service.exe")
Copy-Item -Force $WintunDll (Join-Path $StageDir "wintun.dll")
[System.IO.File]::WriteAllText((Join-Path $StageDir "portable.flag"), "", [System.Text.UTF8Encoding]::new($false))

$PortableReadme = @"
Mirrly Proxy v$Version Portable (Windows x64)

RU:
1. Распакуйте архив в любую папку с правами на запись (например, D:\Apps\MirrlyProxy).
2. Запустите mirrly-proxy.exe.
3. Все настройки, ключи (DPAPI), кэш Cloudflare и логи сохраняются в папке .\data рядом с exe, пока присутствует файл portable.flag.
4. Для переключения на системный профиль %APPDATA%\MirrlyProxy удалите файл portable.flag.

EN:
1. Extract the archive to any writable folder.
2. Launch mirrly-proxy.exe.
3. Configuration, DPAPI secrets, Cloudflare cache, and logs are stored in .\data next to the executable while portable.flag is present.
4. Remove portable.flag to fall back to %APPDATA%\MirrlyProxy.
"@
[System.IO.File]::WriteAllText((Join-Path $StageDir "README-PORTABLE.txt"), $PortableReadme, [System.Text.UTF8Encoding]::new($true))

if (Test-Path $PortableZip) { Remove-Item -Force $PortableZip }
Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $PortableZip -CompressionLevel Optimal -Force
Remove-Item -Recurse -Force $StageDir

foreach ($f in @($SetupDest, $PortableZip, $ProxyExe, $VpnSvcExe, $UninstExe)) {
    $hash = (Get-FileHash -Algorithm SHA256 $f).Hash
    $sizeMb = [Math]::Round((Get-Item $f).Length / 1MB, 2)
    Write-Host ("{0} ({1} MB)  SHA256={2}" -f (Split-Path $f -Leaf), $sizeMb, $hash)
}
