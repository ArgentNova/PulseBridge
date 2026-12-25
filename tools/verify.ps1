param(
    [ValidateSet('Full','Quick','Docs','CI','Release')][string]$Mode = 'Full',
    [string]$Goal = 'Review the change for correctness, regressions and documentation.',
    [string]$Base = 'HEAD',
    [string]$Tag
)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
function Run([string]$program, [string[]]$argv) {
    & $program @argv
    if ($LASTEXITCODE -ne 0) { throw "$program failed: $LASTEXITCODE" }
}
if ($Mode -eq 'Release' -and (!$Tag -or $Base -eq 'HEAD' -or (git --no-optional-locks status --porcelain))) {
    throw 'Need -Tag, previous -Base and clean tree'
}
$reviewArgs = @('--base',$Base)
if ($Mode -eq 'Release') { $reviewArgs += @('--release',$Tag) }
if ($Mode -in @('Full','Release')) {
    $candidate = python tools/review.py --begin @reviewArgs
    if ($LASTEXITCODE -or !$candidate) { throw 'Could not identify review candidate' }
}
if ($Mode -eq 'Release') {
    Run python @('tools/check_docs.py','--base',$Base,'--ref','HEAD','--release',$Tag)
} elseif ($Mode -ne 'CI') {
    Run python @('tools/check_docs.py','--base',$Base)
}
if ($Mode -eq 'Docs') { return }
$rust = "$env:LOCALAPPDATA\PulseBridge\portable\bin"
if (Test-Path "$rust\cargo.exe") {
    $env:Path = "$rust;$rust\..\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$env:Path"
    $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PulseBridge\target"
    if (Test-Path "$env:LOCALAPPDATA\PulseBridge\cargo-local\config.toml") { $env:CARGO_HOME="$env:LOCALAPPDATA\PulseBridge\cargo-local" }
} elseif (Test-Path "$HOME\.cargo\bin\cargo.exe") { $env:Path = "$HOME\.cargo\bin;$env:Path" }
$scratch = $null
$oldBuild = $env:CARGO_BUILD_BUILD_DIR
try {
    $targetArgs = @()
    if ($Mode -in @('Full','Release')) {
        # Each acceptance run starts empty, even for equal mtimes or failed retries.
        $scratch = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ('pb-' + [guid]::NewGuid().ToString('N')))
        $targetArgs = @('--target-dir', $scratch.FullName)
        $env:CARGO_BUILD_BUILD_DIR = $scratch.FullName
    }
    Run cargo @('fmt','--check')
    Run cargo (@('test','--locked') + $targetArgs)
    Run python @('-m','unittest','discover','-s','tools','-p','test_workflow.py')
    if ($Mode -eq 'Quick') { return }
    Run cargo (@('clippy','--locked','--all-targets') + $targetArgs + @('--','-D','warnings'))
    Run cargo (@('build','--locked') + $targetArgs)
} finally {
    $env:CARGO_BUILD_BUILD_DIR = $oldBuild
    if ($scratch) { Remove-Item -LiteralPath $scratch.FullName -Recurse -Force }
}
if ($Mode -eq 'CI') { return }
Run python (@('tools/review.py','--expected',$candidate,'--goal',$Goal,'--tests','fmt, cargo test, workflow tests, clippy, debug build passed') + $reviewArgs)
