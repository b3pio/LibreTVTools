# Starts the release build with a scratch config folder and the DevTools port open, for smoke tests.
param(
    [string]$ConfigDir = (Join-Path ([IO.Path]::GetTempPath()) 'libre-tv-tools-smoke'),
    [int]$Port = 9361
)
$ErrorActionPreference = 'Stop'
$exe = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\src-tauri\target\release\LibreTVTools.exe'))
[IO.Directory]::CreateDirectory($ConfigDir) | Out-Null
$start = New-Object Diagnostics.ProcessStartInfo
$start.FileName = $exe
$start.UseShellExecute = $false
$start.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$Port"
$start.EnvironmentVariables['TVTOOLS_CONFIG_DIR'] = $ConfigDir
"started pid $([Diagnostics.Process]::Start($start).Id)"