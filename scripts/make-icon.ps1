# Music Composer III — 生成应用图标（多尺寸 .ico + 预览 PNG + 窗口图标 RGBA）
# 设计：渐变圆角方块（靛蓝 → 紫）+ 白色八分音符（带投影与描边加粗），小尺寸也清晰。
param(
    [string]$OutDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'assets')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$S = 1024
$bmp = New-Object System.Drawing.Bitmap($S, $S, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAlias
$g.Clear([System.Drawing.Color]::Transparent)

# ---------- 圆角方块背景 ----------
$r = [int]($S * 0.235)
$rect = New-Object System.Drawing.Rectangle(0, 0, $S, $S)
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$d = $r * 2
$path.AddArc(0, 0, $d, $d, 180, 90)
$path.AddArc($S - $d, 0, $d, $d, 270, 90)
$path.AddArc($S - $d, $S - $d, $d, $d, 0, 90)
$path.AddArc(0, $S - $d, $d, $d, 90, 90)
$path.CloseFigure()

$c1 = [System.Drawing.Color]::FromArgb(255, 92, 110, 255)   # 靛蓝
$c2 = [System.Drawing.Color]::FromArgb(255, 150, 84, 255)   # 紫
$brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, $c1, $c2, 48.0)
$blend = New-Object System.Drawing.Drawing2D.ColorBlend(3)
$blend.Colors = @(
    [System.Drawing.Color]::FromArgb(255, 76, 96, 250),
    [System.Drawing.Color]::FromArgb(255, 110, 139, 255),
    [System.Drawing.Color]::FromArgb(255, 158, 92, 255)
)
$blend.Positions = @(0.0, 0.52, 1.0)
$brush.InterpolationColors = $blend
$g.FillPath($brush, $path)

# ---------- 八分音符 ----------
$family = New-Object System.Drawing.FontFamily('Segoe UI Symbol')
$em = [single]($S * 0.86)
# 用 AddString 取得字形轮廓，便于居中、描边与投影
$gp = New-Object System.Drawing.Drawing2D.GraphicsPath
$fmt = New-Object System.Drawing.StringFormat
$fmt.Alignment = [System.Drawing.StringAlignment]::Near
$fmt.LineAlignment = [System.Drawing.StringAlignment]::Near
$gp.AddString('♪', $family, [int][System.Drawing.FontStyle]::Regular, $em, (New-Object System.Drawing.PointF(0, 0)), $fmt)
$bounds = $gp.GetBounds()
# 缩放到目标高度并居中（两遍：先缩放，再按实际包围盒对齐中心）
$targetH = $S * 0.60
$scale = $targetH / $bounds.Height
$mtx = New-Object System.Drawing.Drawing2D.Matrix
$mtx.Translate(-($bounds.X + $bounds.Width / 2), -($bounds.Y + $bounds.Height / 2))
$mtx.Scale($scale, $scale)
$gp.Transform($mtx)
$b2 = $gp.GetBounds()
$fix = New-Object System.Drawing.Drawing2D.Matrix
$fix.Translate($S / 2.0 - ($b2.X + $b2.Width / 2), $S / 2.0 - ($b2.Y + $b2.Height / 2) - $S * 0.005)
$gp.Transform($fix)

# 音符后的柔光（让白色音符从背景里浮起来）
$halo = New-Object System.Drawing.Drawing2D.GraphicsPath
$halo.AddEllipse([int]($S * 0.16), [int]($S * 0.16), [int]($S * 0.68), [int]($S * 0.68))
$haloBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($halo)
$haloBrush.CenterColor = [System.Drawing.Color]::FromArgb(46, 255, 255, 255)
$haloBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 255, 255, 255))
$g.FillPath($haloBrush, $halo)

# 投影
$shadow = $gp.Clone()
$sm = New-Object System.Drawing.Drawing2D.Matrix
$sm.Translate(0, $S * 0.020)
$shadow.Transform($sm)
$shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(80, 26, 18, 62))
$g.FillPath($shadowBrush, $shadow)

# 白色音符 + 同色描边（加粗，保证 16px 仍清晰）
$white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
$g.FillPath($white, $gp)
$pen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, [single]($S * 0.016))
$pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
$g.DrawPath($pen, $gp)

# ---------- 导出 ----------
# 小尺寸用 BMP(DIB) 条目（兼容一切读取方，含 System.Drawing / 资源编译器），128/256 用 PNG（体积小）
$sizes = @(256, 128, 64, 48, 32, 24, 16)
$blobs = @{}
foreach ($sz in $sizes) {
    $small = New-Object System.Drawing.Bitmap($sz, $sz, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $sg = [System.Drawing.Graphics]::FromImage($small)
    $sg.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $sg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $sg.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $sg.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $sg.Clear([System.Drawing.Color]::Transparent)
    $sg.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $sz, $sz)))
    $sg.Dispose()
    if ($true) {
        # DIB：BITMAPINFOHEADER（高度翻倍）+ 自下而上的 BGRA + 全 0 的 AND 掩码
        $ms = New-Object System.IO.MemoryStream
        $bw2 = New-Object System.IO.BinaryWriter($ms)
        $bw2.Write([UInt32]40); $bw2.Write([Int32]$sz); $bw2.Write([Int32]($sz * 2))
        $bw2.Write([UInt16]1); $bw2.Write([UInt16]32); $bw2.Write([UInt32]0)
        $bw2.Write([UInt32]($sz * $sz * 4)); $bw2.Write([Int32]0); $bw2.Write([Int32]0)
        $bw2.Write([UInt32]0); $bw2.Write([UInt32]0)
        for ($y = $sz - 1; $y -ge 0; $y--) {
            for ($x = 0; $x -lt $sz; $x++) {
                $c = $small.GetPixel($x, $y)
                $bw2.Write($c.B); $bw2.Write($c.G); $bw2.Write($c.R); $bw2.Write($c.A)
            }
        }
        $maskRow = [int][math]::Ceiling($sz / 32.0) * 4
        $bw2.Write((New-Object byte[] ($maskRow * $sz)))
        $bw2.Flush()
        $blobs[$sz] = $ms.ToArray()
        $bw2.Dispose(); $ms.Dispose()
    } else {
        $ms = New-Object System.IO.MemoryStream
        $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $blobs[$sz] = $ms.ToArray()
        $ms.Dispose()
    }
    $small.Dispose()
}
$preview = Join-Path $OutDir 'icon-256.png'
[IO.File]::WriteAllBytes($preview, $blobs[256])

# ICO
$icoPath = Join-Path $OutDir 'icon.ico'
$fs = [IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($sz in $sizes) {
    $data = $blobs[$sz]
    $dim = if ($sz -ge 256) { 0 } else { $sz }
    $bw.Write([Byte]$dim); $bw.Write([Byte]$dim)
    $bw.Write([Byte]0); $bw.Write([Byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$data.Length); $bw.Write([UInt32]$offset)
    $offset += $data.Length
}
foreach ($sz in $sizes) { $bw.Write($blobs[$sz]) }
$bw.Flush(); $bw.Dispose(); $fs.Dispose()

# 窗口图标（tao Icon::from_rgba 需要原始 RGBA）
$w = 64
$wb = New-Object System.Drawing.Bitmap($w, $w, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$wg = [System.Drawing.Graphics]::FromImage($wb)
$wg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$wg.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
$wg.Clear([System.Drawing.Color]::Transparent)
$wg.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $w, $w)))
$wg.Dispose()
$rgba = New-Object byte[] ($w * $w * 4)
for ($y = 0; $y -lt $w; $y++) {
    for ($x = 0; $x -lt $w; $x++) {
        $c = $wb.GetPixel($x, $y)
        $i = ($y * $w + $x) * 4
        $rgba[$i] = $c.R; $rgba[$i + 1] = $c.G; $rgba[$i + 2] = $c.B; $rgba[$i + 3] = $c.A
    }
}
[IO.File]::WriteAllBytes((Join-Path $OutDir 'icon-64.rgba'), $rgba)
$wb.Dispose()
$g.Dispose(); $bmp.Dispose()

"图标已生成：$icoPath（{0:N1} KB，{1} 个尺寸）" -f ((Get-Item $icoPath).Length / 1KB), $sizes.Count
Get-ChildItem $OutDir | Select-Object Name, @{n = 'KB'; e = { [math]::Round($_.Length / 1KB, 1) } }
