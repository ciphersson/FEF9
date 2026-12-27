$ErrorActionPreference = "Stop"

$ROOT = Split-Path -Parent $MyInvocation.MyCommand.Path

# Portable compiler & tool resolution (zero hardcoded user paths)
$FEF9C = if ($env:FEF9C) { $env:FEF9C } else { Join-Path $ROOT "..\..\fef9c\target\release\fef9c.exe" }
if (-not (Test-Path $FEF9C)) {
    $cmd = Get-Command fef9c -ErrorAction SilentlyContinue
    if ($cmd) { $FEF9C = $cmd.Source } else { throw "fef9c not found. Build fef9c first or set `$env:FEF9C." }
}

$CLANG = if ($env:CLANG) { $env:CLANG } elseif (Test-Path "C:\Program Files\LLVM\bin\clang.exe") { "C:\Program Files\LLVM\bin\clang.exe" } else { (Get-Command clang -ErrorAction Stop).Source }
$LLVMRC = if ($env:LLVMRC) { $env:LLVMRC } elseif (Test-Path "C:\Program Files\LLVM\bin\llvm-rc.exe") { "C:\Program Files\LLVM\bin\llvm-rc.exe" } else { (Get-Command llvm-rc -ErrorAction Stop).Source }

if (-not (Test-Path "$ROOT\build")) { New-Item -ItemType Directory -Path "$ROOT\build" | Out-Null }

Write-Host "[1/5] Type/effect/borrow checking src/main.fef9..." -ForegroundColor Cyan
& $FEF9C check "$ROOT\src\main.fef9"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[2/5] Strict linting src/main.fef9..." -ForegroundColor Cyan
& $FEF9C lint "$ROOT\src\main.fef9" --strict
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[3/5] Emitting optimized LLVM 20 IR..." -ForegroundColor Cyan
& $FEF9C emit-ir "$ROOT\src\main.fef9" -o "$ROOT\build\fef9_doom9000.ll"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[4/5] Compiling embedded icon, face atlas & MP3 resources..." -ForegroundColor Cyan
& $LLVMRC /I "$ROOT" /FO "$ROOT\build\fef9_res.res" "$ROOT\hal\fef9_res.rc"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[5/5] Compiling & linking single-file all-in-one Windows executable..." -ForegroundColor Cyan
& $CLANG -O3 -DNDEBUG -D_CRT_SECURE_NO_WARNINGS "$ROOT\build\fef9_doom9000.ll" "$ROOT\hal\platform_gl.c" "$ROOT\build\fef9_res.res" `
    -lopengl32 -lgdi32 -luser32 -lwinmm "-Wl,/OPT:REF,/OPT:ICF" `
    -o "$ROOT\build\fef9_doom9000.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Copy-Item -Force "$ROOT\build\fef9_doom9000.exe" "$ROOT\FEF9_DOOM9000_ALL_IN_ONE.exe"

$size = (Get-Item "$ROOT\FEF9_DOOM9000_ALL_IN_ONE.exe").Length
Write-Host ("SUCCESS: FEF9_DOOM9000_ALL_IN_ONE.exe ({0:N0} bytes / {1:N2} MB)" -f $size, ($size / 1MB)) -ForegroundColor Green
