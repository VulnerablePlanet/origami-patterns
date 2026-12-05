# El ejecutable de release NO lleva el modo de prueba del actualizador (change
# `actualizacion-automatica`, D10). Lo llama `package-windows`; el porque, en su gemelo
# `check-binary.sh`. Uso, en la raiz del repositorio:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/check-binary.ps1 <ejecutable>
#
# Se invoca con `-File` (como `upload.ps1`): asi `exit 1` es el codigo de salida del paso.
param([Parameter(Mandatory = $true)][string]$Binary)
$ErrorActionPreference = "Stop"

$forbidden = "ORIGAMI_UPDATE_TEST_"

# Directo a stderr y sin `throw`: PowerShell 5.1 parte los errores al ancho de la consola.
function Stop-Check([string]$Message) {
    [Console]::Error.WriteLine("error: $Message")
    exit 1
}

if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    Stop-Check "$Binary no existe: no hay nada que comprobar"
}

# Latin-1 hace corresponder cada byte con UN caracter: buscar texto es buscar bytes, sin traducir.
$latin1 = [System.Text.Encoding]::GetEncoding(28591)
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Binary).ProviderPath)
$text = $latin1.GetString($bytes)
function Test-Contains([string]$Needle) {
    return $text.IndexOf($Needle, [System.StringComparison]::Ordinal) -ge 0
}

# Control positivo: las claves publicas embebidas SI tienen que estar.
$keys = @()
if (Test-Path -LiteralPath "packaging/keys") {
    $keys = @(Get-ChildItem -Path "packaging/keys" -Filter "*.pub" -File)
}
if ($keys.Count -eq 0) {
    Stop-Check "no hay claves publicas en packaging/keys con las que controlar la busqueda"
}
foreach ($k in $keys) {
    $body = @(Get-Content -LiteralPath $k.FullName)[1]
    if (-not $body) { Stop-Check "$($k.Name) no tiene la linea de la clave" }
    if (-not (Test-Contains $body.Trim())) {
        Stop-Check "$Binary no lleva la clave de $($k.Name): no es la app que verificara las actualizaciones"
    }
}

if (Test-Contains $forbidden) { Stop-Check "$Binary contiene $forbidden en ASCII" }
$wide = $latin1.GetString([System.Text.Encoding]::Unicode.GetBytes($forbidden))
if (Test-Contains $wide) { Stop-Check "$Binary contiene $forbidden en UTF-16LE" }
Write-Host "${Binary}: lleva las $($keys.Count) claves y va sin el literal de prueba ($($bytes.Length) bytes)"
exit 0
