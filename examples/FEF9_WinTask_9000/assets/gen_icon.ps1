Add-Type -AssemblyName System.Drawing

$assetsDir = $PSScriptRoot
New-Item -ItemType Directory -Force -Path $assetsDir | Out-Null

function New-WinTaskPng([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    $pad = [Math]::Max(1, [int]($size * 0.06))
    $w = $size - ($pad * 2)
    $h = $size - ($pad * 2)
    $r = [int]($size * 0.22)

    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($pad, $pad, $r, $r, 180, 90)
    $path.AddArc($pad + $w - $r, $pad, $r, $r, 270, 90)
    $path.AddArc($pad + $w - $r, $pad + $h - $r, $r, $r, 0, 90)
    $path.AddArc($pad, $pad + $h - $r, $r, $r, 90, 90)
    $path.CloseFigure()

    # Obsidian dark gradient fill
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.Point 0, $pad),
        (New-Object System.Drawing.Point 0, ($pad + $h)),
        [System.Drawing.Color]::FromArgb(255, 22, 30, 46),
        [System.Drawing.Color]::FromArgb(255, 11, 14, 21)
    )
    $g.FillPath($brush, $path)

    # Electric cyan border
    $bw = [Math]::Max(1.2, $size * 0.055)
    $borderPen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 56, 189, 248)), $bw
    $g.DrawPath($borderPen, $path)

    # Subtle grid line
    $gridPen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(70, 56, 189, 248)), 1
    $gy = [int]($size * 0.56)
    $g.DrawLine($gridPen, ($pad + [int]($w * 0.14)), $gy, ($pad + [int]($w * 0.86)), $gy)

    # Crisp telemetry pulse waveform
    $pw = [Math]::Max(1.5, $size * 0.075)
    $pulsePen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 56, 189, 248)), $pw
    $pulsePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pulsePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pulsePen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round

    $pts = @(
        (New-Object System.Drawing.PointF ($size * 0.16), ($size * 0.56)),
        (New-Object System.Drawing.PointF ($size * 0.30), ($size * 0.56)),
        (New-Object System.Drawing.PointF ($size * 0.40), ($size * 0.24)),
        (New-Object System.Drawing.PointF ($size * 0.52), ($size * 0.74)),
        (New-Object System.Drawing.PointF ($size * 0.63), ($size * 0.38)),
        (New-Object System.Drawing.PointF ($size * 0.71), ($size * 0.56)),
        (New-Object System.Drawing.PointF ($size * 0.84), ($size * 0.56))
    )
    $g.DrawLines($pulsePen, $pts)

    # Top glowing amber dot accent
    $dr = [Math]::Max(2, [int]($size * 0.07))
    $dotBrush = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 16, 185, 129))
    $g.FillEllipse($dotBrush, ($size * 0.72), ($size * 0.20), ($dr * 2), ($dr * 2))

    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()

    $dotBrush.Dispose()
    $pulsePen.Dispose()
    $gridPen.Dispose()
    $borderPen.Dispose()
    $brush.Dispose()
    $path.Dispose()
    $g.Dispose()
    $bmp.Dispose()
    $ms.Dispose()
    return ,$bytes
}

$sizes = @(16, 32, 48, 64, 128, 256)
$images = @()
foreach ($s in $sizes) {
    $images += ,(New-WinTaskPng $s)
}

$icoPath = Join-Path $assetsDir "wintask9000.ico"
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)

# ICONDIR header
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]$sizes.Count)

$offset = 6 + (16 * $sizes.Count)
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $dim = if ($s -ge 256) { [byte]0 } else { [byte]$s }
    $data = $images[$i]
    $bw.Write($dim)
    $bw.Write($dim)
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$data.Length)
    $bw.Write([uint32]$offset)
    $offset += $data.Length
}

for ($i = 0; $i -lt $sizes.Count; $i++) {
    $bw.Write($images[$i])
}

$bw.Flush()
$bw.Close()
$fs.Close()
Write-Output "Generated $icoPath ($((Get-Item $icoPath).Length) bytes)"
