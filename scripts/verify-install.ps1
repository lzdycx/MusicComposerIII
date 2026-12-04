# Music Composer III — 安装程序端到端验证
# 静默安装到临时目录 → 检查文件 / 快捷方式 / 卸载信息 → 启动已安装的桌面程序 → 健康检查 → 卸载 → 清理
param(
    [string]$Installer = '',
    [string]$Library = '',
    [switch]$Keep
)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $Installer) {
    $Installer = (Get-ChildItem (Join-Path $root 'output') -Filter 'MusicComposerIII-Setup-*.exe' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
}
if (-not $Installer -or -not (Test-Path $Installer)) { throw '找不到安装包：请先运行 scripts\package.ps1' }

$target = Join-Path $env:TEMP ('mc3-installed-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
if (-not $Library) { $Library = Join-Path $env:TEMP ('mc3-installed-lib-' + [Guid]::NewGuid().ToString('N').Substring(0, 8)) }
$fail = 0
function Check([bool]$ok, [string]$label) {
    if ($ok) { Write-Host "  ✓ $label" } else { Write-Host "  ✗ $label"; $script:fail++ }
}

Write-Host "安装包：$Installer"
Write-Host "安装到：$target"

Write-Host '==> 静默安装'
$sw = [Diagnostics.Stopwatch]::StartNew()
& $Installer --silent --dir $target --no-launch 2>&1 | ForEach-Object { Write-Host "    $_" }
$sw.Stop()
$code = $LASTEXITCODE
Check ($code -eq 0) ("安装退出码 $code（$($sw.Elapsed.TotalSeconds.ToString('F1')) 秒）")

Check (Test-Path (Join-Path $target 'music-composer-iii-app.exe')) '窗口版程序已安装'
Check (Test-Path (Join-Path $target 'music-composer-iii.exe')) '命令行版程序已安装'
Check (Test-Path (Join-Path $target 'web\index.html')) '界面文件已安装'
Check (Test-Path (Join-Path $target 'timbres\catalog.json')) '全量音色库已安装'
$catalog = Get-Content (Join-Path $target 'timbres\catalog.json') -Raw -Encoding UTF8 | ConvertFrom-Json
Check ($catalog.instruments.Count -ge 600) ("音色库 $($catalog.instruments.Count) 个音色")
$files = (Get-ChildItem $target -Recurse -File | Measure-Object).Count
Check ($files -gt 2000) "共 $files 个文件"

$lnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Music Composer III.lnk'
Check (Test-Path $lnk) '开始菜单快捷方式已创建'
if (Test-Path $lnk) {
    $sh = New-Object -ComObject WScript.Shell
    $s = $sh.CreateShortcut($lnk)
    Check ($s.TargetPath -like '*music-composer-iii-app.exe') "快捷方式指向窗口版：$(Split-Path -Leaf $s.TargetPath)"
    Check ($s.IconLocation -like '*icon.ico*') "快捷方式使用高清图标：$(Split-Path -Leaf $s.IconLocation)"
}
Check (Test-Path (Join-Path $target 'icon.ico')) '安装目录含多尺寸 icon.ico'
Add-Type -AssemblyName System.Drawing
$exeIcon = [System.Drawing.Icon]::ExtractAssociatedIcon((Join-Path $target 'music-composer-iii-app.exe'))
Check ($null -ne $exeIcon) "可执行文件内嵌图标 $($exeIcon.Width)×$($exeIcon.Height)"
$icoBytes = [IO.File]::ReadAllBytes((Join-Path $target 'icon.ico'))
$icoSizes = [BitConverter]::ToUInt16($icoBytes, 4)
Check ($icoSizes -ge 5) "icon.ico 含 $icoSizes 个尺寸（16 / 24 / 32 / 48 / 64 / 128 / 256）"
$reg = reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MusicComposerIII' 2>&1 | Out-String
Check ($reg -match 'DisplayName' -and $reg -match 'UninstallString') '已写入「设置 → 应用」卸载信息'
Check ($reg -match 'icon\.ico') '卸载信息里的图标指向 icon.ico'

Write-Host '==> 启动已安装的桌面程序'
$exe = Join-Path $target 'music-composer-iii-app.exe'
$proc = Start-Process -FilePath $exe -ArgumentList @('--library', $Library) -PassThru
$port = 0
for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 250
    $conn = Get-NetTCPConnection -OwningProcess $proc.Id -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($conn) { $port = $conn.LocalPort; break }
}
Check ($port -gt 0) "主线程已在端口 $port 提供服务"
if ($port -gt 0) {
    try {
        $h = Invoke-RestMethod "http://127.0.0.1:$port/health" -TimeoutSec 3
        Check ($h.ok -eq $true) ("健康检查：" + $h.name + ' ' + $h.version)
        $t = Invoke-RestMethod "http://127.0.0.1:$port/api/timbres?limit=1" -TimeoutSec 5
        Check ($t.total -ge 600) ("已安装程序读到 $($t.total) 个音色")
    } catch { Check $false "健康检查失败：$($_.Exception.Message)" }
}
$webview = (Get-Process -Name msedgewebview2 -ErrorAction SilentlyContinue | Measure-Object).Count
Check ($webview -ge 1) "WebView2 窗口进程 $webview 个"
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800

Write-Host '==> 静默卸载'
& $Installer --uninstall --silent --dir $target 2>&1 | ForEach-Object { Write-Host "    $_" }
Start-Sleep -Milliseconds 500
Check (-not (Test-Path $target)) '安装目录已删除'
Check (-not (Test-Path $lnk)) '开始菜单快捷方式已删除'
$reg2 = reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MusicComposerIII' 2>&1 | Out-String
Check ($reg2 -match '找不到' -or $reg2 -notmatch 'DisplayName') '卸载信息已清除'

if (-not $Keep) {
    Remove-Item $Library -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $target -Recurse -Force -ErrorAction SilentlyContinue
}

if ($fail -eq 0) { Write-Host "`n安装程序验证全部通过 ✓" -ForegroundColor Green } else { Write-Host "`n$fail 项失败 ✗" -ForegroundColor Red; exit 1 }
