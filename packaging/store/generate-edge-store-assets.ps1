# Deterministic Microsoft Edge Add-ons Store asset generator for Arham Download Manager.
# Produces opaque, pixel-exact PNGs under assets/store/edge/:
#   - small-promo-440x280.png   (440 x 280)
#   - large-promo-1400x560.png  (1400 x 560)
#   - screenshot-01.png .. 06   (1280 x 800 each)

$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$IconPath = Join-Path $RepoRoot "assets\icon-256.png"
$ShotsDir = Join-Path $RepoRoot "assets\screenshots"
$OutDir   = Join-Path $RepoRoot "assets\store\edge"

if (-not (Test-Path $IconPath)) {
    throw "Missing icon: $IconPath"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Palette
$BgTop        = [System.Drawing.Color]::FromArgb(255, 11, 18, 32)   # #0B1220
$BgBottom     = [System.Drawing.Color]::FromArgb(255, 19, 34, 56)   # #132238
$CardFill     = [System.Drawing.Color]::FromArgb(255, 24, 28, 36)   # #181C24
$CardBorder   = [System.Drawing.Color]::FromArgb(255, 51, 65, 85)   # #334155
$SurfaceDark  = [System.Drawing.Color]::FromArgb(255, 17, 21, 28)   # #11151C
$AccentCyan   = [System.Drawing.Color]::FromArgb(255, 56, 189, 248) # #38BDF8
$AccentGreen  = [System.Drawing.Color]::FromArgb(255, 34, 197, 94)  # #22C55E
$AccentBlue   = [System.Drawing.Color]::FromArgb(255, 14, 165, 233) # #0EA5E9
$TextPrimary  = [System.Drawing.Color]::FromArgb(255, 241, 245, 249)# #F1F5F9
$TextMuted    = [System.Drawing.Color]::FromArgb(255, 148, 163, 184)# #94A3B8
$TextDark     = [System.Drawing.Color]::FromArgb(255, 11, 17, 26)   # #0B111A
$PillBg       = [System.Drawing.Color]::FromArgb(210, 20, 38, 64)
$PillBorder   = [System.Drawing.Color]::FromArgb(255, 56, 130, 185)

function New-RoundedRectPath {
    param(
        [float]$X,
        [float]$Y,
        [float]$Width,
        [float]$Height,
        [float]$Radius
    )
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [Math]::Min([Math]::Min($Width, $Height), $Radius * 2.0)
    if ($d -le 0.5) {
        $path.AddRectangle([System.Drawing.RectangleF]::new($X, $Y, $Width, $Height))
        return $path
    }
    $path.AddArc($X, $Y, $d, $d, 180, 90)
    $path.AddArc($X + $Width - $d, $Y, $d, $d, 270, 90)
    $path.AddArc($X + $Width - $d, $Y + $Height - $d, $d, $d, 0, 90)
    $path.AddArc($X, $Y + $Height - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function Set-HighQuality {
    param([System.Drawing.Graphics]$Graphics)
    $Graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $Graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $Graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $Graphics.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $Graphics.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
}

function New-Canvas {
    param([int]$Width, [int]$Height)
    $bmp = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    Set-HighQuality -Graphics $g
    return @{ Bitmap = $bmp; Graphics = $g }
}

function Draw-Backdrop {
    param(
        [System.Drawing.Graphics]$Graphics,
        [int]$Width,
        [int]$Height
    )
    $rect = [System.Drawing.Rectangle]::new(0, 0, $Width, $Height)
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect, $BgTop, $BgBottom, 35.0
    )
    $Graphics.FillRectangle($bgBrush, $rect)
    $bgBrush.Dispose()

    # Subtle cyan radial glow in upper-right corner
    $glowPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $glowSize = [float]([Math]::Max($Width, $Height) * 0.9)
    $glowPath.AddEllipse([float]($Width * 0.55 - $glowSize * 0.35), [float](-$glowSize * 0.45), $glowSize, $glowSize)
    $glowBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($glowPath)
    $glowBrush.CenterColor = [System.Drawing.Color]::FromArgb(46, 56, 189, 248)
    $glowBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 56, 189, 248))
    $Graphics.FillPath($glowBrush, $glowPath)
    $glowBrush.Dispose()
    $glowPath.Dispose()

    # Subtle emerald glow in lower-left corner
    $glowPath2 = New-Object System.Drawing.Drawing2D.GraphicsPath
    $glowSize2 = [float]([Math]::Max($Width, $Height) * 0.65)
    $glowPath2.AddEllipse([float](-$glowSize2 * 0.35), [float]($Height * 0.65 - $glowSize2 * 0.2), $glowSize2, $glowSize2)
    $glowBrush2 = New-Object System.Drawing.Drawing2D.PathGradientBrush($glowPath2)
    $glowBrush2.CenterColor = [System.Drawing.Color]::FromArgb(28, 34, 197, 94)
    $glowBrush2.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 34, 197, 94))
    $Graphics.FillPath($glowBrush2, $glowPath2)
    $glowBrush2.Dispose()
    $glowPath2.Dispose()
}

function Draw-FramedImage {
    param(
        [System.Drawing.Graphics]$Graphics,
        [System.Drawing.Image]$Image,
        [float]$BoxX,
        [float]$BoxY,
        [float]$BoxW,
        [float]$BoxH,
        [float]$Radius = 12.0,
        [float]$ShadowOffset = 10.0
    )
    $imgRatio = [float]$Image.Width / [float]$Image.Height
    $boxRatio = $BoxW / $BoxH

    if ($imgRatio -gt $boxRatio) {
        $drawW = $BoxW
        $drawH = $BoxW / $imgRatio
    } else {
        $drawH = $BoxH
        $drawW = $BoxH * $imgRatio
    }

    $drawX = $BoxX + ($BoxW - $drawW) / 2.0
    $drawY = $BoxY + ($BoxH - $drawH) / 2.0

    # Soft multi-layer drop shadow
    for ($i = 4; $i -ge 1; $i--) {
        $pad = $i * 3.0
        $alpha = [int](18 + (5 - $i) * 14)
        $shadowPath = New-RoundedRectPath -X ($drawX - $pad * 0.5) -Y ($drawY + $ShadowOffset * ($i / 4.0) - $pad * 0.2) -Width ($drawW + $pad) -Height ($drawH + $pad) -Radius ($Radius + $pad * 0.3)
        $shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb($alpha, 0, 0, 0))
        $Graphics.FillPath($shadowBrush, $shadowPath)
        $shadowBrush.Dispose()
        $shadowPath.Dispose()
    }

    # Clip and draw image
    $clipPath = New-RoundedRectPath -X $drawX -Y $drawY -Width $drawW -Height $drawH -Radius $Radius
    $state = $Graphics.Save()
    $Graphics.SetClip($clipPath)
    $Graphics.DrawImage($Image, [System.Drawing.RectangleF]::new($drawX, $drawY, $drawW, $drawH))
    $Graphics.Restore($state)

    # Crisp frame stroke
    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(220, 71, 85, 105), 1.5)
    $Graphics.DrawPath($borderPen, $clipPath)
    $borderPen.Dispose()
    $clipPath.Dispose()
}

function Draw-MultiSegmentBar {
    param(
        [System.Drawing.Graphics]$Graphics,
        [float]$X,
        [float]$Y,
        [float]$Width,
        [float]$Height,
        [float]$Radius = 5.0
    )
    $trackPath = New-RoundedRectPath -X $X -Y $Y -Width $Width -Height $Height -Radius $Radius
    $trackBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 22, 32, 48))
    $Graphics.FillPath($trackBrush, $trackPath)
    $trackBrush.Dispose()

    $state = $Graphics.Save()
    $Graphics.SetClip($trackPath)

    $segments = @(
        @{ Start = 0.00; Len = 0.14; Color = $AccentCyan },
        @{ Start = 0.16; Len = 0.12; Color = $AccentBlue },
        @{ Start = 0.30; Len = 0.16; Color = $AccentGreen },
        @{ Start = 0.48; Len = 0.11; Color = $AccentCyan },
        @{ Start = 0.61; Len = 0.15; Color = $AccentBlue },
        @{ Start = 0.78; Len = 0.10; Color = $AccentGreen }
    )
    foreach ($seg in $segments) {
        $sx = $X + $Width * $seg.Start
        $sw = $Width * $seg.Len
        $segBrush = New-Object System.Drawing.SolidBrush($seg.Color)
        $Graphics.FillRectangle($segBrush, $sx, $Y, $sw, $Height)
        $segBrush.Dispose()
    }
    $Graphics.Restore($state)
    $trackPath.Dispose()
}

function Draw-BadgeIcon {
    param(
        [System.Drawing.Graphics]$Graphics,
        [System.Drawing.Image]$Icon,
        [float]$X,
        [float]$Y,
        [float]$Size
    )
    $pad = $Size * 0.12
    $bgPath = New-RoundedRectPath -X $X -Y $Y -Width $Size -Height $Size -Radius ($Size * 0.22)
    $bgBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 245, 247, 250))
    $Graphics.FillPath($bgBrush, $bgPath)
    $bgBrush.Dispose()
    $Graphics.DrawImage($Icon, [System.Drawing.RectangleF]::new($X + $pad, $Y + $pad, $Size - 2 * $pad, $Size - 2 * $pad))
    $pen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(180, 203, 213, 225), 1.0)
    $Graphics.DrawPath($pen, $bgPath)
    $pen.Dispose()
    $bgPath.Dispose()
}

function Draw-Pill {
    param(
        [System.Drawing.Graphics]$Graphics,
        [string]$Text,
        [float]$X,
        [float]$Y,
        [System.Drawing.Font]$Font
    )
    $size = $Graphics.MeasureString($Text, $Font)
    $pillW = $size.Width + 24.0
    $pillH = 34.0
    $path = New-RoundedRectPath -X $X -Y $Y -Width $pillW -Height $pillH -Radius 17.0
    $fill = New-Object System.Drawing.SolidBrush($PillBg)
    $Graphics.FillPath($fill, $path)
    $fill.Dispose()
    $pen = New-Object System.Drawing.Pen($PillBorder, 1.2)
    $Graphics.DrawPath($pen, $path)
    $pen.Dispose()
    $path.Dispose()

    $textBrush = New-Object System.Drawing.SolidBrush($AccentCyan)
    $sf = New-Object System.Drawing.StringFormat
    $sf.LineAlignment = [System.Drawing.StringAlignment]::Center
    $sf.Alignment = [System.Drawing.StringAlignment]::Center
    $Graphics.DrawString($Text, $Font, $textBrush, [System.Drawing.RectangleF]::new($X, $Y, $pillW, $pillH), $sf)
    $sf.Dispose()
    $textBrush.Dispose()
    return $pillW
}

function Save-Png {
    param([System.Drawing.Bitmap]$Bitmap, [string]$Path)
    if (Test-Path $Path) {
        Remove-Item $Path -Force
    }
    $Bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Output "Generated: $Path ($($Bitmap.Width)x$($Bitmap.Height))"
}

$IconImg = [System.Drawing.Image]::FromFile($IconPath)

try {
    # ------------------------------------------------------------------
    # 1. Small Promotional Tile (440 x 280)
    # ------------------------------------------------------------------
    $c = New-Canvas -Width 440 -Height 280
    $g = $c.Graphics
    Draw-Backdrop -Graphics $g -Width 440 -Height 280

    # Subtle outer frame
    $framePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(140, 56, 189, 248), 1.5)
    $g.DrawRectangle($framePen, 1, 1, 437, 277)
    $framePen.Dispose()

    Draw-BadgeIcon -Graphics $g -Icon $IconImg -X 180 -Y 34 -Size 80

    $titleFont = New-Object System.Drawing.Font("Segoe UI", 22, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $subTitleFont = New-Object System.Drawing.Font("Segoe UI", 14, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $captionFont = New-Object System.Drawing.Font("Segoe UI", 12, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $sfCenter = New-Object System.Drawing.StringFormat
    $sfCenter.Alignment = [System.Drawing.StringAlignment]::Center

    $tb = New-Object System.Drawing.SolidBrush($TextPrimary)
    $mb = New-Object System.Drawing.SolidBrush($TextMuted)
    $cb = New-Object System.Drawing.SolidBrush($AccentCyan)

    $g.DrawString("Arham", $titleFont, $tb, [System.Drawing.RectangleF]::new(20, 124, 400, 30), $sfCenter)
    $g.DrawString("Download Manager", $titleFont, $tb, [System.Drawing.RectangleF]::new(20, 152, 400, 30), $sfCenter)
    $g.DrawString("Fast Multi-Threaded Downloads", $subTitleFont, $mb, [System.Drawing.RectangleF]::new(20, 192, 400, 22), $sfCenter)
    $g.DrawString("for Microsoft Edge", $captionFont, $cb, [System.Drawing.RectangleF]::new(20, 212, 400, 18), $sfCenter)

    Draw-MultiSegmentBar -Graphics $g -X 46 -Y 242 -Width 348 -Height 10 -Radius 5

    $cb.Dispose(); $mb.Dispose(); $tb.Dispose(); $sfCenter.Dispose()
    $captionFont.Dispose(); $subTitleFont.Dispose(); $titleFont.Dispose()
    Save-Png -Bitmap $c.Bitmap -Path (Join-Path $OutDir "small-promo-440x280.png")
    $g.Dispose(); $c.Bitmap.Dispose()

    # ------------------------------------------------------------------
    # 2. Large Promotional Tile (1400 x 560)
    # ------------------------------------------------------------------
    $c = New-Canvas -Width 1400 -Height 560
    $g = $c.Graphics
    Draw-Backdrop -Graphics $g -Width 1400 -Height 560

    $framePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(120, 56, 189, 248), 1.5)
    $g.DrawRectangle($framePen, 1, 1, 1397, 557)
    $framePen.Dispose()

    # Left column branding & copy
    Draw-BadgeIcon -Graphics $g -Icon $IconImg -X 64 -Y 66 -Size 72

    $h1Font = New-Object System.Drawing.Font("Segoe UI", 46, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $leadFont = New-Object System.Drawing.Font("Segoe UI", 21, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $pillFont = New-Object System.Drawing.Font("Segoe UI", 14, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $eyebrowFont = New-Object System.Drawing.Font("Segoe UI", 13, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)

    $tb = New-Object System.Drawing.SolidBrush($TextPrimary)
    $mb = New-Object System.Drawing.SolidBrush($TextMuted)
    $cb = New-Object System.Drawing.SolidBrush($AccentCyan)

    $g.DrawString("MICROSOFT EDGE EXTENSION", $eyebrowFont, $cb, 154, 82)
    $g.DrawString("Pure Rust  |  Zero Overhead", $eyebrowFont, $mb, 154, 104)

    $g.DrawString("Arham", $h1Font, $tb, 60, 156)
    $g.DrawString("Download Manager", $h1Font, $tb, 60, 210)
    $g.DrawString("Super-fast multi-threaded downloads and`nmedia capture integrated with Microsoft Edge.", $leadFont, $mb, [System.Drawing.RectangleF]::new(64, 286, 510, 80))

    $px = 64.0
    $px += (Draw-Pill -Graphics $g -Text "Up to 32 Threads" -X $px -Y 388 -Font $pillFont) + 12.0
    $px += (Draw-Pill -Graphics $g -Text "HLS & Media Capture" -X $px -Y 388 -Font $pillFont) + 12.0
    $null = Draw-Pill -Graphics $g -Text "100% Open Source" -X 64.0 -Y 434 -Font $pillFont

    Draw-MultiSegmentBar -Graphics $g -X 64 -Y 496 -Width 460 -Height 10 -Radius 5

    # Right column real dashboard showcase
    $dashPath = Join-Path $ShotsDir "01-dashboard-dark.png"
    $dashImg = [System.Drawing.Image]::FromFile($dashPath)
    Draw-FramedImage -Graphics $g -Image $dashImg -BoxX 610 -BoxY 52 -BoxW 730 -BoxH 456 -Radius 12 -ShadowOffset 12
    $dashImg.Dispose()

    $cb.Dispose(); $mb.Dispose(); $tb.Dispose()
    $eyebrowFont.Dispose(); $pillFont.Dispose(); $leadFont.Dispose(); $h1Font.Dispose()
    Save-Png -Bitmap $c.Bitmap -Path (Join-Path $OutDir "large-promo-1400x560.png")
    $g.Dispose(); $c.Bitmap.Dispose()

    # ------------------------------------------------------------------
    # 3. Store Screenshots 01..05 (1280 x 800) from real screenshots
    # ------------------------------------------------------------------
    $slides = @(
        @{
            File     = "01-dashboard-dark.png"
            Out      = "screenshot-01.png"
            Title    = "Main Download Manager Dashboard"
            Subtitle = "Organize active transfers, file categories, and live speeds from one unified desktop workspace."
        },
        @{
            File     = "02-add-download-dialog.png"
            Out      = "screenshot-02.png"
            Title    = "Add Download URL Dialog"
            Subtitle = "Configure destination folder, multi-connection count, speed cap, and SHA-256 checksum before starting transfers."
            Crop     = @(405, 83, 555, 367)
        },
        @{
            File     = "03-settings-general.png"
            Out      = "screenshot-03.png"
            Title    = "General Preferences and Queue Settings"
            Subtitle = "Customize default storage folders, concurrent download limits, tray behavior, and confirmation prompts."
        },
        @{
            File     = "04-settings-appearance.png"
            Out      = "screenshot-04.png"
            Title    = "Appearance and Theme Customization"
            Subtitle = "Tailor dark or light mode, accent colors, typography, and button spacing with live preview."
        },
        @{
            File     = "05-settings-browser-integration.png"
            Out      = "screenshot-05.png"
            Title    = "Browser Extension Bridge Settings"
            Subtitle = "Monitor local IPC bridge status, configure native host registration, and detect supported browsers."
        }
    )

    foreach ($slide in $slides) {
        $c = New-Canvas -Width 1280 -Height 800
        $g = $c.Graphics
        Draw-Backdrop -Graphics $g -Width 1280 -Height 800

        Draw-BadgeIcon -Graphics $g -Icon $IconImg -X 60 -Y 32 -Size 52

        $tFont = New-Object System.Drawing.Font("Segoe UI", 30, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
        $sFont = New-Object System.Drawing.Font("Segoe UI", 16, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
        $tb = New-Object System.Drawing.SolidBrush($TextPrimary)
        $mb = New-Object System.Drawing.SolidBrush($TextMuted)

        $g.DrawString($slide.Title, $tFont, $tb, 128, 28)
        $g.DrawString($slide.Subtitle, $sFont, $mb, [System.Drawing.RectangleF]::new(128, 68, 1080, 28))

        $srcImg = [System.Drawing.Image]::FromFile((Join-Path $ShotsDir $slide.File))
        if ($slide.ContainsKey("Crop") -and $null -ne $slide.Crop) {
            $cr = $slide.Crop
            $cropped = New-Object System.Drawing.Bitmap($cr[2], $cr[3], [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
            $cg = [System.Drawing.Graphics]::FromImage($cropped)
            Set-HighQuality -Graphics $cg
            $srcRect = [System.Drawing.Rectangle]::new($cr[0], $cr[1], $cr[2], $cr[3])
            $dstRect = [System.Drawing.Rectangle]::new(0, 0, $cr[2], $cr[3])
            $cg.DrawImage($srcImg, $dstRect, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)
            $cg.Dispose()
            Draw-FramedImage -Graphics $g -Image $cropped -BoxX 60 -BoxY 118 -BoxW 1160 -BoxH 632 -Radius 12 -ShadowOffset 12
            $cropped.Dispose()
        } else {
            Draw-FramedImage -Graphics $g -Image $srcImg -BoxX 60 -BoxY 118 -BoxW 1160 -BoxH 632 -Radius 12 -ShadowOffset 12
        }
        $srcImg.Dispose()

        $mb.Dispose(); $tb.Dispose(); $sFont.Dispose(); $tFont.Dispose()
        Save-Png -Bitmap $c.Bitmap -Path (Join-Path $OutDir $slide.Out)
        $g.Dispose(); $c.Bitmap.Dispose()
    }

    # ------------------------------------------------------------------
    # 4. Store Screenshot 06 (1280 x 800): Edge Extension Popup & Context Menu
    #    Faithfully mirrors browser-extension/popup.html + popup.css
    # ------------------------------------------------------------------
    $c = New-Canvas -Width 1280 -Height 800
    $g = $c.Graphics
    Draw-Backdrop -Graphics $g -Width 1280 -Height 800

    Draw-BadgeIcon -Graphics $g -Icon $IconImg -X 60 -Y 32 -Size 52

    $tFont = New-Object System.Drawing.Font("Segoe UI", 30, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $sFont = New-Object System.Drawing.Font("Segoe UI", 16, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $tb = New-Object System.Drawing.SolidBrush($TextPrimary)
    $mb = New-Object System.Drawing.SolidBrush($TextMuted)
    $cb = New-Object System.Drawing.SolidBrush($AccentCyan)
    $gb = New-Object System.Drawing.SolidBrush($AccentGreen)
    $db = New-Object System.Drawing.SolidBrush($TextDark)

    $g.DrawString("Microsoft Edge Extension Popup & Context Menu", $tFont, $tb, 128, 28)
    $g.DrawString("Intercept downloads automatically, adjust file size filters, capture HLS/video streams, or send links via right-click.", $sFont, $mb, [System.Drawing.RectangleF]::new(128, 68, 1080, 28))

    # Left card: Extension Popup mockup (scaled nicely from 320px wide layout to 400px wide)
    $px = 148.0; $py = 146.0; $pw = 410.0; $ph = 568.0
    for ($i = 4; $i -ge 1; $i--) {
        $pad = $i * 4.0
        $sp = New-RoundedRectPath -X ($px - $pad * 0.5) -Y ($py + $i * 3.0) -Width ($pw + $pad) -Height ($ph + $pad) -Radius 16
        $sb = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb((18 + (5 - $i) * 14), 0, 0, 0))
        $g.FillPath($sb, $sp); $sb.Dispose(); $sp.Dispose()
    }

    $popPath = New-RoundedRectPath -X $px -Y $py -Width $pw -Height $ph -Radius 14
    $popBrush = New-Object System.Drawing.SolidBrush($SurfaceDark)
    $g.FillPath($popBrush, $popPath); $popBrush.Dispose()
    $popPen = New-Object System.Drawing.Pen($CardBorder, 1.5)
    $g.DrawPath($popPen, $popPath); $popPen.Dispose(); $popPath.Dispose()

    $brandFont = New-Object System.Drawing.Font("Segoe UI", 19, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $badgeFont = New-Object System.Drawing.Font("Segoe UI", 13, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $rowFont   = New-Object System.Drawing.Font("Segoe UI", 15, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $secFont   = New-Object System.Drawing.Font("Segoe UI", 12, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $btnFont   = New-Object System.Drawing.Font("Segoe UI", 14, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $smallFont = New-Object System.Drawing.Font("Segoe UI", 13, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)

    # Popup header
    Draw-BadgeIcon -Graphics $g -Icon $IconImg -X ($px + 20) -Y ($py + 18) -Size 32
    $g.DrawString("Arham DM", $brandFont, $tb, ($px + 62), ($py + 21))

    $onlinePath = New-RoundedRectPath -X ($px + 252) -Y ($py + 20) -Width 138 -Height 28 -Radius 14
    $onlineBg = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(30, 34, 197, 94))
    $g.FillPath($onlineBg, $onlinePath); $onlineBg.Dispose()
    $onlinePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(140, 34, 197, 94), 1.2)
    $g.DrawPath($onlinePen, $onlinePath); $onlinePen.Dispose(); $onlinePath.Dispose()
    $g.DrawString("Connected v0.2.0", $badgeFont, $gb, ($px + 266), ($py + 25))

    # Panel 1: Settings
    $p1Path = New-RoundedRectPath -X ($px + 20) -Y ($py + 70) -Width 370 -Height 106 -Radius 10
    $cardBrush = New-Object System.Drawing.SolidBrush($CardFill)
    $cardPen = New-Object System.Drawing.Pen($CardBorder, 1.2)
    $g.FillPath($cardBrush, $p1Path); $g.DrawPath($cardPen, $p1Path); $p1Path.Dispose()

    $g.DrawString("Intercept downloads", $rowFont, $tb, ($px + 38), ($py + 88))
    # Checked checkbox
    $chkPath = New-RoundedRectPath -X ($px + 350) -Y ($py + 88) -Width 22 -Height 22 -Radius 5
    $chkBrush = New-Object System.Drawing.SolidBrush($AccentCyan)
    $g.FillPath($chkBrush, $chkPath); $chkBrush.Dispose(); $chkPath.Dispose()
    $chkPen = New-Object System.Drawing.Pen($TextDark, 2.5)
    $g.DrawLine($chkPen, ($px + 355), ($py + 99), ($px + 360), ($py + 104))
    $g.DrawLine($chkPen, ($px + 360), ($py + 104), ($px + 368), ($py + 93))
    $chkPen.Dispose()

    $g.DrawString("Minimum file size", $rowFont, $tb, ($px + 38), ($py + 132))
    $selPath = New-RoundedRectPath -X ($px + 272) -Y ($py + 128) -Width 100 -Height 32 -Radius 6
    $selBrush = New-Object System.Drawing.SolidBrush($SurfaceDark)
    $g.FillPath($selBrush, $selPath); $g.DrawPath($cardPen, $selPath); $selPath.Dispose()
    $g.DrawString("1 MiB   v", $smallFont, $tb, ($px + 290), ($py + 135))

    # Panel 2: Quick Download
    $p2Path = New-RoundedRectPath -X ($px + 20) -Y ($py + 194) -Width 370 -Height 110 -Radius 10
    $g.FillPath($cardBrush, $p2Path); $g.DrawPath($cardPen, $p2Path); $p2Path.Dispose()
    $g.DrawString("QUICK DOWNLOAD", $secFont, $mb, ($px + 38), ($py + 210))

    $inpPath = New-RoundedRectPath -X ($px + 38) -Y ($py + 236) -Width 266 -Height 36 -Radius 6
    $g.FillPath($selBrush, $inpPath); $g.DrawPath($cardPen, $inpPath); $inpPath.Dispose()
    $g.DrawString("https://example.com/archive.zip", $smallFont, $mb, ($px + 50), ($py + 245))

    $addPath = New-RoundedRectPath -X ($px + 314) -Y ($py + 236) -Width 58 -Height 36 -Radius 6
    $addBrush = New-Object System.Drawing.SolidBrush($AccentCyan)
    $g.FillPath($addBrush, $addPath); $addPath.Dispose()
    $g.DrawString("Add", $btnFont, $db, ($px + 329), ($py + 245))
    $g.DrawString("Queued in Arham Download Manager.", $smallFont, $mb, ($px + 38), ($py + 278))

    # Panel 3: Detected Media Streams
    $p3Path = New-RoundedRectPath -X ($px + 20) -Y ($py + 322) -Width 370 -Height 222 -Radius 10
    $g.FillPath($cardBrush, $p3Path); $g.DrawPath($cardPen, $p3Path); $p3Path.Dispose()
    $g.DrawString("DETECTED MEDIA STREAMS", $secFont, $mb, ($px + 38), ($py + 338))

    $mediaRows = @(
        @{ Kind = "HLS";   Name = "master_1080p.m3u8" },
        @{ Kind = "DASH";  Name = "manifest_hd.mpd" },
        @{ Kind = "VIDEO"; Name = "product-demo.mp4" }
    )
    $my = $py + 372
    $divPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(140, 48, 56, 70), 1.0)
    for ($idx = 0; $idx -lt $mediaRows.Count; $idx++) {
        $row = $mediaRows[$idx]
        if ($idx -gt 0) {
            $g.DrawLine($divPen, ($px + 38), ($my - 8), ($px + 372), ($my - 8))
        }
        $g.DrawString($row.Kind, $secFont, $cb, ($px + 38), ($my + 10))
        $g.DrawString($row.Name, $smallFont, $tb, ($px + 92), ($my + 9))

        $getPath = New-RoundedRectPath -X ($px + 314) -Y ($my + 2) -Width 58 -Height 32 -Radius 6
        $g.FillPath($addBrush, $getPath); $getPath.Dispose()
        $g.DrawString("Get", $btnFont, $db, ($px + 331), ($my + 9))
        $my += 52
    }
    $divPen.Dispose(); $addBrush.Dispose(); $selBrush.Dispose(); $cardBrush.Dispose(); $cardPen.Dispose()

    # Right side: Context Menu + Key Highlights
    $rx = 636.0; $ry = 166.0; $rw = 492.0; $rh = 248.0
    for ($i = 4; $i -ge 1; $i--) {
        $pad = $i * 3.0
        $sp = New-RoundedRectPath -X ($rx - $pad * 0.5) -Y ($ry + $i * 3.0) -Width ($rw + $pad) -Height ($rh + $pad) -Radius 14
        $sb = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb((16 + (5 - $i) * 12), 0, 0, 0))
        $g.FillPath($sb, $sp); $sb.Dispose(); $sp.Dispose()
    }
    $ctxPath = New-RoundedRectPath -X $rx -Y $ry -Width $rw -Height $rh -Radius 12
    $ctxBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 30, 36, 46))
    $g.FillPath($ctxBrush, $ctxPath); $ctxBrush.Dispose()
    $ctxPen = New-Object System.Drawing.Pen($CardBorder, 1.5)
    $g.DrawPath($ctxPen, $ctxPath); $ctxPen.Dispose(); $ctxPath.Dispose()

    $g.DrawString("RIGHT-CLICK CONTEXT MENU", $secFont, $mb, ($rx + 26), ($ry + 22))
    $g.DrawString("Open link in new tab", $rowFont, $mb, ($rx + 62), ($ry + 58))
    $g.DrawString("Save link as...", $rowFont, $mb, ($rx + 62), ($ry + 98))

    # Highlighted Arham Download Manager menu item
    $hiPath = New-RoundedRectPath -X ($rx + 16) -Y ($ry + 136) -Width ($rw - 32) -Height 50 -Radius 8
    $hiBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(42, 56, 189, 248))
    $g.FillPath($hiBrush, $hiPath); $hiBrush.Dispose()
    $hiPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(160, 56, 189, 248), 1.2)
    $g.DrawPath($hiPen, $hiPath); $hiPen.Dispose(); $hiPath.Dispose()
    Draw-BadgeIcon -Graphics $g -Icon $IconImg -X ($rx + 28) -Y ($ry + 148) -Size 26
    $g.DrawString("Download with Arham Download Manager", $btnFont, $tb, ($rx + 64), ($ry + 152))

    $g.DrawString("Copy link address", $rowFont, $mb, ($rx + 62), ($ry + 200))

    # Feature bullets below context menu
    $fy = 468.0
    $bullets = @(
        @{ Title = "100% Local Native Messaging"; Desc = "No external servers, analytics, or telemetry." },
        @{ Title = "Authenticated Download Support"; Desc = "Forwards URL cookies & referrer directly to your PC." },
        @{ Title = "Safe Automatic Fallback"; Desc = "Edge keeps the download if the desktop app is closed." }
    )
    foreach ($b in $bullets) {
        $dotBrush = New-Object System.Drawing.SolidBrush($AccentCyan)
        $g.FillEllipse($dotBrush, ($rx + 6), ($fy + 8), 10, 10)
        $dotBrush.Dispose()
        $g.DrawString($b.Title, $btnFont, $tb, ($rx + 28), $fy)
        $g.DrawString($b.Desc, $smallFont, $mb, ($rx + 28), ($fy + 24))
        $fy += 68.0
    }

    Draw-MultiSegmentBar -Graphics $g -X 636 -Y 696 -Width 492 -Height 10 -Radius 5

    $smallFont.Dispose(); $btnFont.Dispose(); $secFont.Dispose(); $rowFont.Dispose(); $badgeFont.Dispose(); $brandFont.Dispose()
    $db.Dispose(); $gb.Dispose(); $cb.Dispose(); $mb.Dispose(); $tb.Dispose(); $sFont.Dispose(); $tFont.Dispose()
    Save-Png -Bitmap $c.Bitmap -Path (Join-Path $OutDir "screenshot-06.png")
    $g.Dispose(); $c.Bitmap.Dispose()
}
finally {
    $IconImg.Dispose()
}
