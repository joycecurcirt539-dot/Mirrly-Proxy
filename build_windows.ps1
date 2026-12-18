$CargoArgs = if ($args.Count -gt 0) { $args } else { @("check", "--workspace") }
if ($CargoArgs[0] -eq "--") {
    $CargoArgs = if ($CargoArgs.Count -gt 1) { $CargoArgs[1..($CargoArgs.Count - 1)] } else { @("check", "--workspace") }
}

$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$vcvarsCandidates = @(
    "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat",
    "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat",
    "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
)
$vcvars = $vcvarsCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $vcvars) {
    throw "No Visual Studio x64 vcvars64.bat found."
}

$sdkRoot = "$env:LOCALAPPDATA\Android\Sdk"
$cmakeBin = "$sdkRoot\cmake\3.22.1\bin"
if (-not (Test-Path "$cmakeBin\cmake.exe")) {
    $foundCmake = Get-ChildItem "$sdkRoot\cmake" -Filter "cmake.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($foundCmake) { $cmakeBin = $foundCmake.DirectoryName } else { throw "cmake.exe not found" }
}
$ninjaExe = Join-Path $cmakeBin "ninja.exe"
if (-not (Test-Path $ninjaExe)) {
    throw "ninja.exe not found at $ninjaExe"
}

$nasmCandidates = @(
    "$env:LOCALAPPDATA\bin\NASM\nasm.exe",
    "$env:ProgramFiles\NASM\nasm.exe",
    "${env:ProgramFiles(x86)}\NASM\nasm.exe"
)
$nasmExe = $nasmCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $nasmExe) {
    throw "nasm.exe not found"
}
$nasmDir = Split-Path $nasmExe -Parent

$libclangCandidates = @(
    "$sdkRoot\ndk\29.0.14206865\toolchains\llvm\prebuilt\windows-x86_64\bin\libclang.dll",
    "C:\Program Files\LLVM\bin\libclang.dll"
)
$libclangDll = $libclangCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $libclangDll) {
    $foundClang = Get-ChildItem "$sdkRoot\ndk" -Filter "libclang.dll" -Recurse -ErrorAction SilentlyContinue | Select-Object -Last 1
    if ($foundClang) { $libclangDll = $foundClang.FullName } else { throw "libclang.dll not found" }
}
$libclangDir = Split-Path $libclangDll -Parent

$cargoBin = "$env:USERPROFILE\.cargo\bin"
$argLine = ($CargoArgs | ForEach-Object {
    if ($_ -match '\s') { '"' + $_ + '"' } else { $_ }
}) -join ' '

$cmdScript = @"
@echo off
call "$vcvars" >nul
if errorlevel 1 exit /b 1
set "PATH=$cargoBin;$cmakeBin;$nasmDir;$libclangDir;%PATH%"
set "LIBCLANG_PATH=$libclangDir"
set "CMAKE_GENERATOR=Ninja"
set "CMAKE_MAKE_PROGRAM=$ninjaExe"
set "CMAKE_ASM_NASM_COMPILER=$nasmExe"
cd /d "$root"
cargo $argLine
"@

$tempBat = Join-Path $env:TEMP ("mirrly_cargo_" + [Guid]::NewGuid().ToString("N") + ".bat")
Set-Content -Path $tempBat -Value $cmdScript -Encoding Ascii
try {
    & cmd.exe /d /c "`"$tempBat`""
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Remove-Item $tempBat -Force -ErrorAction SilentlyContinue
}
