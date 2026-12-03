# Zweck:   Erzeugt die Knopfbilder fuer den Fangmodus des DXF-Viewers (96 x 96, Stil wie btn_punktfang.png):
#            icons\btn_fang_punkt.png  Magnet mit Punkt  (Punktfang: nur Punkte und Eckpunkte)
#            icons\btn_fang_linie.png  Magnet mit Linie  (Linienfang: ganze Linie/Polylinie)
# Aufruf:  powershell -ExecutionPolicy Bypass -File tools\Fang-Icons-Erzeugen.ps1
# Autor:   Johann Gerner

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
$ziel = Join-Path (Split-Path $PSScriptRoot -Parent) "icons"
# In vierfacher Groesse zeichnen und verkleinern (saubere Kanten)
$F = 4
$S = 96 * $F

$blau   = [System.Drawing.Color]::FromArgb(255, 43, 90, 142)
$orange = [System.Drawing.Color]::FromArgb(255, 242, 128, 36)
$weiss  = [System.Drawing.Color]::FromArgb(255, 245, 245, 245)
$hell   = [System.Drawing.Color]::FromArgb(255, 176, 199, 226)
$gelb   = [System.Drawing.Color]::FromArgb(255, 255, 210, 60)

function Runde-Ecken([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Zeichne([string]$art) {
    $b = New-Object System.Drawing.Bitmap $S, $S, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = "AntiAlias"
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.FillPath((New-Object System.Drawing.SolidBrush $blau), (Runde-Ecken 0 0 $S $S (18 * $F)))

    # Magnet (oben, etwas kleiner als beim alten Punktfang-Bild, damit unten Platz bleibt)
    $mitte = 48 * $F; $r = 21 * $F; $oben = 10 * $F; $staerke = 10 * $F
    $bogenY = $oben + $r
    $beinEnde = 44 * $F; $polEnde = 54 * $F
    $stift = New-Object System.Drawing.Pen $orange, $staerke
    $stift.StartCap = "Flat"; $stift.EndCap = "Flat"
    $innen = $r - $staerke / 2
    $g.DrawArc($stift, $mitte - $innen, $bogenY - $innen, 2 * $innen, 2 * $innen, 180, 180)
    $g.DrawLine($stift, $mitte - $innen, $bogenY, $mitte - $innen, $beinEnde)
    $g.DrawLine($stift, $mitte + $innen, $bogenY, $mitte + $innen, $beinEnde)
    $pol = New-Object System.Drawing.Pen $weiss, $staerke
    $g.DrawLine($pol, $mitte - $innen, $beinEnde, $mitte - $innen, $polEnde)
    $g.DrawLine($pol, $mitte + $innen, $beinEnde, $mitte + $innen, $polEnde)

    # Feldlinien zwischen den Polen und dem Ziel
    $feld = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(150, 176, 199, 226)), (2 * $F)
    $feld.DashStyle = "Dash"
    $g.DrawLine($feld, $mitte, 50 * $F, $mitte, 64 * $F)

    if ($art -eq "punkt") {
        # Fangpunkt: gelber Punkt mit hellem Ring
        $g.FillEllipse((New-Object System.Drawing.SolidBrush $hell), $mitte - 11 * $F, 66 * $F, 22 * $F, 22 * $F)
        $g.FillEllipse((New-Object System.Drawing.SolidBrush $gelb), $mitte - 7 * $F, 70 * $F, 14 * $F, 14 * $F)
    } else {
        # Linie mit hervorgehobenem Linienzug
        $linie = New-Object System.Drawing.Pen $gelb, (6 * $F)
        $linie.StartCap = "Round"; $linie.EndCap = "Round"; $linie.LineJoin = "Round"
        $pts = [System.Drawing.PointF[]]@(
            (New-Object System.Drawing.PointF (14 * $F), (84 * $F)),
            (New-Object System.Drawing.PointF (40 * $F), (72 * $F)),
            (New-Object System.Drawing.PointF (62 * $F), (78 * $F)),
            (New-Object System.Drawing.PointF (84 * $F), (66 * $F)))
        $g.DrawLines($linie, $pts)
    }
    $g.Dispose()

    $klein = New-Object System.Drawing.Bitmap 96, 96, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $k = [System.Drawing.Graphics]::FromImage($klein)
    $k.InterpolationMode = "HighQualityBicubic"
    $k.PixelOffsetMode = "HighQuality"
    $k.DrawImage($b, 0, 0, 96, 96)
    $k.Dispose(); $b.Dispose()
    $datei = Join-Path $ziel "btn_fang_$art.png"
    $klein.Save($datei, [System.Drawing.Imaging.ImageFormat]::Png)
    $klein.Dispose()
    Write-Host "Erzeugt: $datei"
}

Zeichne "punkt"
Zeichne "linie"
