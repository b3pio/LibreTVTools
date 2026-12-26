# Builds both Windows downloads into release\: the installer and a portable exe.
# The portable one goes first so that target\release ends up holding the normal build.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$version = ([IO.File]::ReadAllText("$root\package.json") | ConvertFrom-Json).version
$out = Join-Path $root 'release'
[IO.Directory]::CreateDirectory($out) | Out-Null
Push-Location -LiteralPath $root
try {
    cmd /c "pnpm tauri build --no-bundle --features portable 2>&1"
    if ($LASTEXITCODE) { throw 'portable build failed' }
    [IO.File]::Copy("$root\src-tauri\target\release\LibreTVTools.exe", "$out\LibreTVTools-$version-portable.exe", $true)
    cmd /c "pnpm tauri build 2>&1"
    if ($LASTEXITCODE) { throw 'installer build failed' }
    [IO.File]::Copy("$root\src-tauri\target\release\bundle\nsis\Libre TV Tools_${version}_x64-setup.exe", "$out\LibreTVTools-$version-setup.exe", $true)
} finally {
    Pop-Location
}
[IO.Directory]::GetFiles($out) | ForEach-Object { '{0}  {1:N1} MB' -f [IO.Path]::GetFileName($_), ((New-Object IO.FileInfo $_).Length / 1MB) }
