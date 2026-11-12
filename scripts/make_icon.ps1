<#
.SYNOPSIS
    Converts assets/logo.jpg into a multi-resolution Windows icon (assets/rustforge.ico).

.DESCRIPTION
    Windows icons are containers holding one image per size. This script
    renders the official RustForge logo at every size Explorer, the task bar
    and the Start menu ask for, lifts the black background of the source JPEG
    into an alpha channel so the icon sits cleanly on any desktop theme, and
    packs the result into a single .ico file.

    The icon is committed to the repository so that the Windows build never
    depends on this script; re-run it only when the logo changes:

        powershell -ExecutionPolicy Bypass -File scripts/make_icon.ps1

.PARAMETER Source
    Path of the source JPEG. Defaults to assets/logo.jpg.

.PARAMETER Output
    Path of the generated icon. Defaults to assets/rustforge.ico.
#>
[CmdletBinding()]
param(
    [string]$Source,
    [string]$Output
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Source)) {
    $Source = Join-Path $repoRoot "assets\logo.jpg"
}
if ([string]::IsNullOrWhiteSpace($Output)) {
    $Output = Join-Path $repoRoot "assets\rustforge.ico"
}

$Source = [System.IO.Path]::GetFullPath($Source)
$Output = [System.IO.Path]::GetFullPath($Output)
if (-not (Test-Path $Source)) {
    throw "source image not found: $Source"
}

# Sizes Windows asks for: menu, title bar, small icons, large icons and the
# 256 pixel Explorer thumbnail.
$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)

# Convert a 32bpp ARGB bitmap into an icon DIB frame: a BITMAPINFOHEADER
# whose height covers both the colour bitmap and the AND mask, the colour
# bitmap stored bottom-up as BGRA, and the (fully opaque) 1bpp AND mask.
function ConvertTo-DibFrame {
    param([System.Drawing.Bitmap]$Bitmap)

    $width = $Bitmap.Width
    $height = $Bitmap.Height

    $xorBytes = $width * $height * 4
    $maskStride = [int]([Math]::Ceiling($width / 32.0) * 4)
    $maskBytes = $maskStride * $height

    $frame = New-Object byte[] (40 + $xorBytes + $maskBytes)
    $writer = [System.IO.BinaryWriter]::new([System.IO.MemoryStream]::new($frame))

    # BITMAPINFOHEADER
    $writer.Write([UInt32]40)          # biSize
    $writer.Write([Int32]$width)       # biWidth
    $writer.Write([Int32]($height * 2))# biHeight (colour bitmap + AND mask)
    $writer.Write([UInt16]1)           # biPlanes
    $writer.Write([UInt16]32)          # biBitCount
    $writer.Write([UInt32]0)           # biCompression: BI_RGB
    $writer.Write([UInt32]$xorBytes)   # biSizeImage
    $writer.Write([Int32]0)            # biXPelsPerMeter
    $writer.Write([Int32]0)            # biYPelsPerMeter
    $writer.Write([UInt32]0)           # biClrUsed
    $writer.Write([UInt32]0)           # biClrImportant

    # Colour bitmap, bottom-up, BGRA.
    for ($y = $height - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $width; $x++) {
            $pixel = $Bitmap.GetPixel($x, $y)
            $writer.Write([Byte]$pixel.B)
            $writer.Write([Byte]$pixel.G)
            $writer.Write([Byte]$pixel.R)
            $writer.Write([Byte]$pixel.A)
        }
    }

    # AND mask: every bit zero, meaning the alpha channel decides visibility.
    for ($i = 0; $i -lt $maskBytes; $i++) {
        $writer.Write([Byte]0)
    }

    $writer.Flush()
    $writer.Dispose()
    return $frame
}

$logo = [System.Drawing.Image]::FromFile($Source)
Write-Host "source : $Source ($($logo.Width)x$($logo.Height))"

$entries = @()

foreach ($size in $sizes) {
    # Render the logo into a transparent 32bpp surface at the target size.
    $bitmap = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([System.Drawing.Color]::Transparent)
    $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $graphics.DrawImage($logo, 0, 0, $size, $size)
    $graphics.Dispose()

    # Lift the black background into transparency. The logo is white on black,
    # so a narrow luminance ramp keeps the solid shape fully opaque while the
    # anti-aliased rim (and the JPEG ringing around it) fades out smoothly.
    $low = 16
    $high = 56
    for ($y = 0; $y -lt $size; $y++) {
        for ($x = 0; $x -lt $size; $x++) {
            $pixel = $bitmap.GetPixel($x, $y)
            $luminance = (0.299 * $pixel.R) + (0.587 * $pixel.G) + (0.114 * $pixel.B)

            if ($luminance -le $low) {
                $alpha = 0
            } elseif ($luminance -ge $high) {
                $alpha = 255
            } else {
                $alpha = [int][Math]::Round((($luminance - $low) / ($high - $low)) * 255)
            }
            $bitmap.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($alpha, $pixel.R, $pixel.G, $pixel.B))
        }
    }

    # Encode the frame.
    #
    # Sizes up to 128 px are stored as classic DIB frames (a 32bpp XOR bitmap
    # plus an AND mask), which every Windows version and every tool
    # understands. The 256 px frame is stored as PNG, because that is the
    # format Microsoft recommends for the large Explorer thumbnail.
    if ($size -ge 256) {
        $stream = [System.IO.MemoryStream]::new()
        $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
        $entries += ,@{
            Size  = $size
            Bytes = $stream.ToArray()
        }
        $stream.Dispose()
    } else {
        $entries += ,@{
            Size  = $size
            Bytes = (ConvertTo-DibFrame -Bitmap $bitmap)
        }
    }
    $bitmap.Dispose()
}

$logo.Dispose()

# ---------------------------------------------------------------- pack the ico
$fileStream = [System.IO.File]::Create($Output)
$writer = [System.IO.BinaryWriter]::new($fileStream)

$writer.Write([UInt16]0)                     # reserved
$writer.Write([UInt16]1)                     # type: icon
$writer.Write([UInt16]$entries.Count)        # image count

$offset = 6 + (16 * $entries.Count)
foreach ($entry in $entries) {
    $dimension = if ($entry.Size -ge 256) { 0 } else { $entry.Size }
    $writer.Write([Byte]$dimension)          # width  (0 means 256)
    $writer.Write([Byte]$dimension)          # height (0 means 256)
    $writer.Write([Byte]0)                   # palette size
    $writer.Write([Byte]0)                   # reserved
    $writer.Write([UInt16]1)                 # colour planes
    $writer.Write([UInt16]32)                # bits per pixel
    $writer.Write([UInt32]$entry.Bytes.Length)
    $writer.Write([UInt32]$offset)
    $offset += $entry.Bytes.Length
}

foreach ($entry in $entries) {
    $writer.Write($entry.Bytes)
}

$writer.Flush()
$writer.Dispose()
$fileStream.Dispose()

Write-Host "icon   : $Output ($((Get-Item $Output).Length) bytes, $($entries.Count) sizes)"
foreach ($entry in $entries) {
    Write-Host ("  {0,3}px  {1,7} bytes" -f $entry.Size, $entry.Bytes.Length)
}
