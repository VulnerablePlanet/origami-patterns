# Herramientas FIJADAS para crear el instalador NSIS (change `actualizacion-automatica`, 5.11c). Uso,
# en la raiz del repositorio (con `-File`, como `check-binary.ps1`: `exit 1` es el codigo del paso):
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/nsis-tools.ps1 prepare
#       antes de `cargo packager`: deja en su cache la carpeta `NSIS`, hecha con lo fijado
#   powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/nsis-tools.ps1 check
#       despues: el packager uso esa carpeta y no bajo nada mas
#   powershell ... nsis-tools.ps1 where
#       solo escribe donde esta la cache
#
# `-Cache <carpeta>` cambia la cache: SOLO para los tests, que nunca tocan la del equipo.
#
# Por que existe. cargo-packager 0.11.8: `package/nsis/mod.rs` (`package`, `get_and_extract_nsis`)
# usa `<cache>/NSIS` si estan los 11 archivos de `NSIS_REQUIRED_FILES` y `nsis_tauri_utils.dll` tiene
# la SHA-1 que espera; de lo demas no mira nada. Si falta la carpeta o un archivo, la borra y baja
# `nsis-3.09.zip` (SHA-1), `NSIS-ApplicationID.zip` (SIN comprobar nada) y `nsis_tauri_utils.dll`
# (SHA-1). Los tres van DENTRO del instalador que firmamos: el stub de NSIS es el codigo que corre al
# abrirlo y la plantilla usa los dos plugins (`ApplicationID::Set`, `nsis_tauri_utils::...`).
#
# Subir una version es un cambio de este archivo: direccion con etiqueta FIJA, suma (calculada sobre lo
# bajado y contrastada con el `digest` de la API de GitHub cuando lo da) y la suma de la carpeta que
# resulta. Al subir cargo-packager hay que volver a leer que baja y como lo monta: lo exige una guarda.
param(
    [Parameter(Position = 0)][string]$Orden = "",
    [string]$Cache = "",
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Resto = @()
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

# "<archivo> <SHA-256> <direccion>": las tres que baja el packager, de las mismas direcciones.
$Herramientas = @(
    "nsis-3.09.zip f5dc52eef1f3884230520199bac6f36b82d643d86b003ce51bd24b05c6ba7c91 https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.9/nsis-3.09.zip"
    "NSIS-ApplicationID.zip 1c2772b0edfb0f96a7524734d6c8fac1fc011f26221faf88f3ed2c950f0c06c0 https://github.com/tauri-apps/binary-releases/releases/download/nsis-plugins-v0/NSIS-ApplicationID.zip"
    "nsis_tauri_utils.dll 0eed48313a7f904d7cc1977b70000ab3f11f18cadc8e6a69b807d288ca71f9db https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.2.1/nsis_tauri_utils.dll"
)
# La carpeta `NSIS` que monta el packager con esas tres (ver `Get-TreeDigest`). Es la misma que deja
# el propio cargo-packager 0.11.8 (medido); el instalador no cambia nada dentro al crearse.
$Arbol = "373cc9d5dca4f9dbebab5c468543c531df75c6746c405aae70a41ef7ae8ea5ca"

# Directo a stderr y sin `throw`: PowerShell 5.1 parte los errores al ancho de la consola.
function Stop-Tools([string]$Message) {
    [Console]::Error.WriteLine("error: $Message")
    exit 1
}

function Test-Link($Item) {
    return [bool]($Item.Attributes -band [IO.FileAttributes]::ReparsePoint)
}

# Get-TreeDigest <carpeta>: SHA-256 (en UTF-8) de una linea `<SHA-256> <ruta>` por ARCHIVO, con la
# ruta relativa y `/`, ordenadas por la ruta (ordinal) y cada una terminada en LF. "" si no es una
# carpeta normal o dentro hay un enlace: nada de lo que hay detras se comprueba.
function Get-TreeDigest([string]$Dir) {
    $raiz = Get-Item -LiteralPath $Dir -Force -ErrorAction SilentlyContinue
    if (-not $raiz -or -not $raiz.PSIsContainer -or (Test-Link $raiz)) { return "" }
    $rutas = New-Object System.Collections.Generic.List[string]
    $pendientes = New-Object System.Collections.Generic.Stack[System.IO.DirectoryInfo]
    $pendientes.Push($raiz)
    while ($pendientes.Count -gt 0) {
        foreach ($e in $pendientes.Pop().GetFileSystemInfos()) {
            if (Test-Link $e) { return "" }
            if ($e -is [System.IO.DirectoryInfo]) { $pendientes.Push($e); continue }
            $rutas.Add($e.FullName.Substring($raiz.FullName.Length + 1).Replace('\', '/'))
        }
    }
    $ordenadas = $rutas.ToArray()
    [Array]::Sort($ordenadas, [StringComparer]::Ordinal)
    $texto = New-Object System.Text.StringBuilder
    foreach ($r in $ordenadas) {
        $suma = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $raiz.FullName $r)).Hash
        [void]$texto.Append("$($suma.ToLowerInvariant()) $r`n")
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $bytes = $sha.ComputeHash((New-Object System.Text.UTF8Encoding($false)).GetBytes($texto.ToString()))
    return (-join ($bytes | ForEach-Object { $_.ToString("x2") }))
}

# Remove-Tree <ruta>: la borra sin seguir enlaces (de un enlace se quita el enlace, no lo de detras)
# y aunque haya archivos de solo lectura.
function Remove-Tree([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if (-not $item) { return }
    if ($item.Attributes -band [IO.FileAttributes]::ReadOnly) {
        $item.Attributes = $item.Attributes -bxor [IO.FileAttributes]::ReadOnly
    }
    if (-not $item.PSIsContainer) { [IO.File]::Delete($item.FullName); return }
    if (-not (Test-Link $item)) {
        foreach ($e in $item.GetFileSystemInfos()) { Remove-Tree $e.FullName }
    }
    [IO.Directory]::Delete($item.FullName, $false)
}

# Get-Pinned <nombre> <suma> <direccion> <carpeta>: la baja a esa carpeta y la devuelve si es la
# fijada; si no, falla.
function Get-Pinned([string]$Nombre, [string]$Suma, [string]$Url, [string]$Dir) {
    $destino = Join-Path $Dir $Nombre
    Write-Host "bajando $Url"
    # `Continue` solo mientras corre curl: con `Stop`, PowerShell 5.1 aborta con lo que escriba en
    # stderr al reintentar, en vez de mirar el codigo de salida.
    $ErrorActionPreference = "Continue"
    & curl.exe --fail --silent --show-error --location --max-redirs 5 `
        --proto =https --proto-redir =https `
        --connect-timeout 10 --max-time 300 `
        --retry 4 --retry-delay 5 --retry-max-time 600 --retry-all-errors `
        --output $destino $Url
    $codigo = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($codigo -ne 0 -or -not (Test-Path -LiteralPath $destino -PathType Leaf)) {
        Stop-Tools "${Nombre}: no se pudo bajar de $Url (curl: $codigo)"
    }
    $hay = (Get-FileHash -Algorithm SHA256 -LiteralPath $destino).Hash.ToLowerInvariant()
    if ($hay -ne $Suma) {
        Stop-Tools "$Nombre no es el fijado: SHA-256 $hay, se esperaba $Suma ($Url)"
    }
    return $destino
}

function Expand-Zip([string]$Zip, [string]$Dir) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($Zip, $Dir)
}

# Deja la carpeta `NSIS` fijada o falla sin dejar ninguna: el packager usaria, sin mirarla, la que
# encontrase. Se monta aparte, como la monta el packager, y entra ya comprobada.
function Invoke-Prepare {
    $nsis = Join-Path $Cache "NSIS"
    if ((Get-TreeDigest $nsis) -eq $Arbol) {
        Write-Host "fijada: NSIS ($Arbol), ya estaba"
        return
    }
    New-Item -ItemType Directory -Force -Path $Cache | Out-Null
    Remove-Tree $nsis
    # Dentro de la cache (mismo disco: el `Move` es de una vez) y fuera de donde mira el packager.
    $tmp = Join-Path $Cache ("descarga." + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tmp, "$tmp\bajado" | Out-Null
    try {
        $f = @{}
        foreach ($h in $Herramientas) {
            $nombre, $suma, $url = $h.Split(" ")
            $f[$nombre] = Get-Pinned $nombre $suma $url "$tmp\bajado"
        }
        # `get_and_extract_nsis`: el zip de NSIS, con su carpeta `nsis-3.09` como `NSIS`; el de
        # ApplicationID dentro de `Plugins`, y las dos DLL en `Plugins/x86-unicode`.
        Expand-Zip $f["nsis-3.09.zip"] "$tmp\arbol"
        $montada = "$tmp\arbol\nsis-3.09"
        $unicode = "$montada\Plugins\x86-unicode"
        New-Item -ItemType Directory -Force -Path $unicode | Out-Null
        Expand-Zip $f["NSIS-ApplicationID.zip"] "$montada\Plugins"
        Copy-Item -LiteralPath "$montada\Plugins\ReleaseUnicode\ApplicationID.dll" -Destination "$unicode\ApplicationID.dll"
        Copy-Item -LiteralPath $f["nsis_tauri_utils.dll"] -Destination "$unicode\nsis_tauri_utils.dll"
        $hay = Get-TreeDigest $montada
        if ($hay -ne $Arbol) {
            Stop-Tools "la carpeta NSIS que resulta no es la fijada: suma $hay, se esperaba $Arbol"
        }
        [IO.Directory]::Move($montada, $nsis)
    } finally {
        Remove-Tree $tmp
    }
    Write-Host "fijada: NSIS ($Arbol)"
}

function Invoke-Check {
    if (-not (Test-Path -LiteralPath $Cache -PathType Container)) {
        Stop-Tools "no existe la cache $Cache`: no hay nada que comprobar"
    }
    # Otra cosa aqui es algo que el packager bajo o extrajo por su cuenta.
    foreach ($e in (Get-Item -LiteralPath $Cache -Force).GetFileSystemInfos()) {
        if ($e.Name -ne "NSIS") { Stop-Tools "el packager uso tambien $($e.Name), que nadie ha fijado" }
    }
    $hay = Get-TreeDigest (Join-Path $Cache "NSIS")
    if ($hay -ne $Arbol) {
        Stop-Tools "la carpeta NSIS no es la fijada despues de empaquetar: suma '$hay', se esperaba $Arbol"
    }
    Write-Host "NSIS: el instalador se creo con las herramientas fijadas ($Arbol)"
}

if ($Resto.Count -gt 0 -or $Orden -notin @("prepare", "check", "where")) {
    Stop-Tools "uso: nsis-tools.ps1 prepare | nsis-tools.ps1 check | nsis-tools.ps1 where"
}
if ($Cache -eq "") {
    # Como `dirs::cache_dir()` en Windows: la carpeta conocida LocalAppData, NO `%LOCALAPPDATA%`.
    $base = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    if (-not $base) { Stop-Tools "no se sabe donde esta la cache de cargo-packager" }
    $Cache = Join-Path $base ".cargo-packager"
} else {
    $Cache = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Cache)
}
switch ($Orden) {
    "prepare" { Invoke-Prepare }
    "check" { Invoke-Check }
    "where" { Write-Output $Cache }
}
exit 0
