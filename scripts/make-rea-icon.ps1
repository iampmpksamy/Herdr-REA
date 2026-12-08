# Herdr REA: draws the app's own icon (a distinct mark, not the Herdr logo).
# Writes assets/icons/herdr-rea.ico (16..256 px), assets/icons/herdr-rea.png (256 px)
# and defaults/frame/welcome/rea.png (64 px, shown in the sidebar and welcome screen).
# Windows only (System.Drawing). Run from app/: pwsh -File scripts/make-rea-icon.ps1
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot

function New-ReaBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'; $g.Clear([System.Drawing.Color]::Transparent)
    $r = [single]($size * 0.22); $s = [single]$size
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc(0, 0, 2*$r, 2*$r, 180, 90); $path.AddArc($s-2*$r-1, 0, 2*$r, 2*$r, 270, 90)
    $path.AddArc($s-2*$r-1, $s-2*$r-1, 2*$r, 2*$r, 0, 90); $path.AddArc(0, $s-2*$r-1, 2*$r, 2*$r, 90, 90); $path.CloseFigure()
    $rect = New-Object System.Drawing.RectangleF 0, 0, $s, $s
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, ([System.Drawing.Color]::FromArgb(255, 38, 166, 154)), ([System.Drawing.Color]::FromArgb(255, 21, 94, 117)), 45.0
    $g.FillPath($grad, $path)
    # A terminal prompt chevron and an underscore cursor: ">_"
    $w = [single][Math]::Max(1.5, $size * 0.085)
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), $w
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
    $g.DrawLines($pen, [System.Drawing.PointF[]]@((New-Object System.Drawing.PointF ($s*0.26), ($s*0.30)), (New-Object System.Drawing.PointF ($s*0.46), ($s*0.50)), (New-Object System.Drawing.PointF ($s*0.26), ($s*0.70))))
    $g.DrawLine($pen, ($s*0.54), ($s*0.70), ($s*0.76), ($s*0.70))
    $g.Dispose(); return $bmp
}

function Save-Png($bmp, $file) { New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null; $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png) }

Save-Png (New-ReaBitmap 256) (Join-Path $root 'assets/icons/herdr-rea.png')  # name-check: keep (the 0.8.0 icon; 0.9.0 icons come from scripts/m09-s6-brand-icons.py)
Save-Png (New-ReaBitmap 64) (Join-Path $root 'defaults/frame/welcome/rea.png')

# ICO with PNG-compressed entries (Windows Vista+ reads these).
$sizes = 16, 24, 32, 48, 64, 128, 256
$pngs = foreach ($sz in $sizes) { $ms = New-Object IO.MemoryStream; (New-ReaBitmap $sz).Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); ,($ms.ToArray()) }
$out = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $out
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]; $len = $pngs[$i].Length
    $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz }))); $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz })))
    $bw.Write([byte]0); $bw.Write([byte]0); $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$len); $bw.Write([uint32]$offset); $offset += $len
}
foreach ($p in $pngs) { $bw.Write($p) }
[IO.File]::WriteAllBytes((Join-Path $root 'assets/icons/herdr-rea.ico'), $out.ToArray())  # name-check: keep (the 0.8.0 icon; 0.9.0 icons come from scripts/m09-s6-brand-icons.py)
"icons written"
