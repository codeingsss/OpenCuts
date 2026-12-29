$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '../target/release/opencuts-desktop.exe'
$app = Start-Process -FilePath $exe -PassThru -WindowStyle Minimized -RedirectStandardError (Join-Path $PSScriptRoot "../target/ui.log")
try {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 100
        $app.Refresh()
    } until ($app.HasExited -or $app.MainWindowTitle -eq 'OpenCuts' -or $timer.Elapsed.TotalSeconds -gt 10)
    if ($app.HasExited -or !$app.Responding -or $app.MainWindowTitle -ne 'OpenCuts') { throw 'Editor unavailable' }
    Write-Output "Editor responding: $($app.Id)"
} finally {
    if (!$app.HasExited) { $app.Kill() }
    $app.Dispose()
}
