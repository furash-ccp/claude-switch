# Builds ClaudeSwitch.exe (single self-contained exe) and the portable zip.
# Needs: Rust with the MSVC toolchain + VS Build Tools, and the Tauri CLI (cargo install tauri-cli).
# The MSVC target is required: the GNU target links WebView2Loader.dll dynamically.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
cargo tauri build --no-bundle --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item src-tauri\target\x86_64-pc-windows-msvc\release\ClaudeSwitch.exe . -Force

$version = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$name = "ClaudeSwitch-$version-portable-win-x64.zip"
New-Item -ItemType Directory -Force release | Out-Null
Remove-Item "release\$name" -ErrorAction SilentlyContinue
Compress-Archive -Path ClaudeSwitch.exe, README.md, INSTRUCTIONS.md, INSTRUCTIONS.ru.md -DestinationPath "release\$name" -CompressionLevel Optimal
$hash = (Get-FileHash "release\$name" -Algorithm SHA256).Hash.ToLower()
"$hash  $name" | Set-Content release\SHA256SUMS.txt
"Built: ClaudeSwitch.exe ({0:N0} bytes), release\$name" -f (Get-Item ClaudeSwitch.exe).Length
