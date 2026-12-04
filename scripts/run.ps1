# Music Composer III — 一键运行：没有 release 构建就先构建，然后启动主机（自动打开浏览器）
param([int]$Port = 4317, [string]$Library = '', [switch]$NoBrowser, [switch]$Debug)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
$exe = if ($Debug) { Join-Path $root 'target\debug\music-composer-iii.exe' } else { Join-Path $root 'target\release\music-composer-iii.exe' }
if (-not (Test-Path $exe)) {
    if ($Debug) { Set-Location $root; cargo build } else { & (Join-Path $PSScriptRoot 'build.ps1') -SkipTests }
}
$args = @('serve', '--port', "$Port")
if ($Library) { $args += @('--library', $Library) }
if ($NoBrowser) { $args += '--no-browser' }
& $exe @args
