# Music Composer III — 全部验证：单元测试 + 插件测试 + 启动主机 + API / MCP / 界面端到端
param([string]$PlaywrightModules = 'D:\path\to\node_modules', [switch]$SkipUi)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
# cargo 的进度输出走 stderr，PowerShell 会包成 NativeCommandError；这里只按退出码判断
$ErrorActionPreference = 'Continue'
$fail = 0

Write-Host '==> cargo test'
cargo test 2>&1 | Select-String -Pattern 'test result|FAILED|panicked|^error' | ForEach-Object { Write-Host "    $_" }
if ($LASTEXITCODE -ne 0) { $fail++ }

Write-Host '==> 前端语法'
Get-ChildItem js\*.js | ForEach-Object { node --check $_.FullName; if ($LASTEXITCODE -ne 0) { Write-Host "    $($_.Name) 语法错误"; $fail++ } }
Write-Host '    ok'

Write-Host '==> 构建 debug 主机'
& cmd /c 'cargo build -p mc-host 2>&1' | Select-Object -Last 1 | ForEach-Object { Write-Host "    $_" }
if ($LASTEXITCODE -ne 0) { $fail++; throw '主机构建失败' }

$lib = Join-Path $env:TEMP "mc3-verify-$PID"
if (Test-Path $lib) { Remove-Item $lib -Recurse -Force }
Write-Host '==> 启动主机 :4317'
$proc = Start-Process -FilePath (Join-Path $root 'target\debug\music-composer-iii.exe') -ArgumentList @('serve', '--port', '4317', '--library', $lib, '--no-browser') -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 3
try {
    Write-Host '==> API 端到端'
    node scripts/verify-api.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }

    Write-Host '==> 音色库：音高图谱 / 导入 / 关于'
    node scripts/verify-timbres.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }

    Write-Host '==> MCP stdio'
    node scripts/verify-mcp.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }

    Write-Host '==> 大模型路由（mock）'
    node scripts/verify-llm.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }
node scripts/verify-stream.mjs			# 事件流（SSE）与实时贴谱

    Write-Host '==> 停止传播 / 无响应判定 / 思考强度'
    node scripts/verify-cancel.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }

    $token = (Get-Content (Join-Path $lib 'settings.json') -Raw | ConvertFrom-Json).gateway_token
    Write-Host '==> 插件桥接（含真实主机冒烟）'
    $env:MC3_TEST_HOST = 'http://127.0.0.1:4317'; $env:MC3_TEST_TOKEN = $token
    node --test plugin/dsh-music-composer-iii/tests/bridge-client.test.mjs 2>&1 | Select-String -Pattern '^ℹ (pass|fail)|not ok' | ForEach-Object { Write-Host "    $_" }
    if ($LASTEXITCODE -ne 0) { $fail++ }

    if (-not $SkipUi) {
        Write-Host '==> Playwright 界面端到端'
        $env:MC3_PLAYWRIGHT = $PlaywrightModules
        node scripts/verify-ui.mjs 2>&1 | ForEach-Object { Write-Host "    $_" }
        if ($LASTEXITCODE -ne 0) { $fail++ }
    }
} finally {
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    Remove-Item $lib -Recurse -Force -ErrorAction SilentlyContinue
}

if ($fail -eq 0) { Write-Host "`n全部验证通过 ✓" -ForegroundColor Green } else { Write-Host "`n$fail 组验证失败 ✗" -ForegroundColor Red; exit 1 }
