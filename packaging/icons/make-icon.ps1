# Genera el icono PROVISIONAL (256x256): hoja plegada en diagonal. Reproducible, sin red.
param([Parameter(Mandatory=$true)][string]$Out)
Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap 256,256,([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = 'AntiAlias'
$g.Clear([System.Drawing.Color]::Transparent)
function P($x,$y){ New-Object System.Drawing.PointF([single]$x,[single]$y) }
# cuadrado de papel (esquina inferior derecha plegada)
$base = [System.Drawing.PointF[]]@((P 24 24),(P 232 24),(P 232 128),(P 128 232),(P 24 232))
$g.FillPolygon((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255,224,86,60))), $base)
# solapa plegada (triangulo)
$flap = [System.Drawing.PointF[]]@((P 232 128),(P 128 232),(P 128 128))
$g.FillPolygon((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255,245,215,200))), $flap)
$pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255,120,40,25)), 4
$g.DrawLine($pen,(P 232 128),(P 128 232))
$g.DrawPolygon($pen, $base)
$g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
