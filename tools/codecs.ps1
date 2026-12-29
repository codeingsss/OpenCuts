$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'OpenCuts'
$dest = Join-Path $root 'ffmpeg-9.1-essentials_build'
if (Test-Path -LiteralPath $dest) {
    foreach ($tool in 'ffmpeg','ffprobe','ffplay') {
        if (!(Test-Path -LiteralPath "$dest/bin/$tool.exe" -PathType Leaf)) { throw "Incomplete installation: $dest" }
    }
    return
}
[void][IO.Directory]::CreateDirectory($root)
$stage = Join-Path $root ([guid]::NewGuid().ToString())
[void][IO.Directory]::CreateDirectory($stage)
try {
    $archive = Join-Path $stage 'tools.zip'
    $url = 'https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip'
    & "$env:SystemRoot/System32/curl.exe" -fsSL --proto '=https' --max-time 600 --retry 2 -o $archive $url
    if ($LASTEXITCODE) { throw "Download failed ($LASTEXITCODE)" }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd') { throw 'Unexpected archive hash' }
    Expand-Archive -LiteralPath $archive -DestinationPath $stage
    $build = Join-Path $stage 'ffmpeg-9.1-essentials_build'
    foreach ($tool in 'ffmpeg','ffprobe','ffplay') {
        & "$build/bin/$tool.exe" -version
        if ($LASTEXITCODE) { throw "$tool failed" }
    }
    [IO.Directory]::Move($build, $dest)
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
