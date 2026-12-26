$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$env:CARGO_HOME = Join-Path $PWD '.local\native-cargo'
$env:CARGO_TARGET_DIR = Join-Path $PWD '.local\native-windows'
$env:TEMP = Join-Path $PWD '.local\tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Force -Path $env:TEMP, 'dist\Windows' | Out-Null
cargo fetch --locked --manifest-path windows/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'Dependency download failed' }
cargo build --locked --release --manifest-path windows/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\rustreel-windows.exe" -Destination 'dist\Windows\RustReel.exe'
python scripts/notices.py
if ($LASTEXITCODE -ne 0) { throw 'License inventory failed' }
