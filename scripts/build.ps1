# Music Composer III — 构建：cargo release + 把界面文件复制到 exe 旁的 web/ 目录
# 注意：原生程序（cargo）向 stderr 写进度时，PowerShell 在 $ErrorActionPreference='Stop' 下会当成错误，
#       所以这里统一用 $LASTEXITCODE 判断成败，并把 2>&1 用 Out-String 展开。
param([switch]$SkipTests)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw '未找到 cargo：请先安装 Rust（rustup，默认主机 x86_64-pc-windows-gnu 可用本机 MinGW 链接）'
}

function Invoke-Cargo([string[]]$arguments, [string]$what) {
    # 通过 cmd 合并 stderr，避免 PowerShell 把 cargo 的进度输出当成 NativeCommandError
    $line = 'cargo ' + ($arguments -join ' ') + ' 2>&1'
    & cmd /c $line | Select-Object -Last 12 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { throw "$what 失败（cargo 退出码 $LASTEXITCODE）" }
}

if (-not $SkipTests) {
    Write-Host '==> cargo test'
    Invoke-Cargo @('test') '单元测试'
    Write-Host '    单元测试通过'
}

if (-not (Test-Path (Join-Path $root 'assets\icon.ico'))) {
    Write-Host '==> 生成应用图标'
    & (Join-Path $root 'scripts\make-icon.ps1') | Out-Null
}
Write-Host '==> cargo build --release'
Invoke-Cargo @('build', '--release') '构建'

$web = Join-Path $root 'target\release\web'
New-Item -ItemType Directory -Force -Path $web | Out-Null
Copy-Item (Join-Path $root 'index.html') $web -Force
foreach ($d in @('css', 'js')) {
    Remove-Item (Join-Path $web $d) -Recurse -Force -ErrorAction SilentlyContinue
    Copy-Item (Join-Path $root $d) $web -Recurse -Force
}
$exe = Join-Path $root 'target\release\music-composer-iii.exe'
Write-Host ''
Write-Host "构建完成：$exe"
Write-Host "界面副本：$web（exe 优先使用自己旁边的 web/，因此可脱离仓库运行）"
Write-Host "运行：.\target\release\music-composer-iii.exe serve   （界面 http://127.0.0.1:4317，资料库 %APPDATA%\music-composer-iii\library）"
Write-Host "分发：复制 music-composer-iii.exe 与 web\ 整个目录即可。"
