# Builds the on-device helper into src-tauri/crates/tvcore/assets/helper.dex.jar.
# Only needed after changing helper/src; the built file is committed.
param([string]$Sdk = $env:ANDROID_HOME, [string]$Api = 'android-36', [string]$BuildTools = '36.0.0')
$ErrorActionPreference = 'Stop'
$work = Join-Path ([IO.Path]::GetTempPath()) "tvtools-helper-$PID"
[IO.Directory]::CreateDirectory("$work\classes") | Out-Null
try {
    [IO.File]::Copy("$PSScriptRoot\src\tvtools\Main.java", "$work\Main.java")
    & javac --release 8 -Xlint:-options -classpath "$Sdk\platforms\$Api\android.jar" -d "$work\classes" "$work\Main.java"
    if ($LASTEXITCODE) { throw 'javac failed' }
    $classes = [IO.Directory]::GetFiles("$work\classes\tvtools", '*.class')
    & "$Sdk\build-tools\$BuildTools\d8.bat" --release --min-api 21 --lib "$Sdk\platforms\$Api\android.jar" --output "$work\helper.jar" $classes
    if ($LASTEXITCODE) { throw 'd8 failed' }
    $target = [IO.Path]::GetFullPath("$PSScriptRoot\..\src-tauri\crates\tvcore\assets\helper.dex.jar")
    [IO.File]::Copy("$work\helper.jar", $target, $true)
    "built $target ($((New-Object IO.FileInfo $target).Length) bytes)"
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
