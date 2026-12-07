# 生成 Windows 安装向导（NSIS）使用的两张位图。
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/gen-installer-assets.ps1
#
# NSIS 只接受未压缩的 8/24 位 BMP（带 alpha 的 32 位 BMP 会被 makensis 拒绝），
# 且尺寸必须精确：头部 150x57，欢迎页/完成页侧栏 164x314。
# 位图不参与多语言，因此图内文字只用品牌名与 ASCII，中文文案放在 hooks.nsh。

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$iconPath = Join-Path $root 'src-tauri/icons/128x128.png'
$outDir = Join-Path $root 'src-tauri/installer'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

# 与应用内 token 对齐（src/App.css）
function FromHex([string]$hex) {
  $h = $hex.TrimStart('#')
  [System.Drawing.Color]::FromArgb(
    [Convert]::ToInt32($h.Substring(0, 2), 16),
    [Convert]::ToInt32($h.Substring(2, 2), 16),
    [Convert]::ToInt32($h.Substring(4, 2), 16))
}
$accent = FromHex '#4a6cf7'
$accentSoft = FromHex '#6d8dff'
$ink = FromHex '#1f2933'
$muted = FromHex '#5f6b7a'
$panelDark = FromHex '#0a0d12'
$panelDark2 = FromHex '#141926'
$panelMuted = FromHex '#8b98ab'

$logo = [System.Drawing.Image]::FromFile($iconPath)

function New-Bitmap([int]$w, [int]$h) {
  $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAlias
  return @($bmp, $g)
}

function Draw-Logo($g, [int]$x, [int]$y, [int]$size) {
  $g.DrawImage($logo, $x, $y, $size, $size)
}

# 左上到右下的线性渐变填充
function Fill-Gradient($g, [System.Drawing.RectangleF]$rect, $c1, $c2) {
  $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, $c1, $c2, 45.0)
  $g.FillRectangle($br, $rect)
  $br.Dispose()
}

$centered = New-Object System.Drawing.StringFormat
$centered.Alignment = [System.Drawing.StringAlignment]::Center

# ---------- header.bmp 150x57 ----------
$hw, $hh = 150, 57
$p = New-Bitmap $hw $hh
$bmp, $g = $p[0], $p[1]
$g.Clear([System.Drawing.Color]::White)
Draw-Logo $g 6 12 34
$g.FillRectangle((New-Object System.Drawing.SolidBrush($accent)), 45, 12, 2, 33)

$fName = New-Object System.Drawing.Font('Segoe UI Semibold', 13.0, [System.Drawing.FontStyle]::Bold)
$fCap = New-Object System.Drawing.Font('Segoe UI', 8.0, [System.Drawing.FontStyle]::Regular)
$bInk = New-Object System.Drawing.SolidBrush($ink)
$bMuted = New-Object System.Drawing.SolidBrush($muted)

$nameSize = $g.MeasureString('buffTerm', $fName)
$capSize = $g.MeasureString('SSH · SFTP · AI', $fCap)
Write-Host ("header: wordmark {0:N1}px, caption {1:N1}px, right edge {2:N1}px (limit {3})" -f $nameSize.Width, $capSize.Width, (51 + $capSize.Width), $hw)
$g.DrawString('buffTerm', $fName, $bInk, 51.0, 10.0)
$g.DrawString('SSH · SFTP · AI', $fCap, $bMuted, 51.0, 30.0)

$headerPath = Join-Path $outDir 'header.bmp'
$bmp.Save($headerPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
$g.Dispose(); $bmp.Dispose()

# ---------- sidebar.bmp 164x314 ----------
$sw, $sh = 164, 314
$p = New-Bitmap $sw $sh
$bmp, $g = $p[0], $p[1]
Fill-Gradient $g ([System.Drawing.RectangleF]::new(0, 0, $sw, $sh)) $panelDark $panelDark2

# 品牌色光晕：两枚低透明度圆，压住纯黑的呆板
$glow1 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(46, $accent.R, $accent.G, $accent.B))
$g.FillEllipse($glow1, -60.0, -40.0, 200.0, 200.0)
$glow2 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(30, $accentSoft.R, $accentSoft.G, $accentSoft.B))
$g.FillEllipse($glow2, 40.0, 230.0, 190.0, 190.0)
$glow1.Dispose(); $glow2.Dispose()

Draw-Logo $g 46 40 72

$fTitle = New-Object System.Drawing.Font('Segoe UI', 20.0, [System.Drawing.FontStyle]::Bold)
$fTag = New-Object System.Drawing.Font('Segoe UI', 9.0, [System.Drawing.FontStyle]::Regular)
$bWhite = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
$bDim = New-Object System.Drawing.SolidBrush($panelMuted)
$bRule = New-Object System.Drawing.Pen($accent, 2.0)

$g.DrawString('buffTerm', $fTitle, $bWhite, (New-Object System.Drawing.RectangleF(0, 124, $sw, 32)), $centered)
$g.DrawLine($bRule, 46.0, 166.0, 118.0, 166.0)
$tagSize = $g.MeasureString('SSH · SFTP · AI AGENT', $fTag)
Write-Host ("sidebar: title {0:N1}px, tagline {1:N1}px (limit {2})" -f $g.MeasureString('buffTerm', $fTitle).Width, $tagSize.Width, $sw)
$g.DrawString('SSH · SFTP · AI AGENT', $fTag, $bDim, (New-Object System.Drawing.RectangleF(0, 174, $sw, 18)), $centered)

$g.DrawString('buffterm.com', $fTag, (New-Object System.Drawing.SolidBrush($accentSoft)), (New-Object System.Drawing.RectangleF(0, 284, $sw, 18)), $centered)

$sidebarPath = Join-Path $outDir 'sidebar.bmp'
$bmp.Save($sidebarPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
$g.Dispose(); $bmp.Dispose()

$fName.Dispose(); $fCap.Dispose(); $fTitle.Dispose(); $fTag.Dispose()
$bInk.Dispose(); $bMuted.Dispose(); $bWhite.Dispose(); $bDim.Dispose(); $bRule.Dispose()
$logo.Dispose()

# 校验：makensis 要求 8/24 位未压缩 BMP，尺寸必须与 MUI2 常量一致
foreach ($f in @($headerPath, $sidebarPath)) {
  $b = [System.IO.File]::ReadAllBytes($f)
  $bpp = [BitConverter]::ToUInt16($b, 28)
  $w = [BitConverter]::ToInt32($b, 18)
  $h = [BitConverter]::ToInt32($b, 22)
  $compress = [BitConverter]::ToInt32($b, 30)
  Write-Host ("{0}: {1}x{2}, {3}bpp, compression={4}" -f (Split-Path $f -Leaf), $w, $h, $bpp, $compress)
  if ($bpp -ne 24 -or $compress -ne 0) { throw "$f 不是未压缩 24 位 BMP" }
}
Write-Host 'installer assets ok'
