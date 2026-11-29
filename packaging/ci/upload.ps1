# Instalador de WINDOWS del job `package-windows` de `release.yml` (cambio `migracion-github`).
#
# 1. Copia el `*-setup.exe` de ESTA version a `dist-release/` (el artefacto del job).
# 2. Escribe `<paquete>.sha256` en formato `sha256sum` (`<hash>  <nombre>`, minusculas, LF, sin
#    BOM), el mismo que el de Linux, para que `SHA256SUMS` sea una concatenacion simple.
#
# NO sube nada: la publicacion la hace el job `publish` (una Release en borrador que solo se
# publica con todos los assets). Asi el ensayo (`workflow_dispatch`) y la etiqueta empaquetan igual.
#
# La version sale del `Cargo.toml` raiz, y es la misma que la etiqueta porque `check-tag` la compara
# antes de empaquetar. Se filtra por ella para no recoger instaladores de otra version.
$ErrorActionPreference = "Stop"

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$releaseDir = Join-Path $targetDir "release"
$out = "dist-release"

# `version = "X.Y.Z"` de la seccion [workspace.package] del Cargo.toml raiz.
$inside = $false
$version = $null
foreach ($line in Get-Content -LiteralPath "Cargo.toml") {
    $t = $line.Trim()
    if ($t.StartsWith("[")) { $inside = ($t -eq "[workspace.package]"); continue }
    if ($inside -and $t -match '^version\s*=\s*"([^"]+)"') { $version = $Matches[1]; break }
}
if (-not $version) { throw "no se pudo determinar la version del workspace" }

if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Path $out | Out-Null

$files = @(Get-ChildItem -Path $releaseDir -Filter "origami-patterns_${version}_*-setup.exe" -File)
if ($files.Count -eq 0) { throw "no hay *-setup.exe de la version $version en $releaseDir" }

$noBom = New-Object System.Text.UTF8Encoding($false)
foreach ($f in $files) {
    $name = $f.Name
    Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $out $name)
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $f.FullName).Hash.ToLower()
    $sumPath = Join-Path $out "$name.sha256"
    [System.IO.File]::WriteAllText((Join-Path (Get-Location) $sumPath), "$hash  $name`n", $noBom)
    Write-Host "$hash  $name"
}
