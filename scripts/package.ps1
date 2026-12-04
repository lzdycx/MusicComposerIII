# Music Composer III — 打包安装包
# 产出：output\MusicComposerIII-Setup-<版本>.exe（自解压安装程序，含程序 / 界面 / 全量音色库）
param(
    [switch]$SkipBuild,
    [string]$Version = '0.1.13'
)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

function Invoke-Cargo([string[]]$arguments, [string]$what) {
    & cmd /c ('cargo ' + ($arguments -join ' ') + ' 2>&1') | Select-Object -Last 8 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { throw "$what 失败（cargo 退出码 $LASTEXITCODE）" }
}

if (-not $SkipBuild) {
    Write-Host '==> cargo build --release'
    Invoke-Cargo @('build', '--release') '构建'
}

$stage = Join-Path $root 'target\setup-stage'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Write-Host '==> 复制程序 / 界面 / 音色库 / 图标'
Copy-Item (Join-Path $root 'target\release\music-composer-iii.exe') $stage -Force
Copy-Item (Join-Path $root 'target\release\music-composer-iii-app.exe') $stage -Force
# 界面文件直接从仓库复制（不依赖上一次 build 的 web 副本，避免带出旧版本）
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'web') | Out-Null
Copy-Item (Join-Path $root 'index.html') (Join-Path $stage 'web') -Force
foreach ($d in @('css', 'js')) {
    Copy-Item (Join-Path $root $d) (Join-Path $stage 'web') -Recurse -Force
}
if (-not (Test-Path (Join-Path $root 'resources\timbres\catalog.json'))) {
    throw '缺少音色库：resources\timbres\catalog.json（安装包需要全量音色库）'
}
Copy-Item (Join-Path $root 'resources\timbres') $stage -Recurse -Force
Copy-Item (Join-Path $root 'README.md') $stage -Force
Copy-Item (Join-Path $root 'assets\icon.ico') $stage -Force
Copy-Item (Join-Path $root 'docs\architecture.md') $stage -Force
$size = [math]::Round(((Get-ChildItem $stage -Recurse -File | Measure-Object -Sum Length).Sum / 1MB), 1)
Write-Host "    负载大小 $size MB / $((Get-ChildItem $stage -Recurse -File).Count) 个文件"

$output = Join-Path $root 'output'
New-Item -ItemType Directory -Force -Path $output | Out-Null
$installer = Join-Path $output "MusicComposerIII-Setup-$Version.exe"
if (Test-Path $installer) { Remove-Item $installer -Force }
Write-Host '==> 生成自解压安装包'
& (Join-Path $root 'target\release\music-composer-iii-setup.exe') --pack $stage --out $installer
if ($LASTEXITCODE -ne 0) { throw '打包失败' }

$file = Get-Item $installer
Write-Host ''
Write-Host ("安装包：{0}（{1:N1} MB）" -f $file.FullName, ($file.Length / 1MB))
Write-Host '安装：双击运行；静默安装：MusicComposerIII-Setup.exe --silent --no-launch'
Write-Host '默认安装到：%LOCALAPPDATA%\Programs\MusicComposerIII（开始菜单与桌面会建快捷方式）'
