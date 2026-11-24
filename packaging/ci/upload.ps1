# Instalador de WINDOWS del job `package:windows` (cambio `instalador-escritorio`, lote 6).
#
# 1. Copia el `*-setup.exe` de ESTA version a `dist-release/` (el artefacto del job: en el ensayo
#    `RELEASE_DRY_RUN=1` es lo unico que se obtiene).
# 2. Escribe `<paquete>.sha256` en formato `sha256sum` (`<hash>  <nombre>`, minusculas, LF, sin
#    BOM), el mismo que el de Linux, para que `SHA256SUMS` sea una concatenacion simple.
# 3. SOLO con etiqueta (`CI_COMMIT_TAG`) sube el paquete y su suma al Generic Package Registry
#    con `JOB-TOKEN`. Sin etiqueta (ensayo) no se sube nada.
#
# Se filtra por la version del workspace porque `target/` se conserva entre ejecuciones (el
# runner shell no limpia `target/`) y puede traer instaladores de versiones anteriores.
$ErrorActionPreference = "Stop"

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$releaseDir = Join-Path $targetDir "release"
$out = "dist-release"

if ($env:CI_COMMIT_TAG) {
    $version = $env:CI_COMMIT_TAG.TrimStart("v")
} else {
    # `version = "X.Y.Z"` de la seccion [workspace.package] del Cargo.toml raiz.
    $inside = $false
    $version = $null
    foreach ($line in Get-Content -LiteralPath "Cargo.toml") {
        $t = $line.Trim()
        if ($t.StartsWith("[")) { $inside = ($t -eq "[workspace.package]"); continue }
        if ($inside -and $t -match '^version\s*=\s*"([^"]+)"') { $version = $Matches[1]; break }
    }
}
if (-not $version) { throw "no se pudo determinar la version del workspace" }

if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Path $out | Out-Null

$files = @(Get-ChildItem -Path $releaseDir -Filter "origami-patterns_${version}_*-setup.exe" -File)
if ($files.Count -eq 0) { throw "no hay *-setup.exe de la version $version en $releaseDir" }

$registry = "$($env:CI_API_V4_URL)/projects/$($env:CI_PROJECT_ID)/packages/generic/origami-patterns/$version"
$noBom = New-Object System.Text.UTF8Encoding($false)
foreach ($f in $files) {
    $name = $f.Name
    Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $out $name)
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $f.FullName).Hash.ToLower()
    $sumPath = Join-Path $out "$name.sha256"
    [System.IO.File]::WriteAllText((Join-Path (Get-Location) $sumPath), "$hash  $name`n", $noBom)
    Write-Host "$hash  $name"
    if ($env:CI_COMMIT_TAG) {
        foreach ($upload in @($name, "$name.sha256")) {
            & curl.exe --fail --silent --show-error --header "JOB-TOKEN: $($env:CI_JOB_TOKEN)" --upload-file (Join-Path $out $upload) "$registry/$upload"
            if ($LASTEXITCODE -ne 0) { throw "la subida de $upload al registry fallo (codigo $LASTEXITCODE)" }
        }
    }
}
