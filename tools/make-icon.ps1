$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$outDir = Join-Path $root 'src-tauri\icons'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

function New-Canvas([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    return @($bmp, $g)
}

function New-RoundedPath([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    if ($d -gt $w) { $d = $w }
    if ($d -gt $h) { $d = $h }
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Draw-Icon([int]$size) {
    $c = New-Canvas $size
    $bmp = $c[0]; $g = $c[1]
    $s = [single]$size

    $radius = [single]($s * 0.225)
    $path = New-RoundedPath 0 0 $s $s $radius
    if ($size -le 24) {
        $brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 88, 86, 214))
    } else {
        $p1 = New-Object System.Drawing.PointF([single]0, [single]0)
        $p2 = New-Object System.Drawing.PointF($s, $s)
        $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($p1, $p2, [System.Drawing.Color]::FromArgb(255, 109, 106, 247), [System.Drawing.Color]::FromArgb(255, 75, 73, 201))
    }
    $g.FillPath($brush, $path)

    $white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
    if ($size -le 32) {
        $cx = [single]($s * 0.42)
        $cy = [single]($s * 0.40)
        $cr = [single]($s * 0.265)
        $sw = [single]([Math]::Max($s * 0.095, 1.5))
    } else {
        $cx = [single]($s * 0.405)
        $cy = [single]($s * 0.405)
        $cr = [single]($s * 0.245)
        $sw = [single]([Math]::Max($s * 0.082, 1.5))
    }

    $pen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, $sw)
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawEllipse($pen, ($cx - $cr), ($cy - $cr), ($cr * 2), ($cr * 2))

    $hand = [single]($cr * 0.66)
    $g.DrawLine($pen, $cx, $cy, $cx, ($cy - $hand))
    $g.DrawLine($pen, $cx, $cy, ($cx + $hand * 0.86), ($cy + $hand * 0.34))

    if ($size -le 32) {
        $barW = [single]([Math]::Max($s * 0.085, 2.0))
        $gap = [single]($s * 0.030)
        $baseY = [single]($s * 0.845)
        $x0 = [single]($s * 0.555)
        $heights = @(0.12, 0.20, 0.28)
    } else {
        $barW = [single]([Math]::Max($s * 0.062, 1.6))
        $gap = [single]($s * 0.028)
        $baseY = [single]($s * 0.815)
        $x0 = [single]($s * 0.60)
        $heights = @(0.085, 0.145, 0.215)
    }
    for ($i = 0; $i -lt 3; $i++) {
        $h = [single]($s * $heights[$i])
        $x = [single]($x0 + $i * ($barW + $gap))
        $y = [single]($baseY - $h)
        $rr = [single]($barW / 2)
        if ($rr -gt ($h / 2)) { $rr = [single]($h / 2) }
        $bp = New-RoundedPath $x $y $barW $h $rr
        $g.FillPath($white, $bp)
        $bp.Dispose()
    }

    $g.Dispose()
    $pen.Dispose()
    $white.Dispose()
    $brush.Dispose()
    $path.Dispose()
    return $bmp
}

function Save-Png($bmp, [string]$path) {
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
}

# raw pixel bytes (BGRA, bottom-up) for BMP style icon entries
function Get-IconBmpBytes($bmp) {
    $size = $bmp.Width
    $rect = New-Object System.Drawing.Rectangle 0, 0, $size, $size
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $bytes = New-Object byte[] ($stride * $size)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
    $bmp.UnlockBits($data)

    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    # BITMAPINFOHEADER
    $bw.Write([uint32]40)
    $bw.Write([int32]$size)
    $bw.Write([int32]($size * 2))
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]0)
    $bw.Write([uint32]($stride * $size))
    $bw.Write([int32]0)
    $bw.Write([int32]0)
    $bw.Write([uint32]0)
    $bw.Write([uint32]0)
    # pixel data bottom-up
    for ($row = $size - 1; $row -ge 0; $row--) {
        $bw.Write($bytes, ($row * $stride), $size * 4)
    }
    # AND mask (all opaque)
    $maskStride = [int]([Math]::Floor(($size + 31) / 32) * 4)
    $mask = New-Object byte[] ($maskStride * $size)
    for ($row = 0; $row -lt $size; $row++) {
        $bw.Write($mask, ($row * $maskStride), $maskStride)
    }
    $bw.Flush()
    $out = $ms.ToArray()
    $bw.Dispose(); $ms.Dispose()
    return [byte[]]$out
}

function Get-PngBytes($bmp) {
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $out = $ms.ToArray()
    $ms.Dispose()
    return [byte[]]$out
}

$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$entries = @()
foreach ($size in $sizes) {
    $bmp = Draw-Icon $size
    if ($size -le 64) {
        $bytes = [byte[]](Get-IconBmpBytes $bmp)
        $entries += , @{ size = $size; kind = 'bmp'; bytes = $bytes }
    } else {
        $bytes = [byte[]](Get-PngBytes $bmp)
        $entries += , @{ size = $size; kind = 'png'; bytes = $bytes }
    }
    if ($size -in @(32, 64, 128, 256)) {
        Save-Png $bmp (Join-Path $outDir ("icon_{0}.png" -f $size))
    }
    if ($size -eq 32) { Save-Png $bmp (Join-Path $outDir '32x32.png') }
    if ($size -eq 128) { Save-Png $bmp (Join-Path $outDir '128x128.png') }
    if ($size -eq 256) { Save-Png $bmp (Join-Path $outDir '128x128@2x.png') }
    $bmp.Dispose()
}

# 512 png for tauri / store
$big = Draw-Icon 512
Save-Png $big (Join-Path $outDir 'icon.png')
$big.Dispose()

# assemble .ico
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$entries.Count)
$offset = 6 + 16 * $entries.Count
foreach ($e in $entries) {
    $size = $e.size
    $eb = [byte[]]$e.bytes
    $bw.Write([byte]($size % 256))
    $bw.Write([byte]($size % 256))
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$eb.Length)
    $bw.Write([uint32]$offset)
    $offset += $eb.Length
}
foreach ($e in $entries) { $bw.Write([byte[]]$e.bytes) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $outDir 'icon.ico'), $ms.ToArray())
$bw.Dispose(); $ms.Dispose()

# tray png 32
Copy-Item (Join-Path $outDir '32x32.png') (Join-Path $outDir 'tray.png') -Force

Write-Host ("icons written to " + $outDir)
Get-ChildItem $outDir | Select-Object Name, Length | Format-Table -AutoSize
