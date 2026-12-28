param([Parameter(Position=0)][ValidateSet('check','test','release','fmt','fetch','clippy')][string]$Action='release')
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$rust = "$env:LOCALAPPDATA\PulseBridge\portable\bin"
if (Test-Path "$rust\cargo.exe") {
    $env:Path = "$rust;$rust\..\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$env:Path"
    $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PulseBridge\target"
    if (Test-Path "$env:LOCALAPPDATA\PulseBridge\cargo-local\config.toml") { $env:CARGO_HOME="$env:LOCALAPPDATA\PulseBridge\cargo-local" }
}
elseif (Test-Path "$HOME\.cargo\bin\cargo.exe") { $env:Path = "$HOME\.cargo\bin;$env:Path" }
$env:CARGO_NET_RETRY='4'
$env:CARGO_HTTP_MULTIPLEXING='false'
if ($Action -ne 'release') {
    if ($Action -eq 'fmt') { & cargo fmt } else { & cargo $Action --locked }
    exit $LASTEXITCODE
}
& cargo build --release --locked
if ($LASTEXITCODE) {exit $LASTEXITCODE}
New-Item -ItemType Directory -Force dist | Out-Null
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else {'target'}
Copy-Item "$target\release\PulseBridge.exe","$target\release\ancs-probe.exe" dist -Force
# Ship the complete offline guide and the license of the distributed application.
Copy-Item user-guide\guide.zh-CN.md dist\README.md -Force
Copy-Item LICENSE-MIT dist\LICENSE -Force
& .\tools\embed-icon.ps1 -Exe dist\PulseBridge.exe -Icon src\assets\PulseBridge.ico
Compress-Archive -Path dist\PulseBridge.exe,dist\ancs-probe.exe,dist\README.md,dist\LICENSE -DestinationPath PulseBridge-Windows-x64.zip -Force
Get-FileHash dist\*.exe,PulseBridge-Windows-x64.zip | Format-Table Hash,Path -AutoSize
