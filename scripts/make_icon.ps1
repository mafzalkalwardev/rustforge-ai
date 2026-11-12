<#
.SYNOPSIS
    Converts assets/logo.jpg into a multi-resolution Windows icon (assets/rustforge.ico).

.DESCRIPTION
    Windows icons are containers holding one image per size. This script
    renders the official RustForge logo at every size Explorer, the task bar
    and the Start menu ask for, lifts the black background of the source JPEG
    into an alpha channel so the icon sits cleanly on any desktop theme, and
    packs the result into a single .ico file.

    Sizes up to 128 px are stored as classic DIB frames (a 32bpp XOR bitmap
    plus an AND mask). The 256 px frame is stored as PNG, which is the format
    Microsoft recommends for the large Explorer thumbnail.

    The icon is committed to the repository so that the Windows build never
    depends on this script; re-run it only when the logo changes:

        powershell -ExecutionPolicy Bypass -File scripts/make_icon.ps1

.PARAMETER Source
    Path of the source JPEG. Defaults to assets/logo.jpg.

.PARAMETER Output
    Path of the generated icon. Defaults to assets/rustforge.ico.

.PARAMETER SkipVerify
    Skip the verification pass that re-reads the generated icon.
#>
[CmdletBinding()]
param(
    [string]$Source,
    [string]$Output,
    [switch]$SkipVerify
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

# Render the logo at a given size into a plain 24bpp surface.
#
# The alpha channel is deliberately *not* taken from GDI+: GDI+ stores alpha
# premultiplied and hands back undefined colour values for fully transparent
# pixels. Rendering into an opaque 24bpp surface keeps the colour data exact,
# and the alpha channel is computed by hand from the luminance afterwards.
function New-RgbSurface {
    param([System.Drawing.Image]$Logo, [int]$Size)

    $bitmap = [System.Drawing.Bitmap]::new($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([System.Drawing.Color]::Black)
    $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $graphics.DrawImage($Logo, 0, 0, $Size, $Size)
    $graphics.Dispose()
    return , $bitmap
}

# Alpha for a pixel, derived from its luminance.
#
# The logo is white on black, so a narrow ramp keeps the solid shape fully
# opaque while the anti-aliased rim (and the JPEG ringing around it) fades
# out smoothly into transparency.
function Get-Alpha {
    param([System.Drawing.Color]$Pixel)

    $luminance = (0.299 * $Pixel.R) + (0.587 * $Pixel.G) + (0.114 * $Pixel.B)
    if ($luminance -le 16) { return 0 }
    if ($luminance -ge 56) { return 255 }
    return [int][Math]::Round((($luminance - 16) / 40.0) * 255)
}

# Convert an opaque RGB bitmap into an icon DIB frame: a 40 byte
# BITMAPINFOHEADER whose height covers both the colour bitmap and the AND
# mask, the colour bitmap stored bottom-up as BGRA with the computed alpha,
# and the 1bpp AND mask.
function ConvertTo-DibFrame {
    param([System.Drawing.Bitmap]$Bitmap)

    $width = $Bitmap.Width
    $height = $Bitmap.Height

    $xorBytes = $width * $height * 4
    $maskStride = [int]([Math]::Ceiling($width / 32.0) * 4)
    $maskBytes = $maskStride * $height

    $stream = [System.IO.MemoryStream]::new()
    $writer = [System.IO.BinaryWriter]::new($stream)

    # BITMAPINFOHEADER (exactly 40 bytes).
    $writer.Write([UInt32]40)           # biSize
    $writer.Write([Int32]$width)        # biWidth
    $writer.Write([Int32]($height * 2)) # biHeight (colour bitmap + AND mask)
    $writer.Write([UInt16]1)            # biPlanes
    $writer.Write([UInt16]32)           # biBitCount
    $writer.Write([UInt32]0)            # biCompression: BI_RGB
    $writer.Write([UInt32]$xorBytes)    # biSizeImage
    $writer.Write([Int32]0)             # biXPelsPerMeter
    $writer.Write([Int32]0)             # biYPelsPerMeter
    $writer.Write([UInt32]0)            # biClrUsed
    $writer.Write([UInt32]0)            # biClrImportant

    # Colour bitmap, bottom-up, BGRA.
    for ($y = $height - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $width; $x++) {
            $pixel = $Bitmap.GetPixel($x, $y)
            $alpha = Get-Alpha -Pixel $pixel
            $writer.Write([Byte]$pixel.B)
            $writer.Write([Byte]$pixel.G)
            $writer.Write([Byte]$pixel.R)
            $writer.Write([Byte]$alpha)
        }
    }

    # AND mask: every bit zero, the alpha channel decides visibility.
    for ($i = 0; $i -lt $maskBytes; $i++) {
        $writer.Write([Byte]0)
    }

    $writer.Flush()
    $frame = $stream.ToArray()
    $writer.Dispose()
    $stream.Dispose()
    # The comma operator keeps PowerShell from unrolling the byte array into
    # individual bytes when the value leaves the function.
    return , $frame
}

# Encode the logo at a given size as a PNG with a real alpha channel.
function ConvertTo-PngFrame {
    param([System.Drawing.Bitmap]$Bitmap)

    $size = $Bitmap.Width
    $surface = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    for ($y = 0; $y -lt $size; $y++) {
        for ($x = 0; $x -lt $size; $x++) {
            $pixel = $Bitmap.GetPixel($x, $y)
            $alpha = Get-Alpha -Pixel $pixel
            $surface.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($alpha, $pixel.R, $pixel.G, $pixel.B))
        }
    }

    $stream = [System.IO.MemoryStream]::new()
    $surface.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $stream.ToArray()
    $stream.Dispose()
    $surface.Dispose()
    return , $bytes
}

# Pack a list of frames into an icon container.
function ConvertTo-Icon {
    param([System.Collections.ArrayList]$Entries)

    $fileStream = [System.IO.File]::Create($Output)
    $writer = [System.IO.BinaryWriter]::new($fileStream)

    $writer.Write([UInt16]0)                  # reserved
    $writer.Write([UInt16]1)                  # type: icon
    $writer.Write([UInt16]$Entries.Count)     # image count

    $offset = 6 + (16 * $Entries.Count)
    foreach ($entry in $Entries) {
        $dimension = if ($entry.Size -ge 256) { 0 } else { $entry.Size }
        $writer.Write([Byte]$dimension)       # width  (0 means 256)
        $writer.Write([Byte]$dimension)       # height (0 means 256)
        $writer.Write([Byte]0)                # palette size
        $writer.Write([Byte]0)                # reserved
        $writer.Write([UInt16]1)              # colour planes
        $writer.Write([UInt16]32)             # bits per pixel
        $writer.Write([UInt32]$entry.Bytes.Length)
        $writer.Write([UInt32]$offset)
        $offset += $entry.Bytes.Length
    }

    foreach ($entry in $Entries) {
        $writer.Write($entry.Bytes)
    }

    $writer.Flush()
    $writer.Dispose()
    $fileStream.Dispose()
}

# Pack the DIB only frames into a probe icon so that GDI+ can validate them.
# GDI+ does not understand PNG compressed frames, so the probe deliberately
# contains only the classic DIB frames.
function ConvertTo-IconProbe {
    param(
        [System.Collections.ArrayList]$Entries,
        [string]$Path
    )

    $fileStream = [System.IO.File]::Create($Path)
    $writer = [System.IO.BinaryWriter]::new($fileStream)

    $writer.Write([UInt16]0)
    $writer.Write([UInt16]1)
    $writer.Write([UInt16]$Entries.Count)

    $offset = 6 + (16 * $Entries.Count)
    foreach ($entry in $Entries) {
        $writer.Write([Byte]$entry.Size)
        $writer.Write([Byte]$entry.Size)
        $writer.Write([Byte]0)
        $writer.Write([Byte]0)
        $writer.Write([UInt16]1)
        $writer.Write([UInt16]32)
        $writer.Write([UInt32]$entry.Bytes.Length)
        $writer.Write([UInt32]$offset)
        $offset += $entry.Bytes.Length
    }

    foreach ($entry in $Entries) {
        $writer.Write($entry.Bytes)
    }

    $writer.Flush()
    $writer.Dispose()
    $fileStream.Dispose()
}

$logo = [System.Drawing.Image]::FromFile($Source)
Write-Host "source : $Source ($($logo.Width)x$($logo.Height))"

$entries = @()
$dibOnly = @()

foreach ($size in $sizes) {
    $bitmap = New-RgbSurface -Logo $logo -Size $size

    if ($size -ge 256) {
        $bytes = ConvertTo-PngFrame -Bitmap $bitmap
    } else {
        $bytes = ConvertTo-DibFrame -Bitmap $bitmap
        $dibOnly += ,@{ Size = $size; Bytes = $bytes }
    }

    $entries += ,@{ Size = $size; Bytes = $bytes }
    $bitmap.Dispose()
}

$logo.Dispose()

ConvertTo-Icon -Entries $entries

Write-Host "icon   : $Output ($((Get-Item $Output).Length) bytes, $($entries.Count) sizes)"
foreach ($entry in $entries) {
    Write-Host ("  {0,3}px  {1,7} bytes" -f $entry.Size, $entry.Bytes.Length)
}

if (-not $SkipVerify) {
    Write-Host ""
    Write-Host "verifying..."

    # 1. the container structure
    $bytes = [System.IO.File]::ReadAllBytes($Output)
    $reserved = [BitConverter]::ToUInt16($bytes, 0)
    $type = [BitConverter]::ToUInt16($bytes, 2)
    $count = [BitConverter]::ToUInt16($bytes, 4)
    if ($reserved -ne 0 -or $type -ne 1 -or $count -ne $entries.Count) {
        throw "invalid icon header (reserved=$reserved type=$type count=$count)"
    }
    Write-Host "  header ok: type=icon, $count frames"

    # 2. every DIB frame decodes through GDI+
    $probe = [System.IO.Path]::GetTempFileName() + ".ico"
    ConvertTo-IconProbe -Entries $dibOnly -Path $probe
    $icon = [System.Drawing.Icon]::new($probe)
    $bitmap = $icon.ToBitmap()
    Write-Host "  dib frames ok: GDI+ loaded $($icon.Width)x$($icon.Height)"
    $preview = [System.IO.Path]::ChangeExtension($probe, ".png")
    $bitmap.Save($preview, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    $icon.Dispose()
    Remove-Item $probe -ErrorAction SilentlyContinue
    Write-Host "  preview: $preview"

    # 3. the PNG frame decodes as well
    $pngFrame = ($entries | Where-Object { $_.Size -ge 256 }).Bytes
    $pngPath = [System.IO.Path]::GetTempFileName() + ".png"
    [System.IO.File]::WriteAllBytes($pngPath, $pngFrame)
    $check = [System.Drawing.Image]::FromFile($pngPath)
    Write-Host "  png frame ok: $($check.Width)x$($check.Height)"
    $check.Dispose()
    Remove-Item $pngPath -ErrorAction SilentlyContinue
}
