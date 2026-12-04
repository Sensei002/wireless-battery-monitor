# Generates assets/app.ico (multi-size, uncompressed BMP entries up to 64 px
# and PNG entries for 128/256 px). Run from the repository root:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\make_icon.ps1
#
# Pass -Preview <png> to render a 256 px preview instead of writing the ico.
param(
    [string]$Out = "assets/app.ico",
    [string]$Preview = ""
)

Add-Type -AssemblyName System.Drawing

function New-RoundedPath([double]$x, [double]$y, [double]$w, [double]$h, [double]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2.0
    if ($d -gt $w) { $d = $w }
    if ($d -gt $h) { $d = $h }
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-IconBitmap([int]$sz) {
    $bmp = New-Object System.Drawing.Bitmap $sz, $sz, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $s = [double]$sz

    # rounded dark plate
    $path = New-RoundedPath ($s * 0.03) ($s * 0.03) ($s * 0.94) ($s * 0.94) ($s * 0.22)
    $plate = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 30, 31, 34))
    $g.FillPath($plate, $path)
    $rim = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 70, 74, 82)), ([single]($s * 0.035))
    $g.DrawPath($rim, $path)

    # battery cap
    $nub = New-RoundedPath ($s * 0.745) ($s * 0.435) ($s * 0.10) ($s * 0.13) ($s * 0.03)
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 242, 243, 245))
    $g.FillPath($white, $nub)

    # battery body
    $body = New-RoundedPath ($s * 0.20) ($s * 0.30) ($s * 0.545) ($s * 0.40) ($s * 0.10)
    $g.FillPath($white, $body)

    # inner well
    $well = New-RoundedPath ($s * 0.245) ($s * 0.345) ($s * 0.455) ($s * 0.31) ($s * 0.07)
    $dark = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 24, 25, 28))
    $g.FillPath($dark, $well)

    # charge level
    $fill = New-RoundedPath ($s * 0.245) ($s * 0.345) ($s * 0.30) ($s * 0.31) ($s * 0.07)
    $green = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 74, 222, 128))
    $g.FillPath($green, $fill)

    foreach ($o in @($plate, $rim, $white, $dark, $green, $body, $well, $fill, $nub, $path)) { $o.Dispose() }
    $g.Dispose()
    return $bmp
}

function Get-PngBytes([System.Drawing.Bitmap]$bmp) {
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()
    $ms.Dispose()
    return $bytes
}

function Get-DibBytes([System.Drawing.Bitmap]$bmp) {
    $w = $bmp.Width
    $h = $bmp.Height
    $rect = New-Object System.Drawing.Rectangle 0, 0, $w, $h
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $pixels = New-Object byte[] ($stride * $h)
    [void][System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $pixels, 0, $pixels.Length)
    $bmp.UnlockBits($data)
    $maskStride = [int][Math]::Ceiling($w / 8.0)
    $maskStride = [int]([Math]::Ceiling($maskStride / 4.0) * 4)
    $mask = New-Object byte[] ($maskStride * $h)
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([uint32]40)
    $bw.Write([int32]$w)
    $bw.Write([int32]($h * 2))
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]0)
    $bw.Write([uint32]0)
    $bw.Write([int32]0)
    $bw.Write([int32]0)
    $bw.Write([uint32]0)
    $bw.Write([uint32]0)
    for ($y = $h - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $stride; $x++) { $bw.Write($pixels[$y * $stride + $x]) }
    }
    $bw.Write($mask)
    $bw.Flush()
    $bytes = $ms.ToArray()
    $bw.Dispose()
    $ms.Dispose()
    return $bytes
}

if ($Preview -ne "") {
    $bmp = New-IconBitmap 256
    $bmp.Save($Preview, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    Write-Output "preview written to $Preview"
    return
}

$sizes = @(16, 24, 32, 48, 64, 128, 256)
$entries = @()
foreach ($sz in $sizes) {
    $bmp = New-IconBitmap $sz
    if ($sz -ge 128) { $bytes = Get-PngBytes $bmp } else { $bytes = Get-DibBytes $bmp }
    $bmp.Dispose()
    $entries += [pscustomobject]@{ Size = $sz; Bytes = $bytes }
}

$headerLen = 6 + 16 * $entries.Count
$offset = $headerLen
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]$entries.Count)
foreach ($e in $entries) {
    $bw.Write([byte]($e.Size % 256))
    $bw.Write([byte]($e.Size % 256))
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$e.Bytes.Length)
    $bw.Write([uint32]$offset)
    $offset += $e.Bytes.Length
}
foreach ($e in $entries) { $bw.Write([byte[]]$e.Bytes) }
$bw.Flush()
$all = $ms.ToArray()
$bw.Dispose()
$ms.Dispose()

$dir = Split-Path -Parent $Out
if ($dir -ne "" -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
[System.IO.File]::WriteAllBytes((Join-Path (Get-Location) $Out), $all)
Write-Output "wrote $Out ($($all.Length) bytes)"
