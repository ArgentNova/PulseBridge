param([switch]$EnableReview)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$prior = git config --get core.hooksPath
if ($prior -and $prior -ne '.githooks') { throw "Existing hooksPath: $prior. Integrate manually." }
if (!$prior) {
    $hooks = git rev-parse --git-path hooks
    if ($LASTEXITCODE) { throw 'Not a Git repository' }
    if ((Test-Path $hooks) -and (Get-ChildItem -LiteralPath $hooks -Force -File | Where-Object Name -NotLike '*.sample')) {
        throw 'Existing hooks found; integrate manually.'
    }
}
if (!$EnableReview) { throw 'Review sends project changes to the configured OpenCode model. Read docs/development/workflow.md then use -EnableReview.' }
Get-Command python,opencode -ErrorAction Stop | Select-Object Name,Source
foreach ($hook in @('.githooks/pre-commit','.githooks/pre-push')) {
    if (!(Test-Path -LiteralPath $hook -PathType Leaf)) { throw "Missing $hook" }
    if ($env:OS -ne 'Windows_NT') {
        & /bin/test -x $hook
        if ($LASTEXITCODE) { throw "Not executable: $hook. Check Git mode 100755 before installation." }
    }
}
$settings = [ordered]@{'core.hooksPath' = '.githooks'; 'pulsebridge.autoReview' = 'true'}
$original = @{}
foreach ($key in $settings.Keys) {
    $values = @(git config --local --get-all $key)
    if ($LASTEXITCODE -notin @(0,1) -or $values.Count -gt 1 -or ($values.Count -and !$values[0])) {
        throw "Cannot safely restore existing $key; integrate manually."
    }
    if ($values.Count) { $original[$key] = $values[0] }
}
$changed = @()
try {
    foreach ($key in $settings.Keys) {
        if ($original[$key] -ceq $settings[$key]) { continue }
        git config --local $key $settings[$key]
        if ($LASTEXITCODE) { throw "Cannot set $key" }
        $changed = @($key) + $changed
    }
    foreach ($key in $settings.Keys) {
        $value = git config --get $key
        if ($LASTEXITCODE -or $value -cne $settings[$key]) { throw "Effective configuration mismatch: $key" }
    }
    git hook run pre-push -- origin dry-run
    if ($LASTEXITCODE) { throw 'Cannot run installed hook' }
} catch {
    $failure = $_
    $failed = @()
    foreach ($key in $changed) {
        if ($original.ContainsKey($key)) { git config --local $key $original[$key] }
        else { git config --local --unset $key }
        if ($LASTEXITCODE) { $failed += $key }
    }
    if ($failed.Count) { throw "Installation failed; rollback failed for $failed. $failure" }
    throw "Installation failed; local settings restored. $failure"
}
Write-Host 'PulseBridge hooks enabled for this repository.'
