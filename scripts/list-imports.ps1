<#
.SYNOPSIS
  Lista las DLL que importa un .exe de Windows (tabla de importacion normal y diferida).
.DESCRIPTION
  Sirve para comprobar que ColibriIMG.exe no depende del runtime de Visual C++
  (VCRUNTIME140*.dll, MSVCP*.dll, api-ms-win-crt-*), que no viene de serie en todos los PC.
  Sale con codigo 1 si encuentra alguna.
.EXAMPLE
  powershell -File scripts\list-imports.ps1 target\release\colibri-img.exe
#>
param([Parameter(Mandatory = $true)][string]$Path)

$ErrorActionPreference = 'Stop'
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $Path))

function U16([int]$o) { [BitConverter]::ToUInt16($bytes, $o) }
function U32([int]$o) { [BitConverter]::ToUInt32($bytes, $o) }

$pe = U32 0x3C
if ([System.Text.Encoding]::ASCII.GetString($bytes, $pe, 4) -ne "PE`0`0") { throw 'No es un PE valido.' }
$sectionCount = U16 ($pe + 6)
$optionalSize = U16 ($pe + 20)
$optional = $pe + 24
$magic = U16 $optional
$dirBase = if ($magic -eq 0x20B) { $optional + 112 } else { $optional + 96 }
$sections = 0..($sectionCount - 1) | ForEach-Object {
    $s = $optional + $optionalSize + 40 * $_
    [pscustomobject]@{ Va = U32 ($s + 12); Size = [Math]::Max((U32 ($s + 8)), (U32 ($s + 16))); Raw = U32 ($s + 20) }
}

function ToOffset([uint32]$rva) {
    foreach ($s in $sections) {
        if ($rva -ge $s.Va -and $rva -lt $s.Va + $s.Size) { return [int]($rva - $s.Va + $s.Raw) }
    }
    throw "RVA fuera de las secciones: $rva"
}

function ReadName([uint32]$rva) {
    $o = ToOffset $rva
    $end = $o
    while ($bytes[$end] -ne 0) { $end++ }
    [System.Text.Encoding]::ASCII.GetString($bytes, $o, $end - $o)
}

$names = New-Object System.Collections.Generic.List[string]
# Directorio 1: importaciones. Directorio 13: importaciones diferidas.
$imp = U32 ($dirBase + 8 * 1)
if ($imp -ne 0) {
    $o = ToOffset $imp
    while ((U32 ($o + 12)) -ne 0) { $names.Add((ReadName (U32 ($o + 12)))); $o += 20 }
}
$delay = U32 ($dirBase + 8 * 13)
if ($delay -ne 0) {
    $o = ToOffset $delay
    while ((U32 ($o + 4)) -ne 0) { $names.Add("$(ReadName (U32 ($o + 4))) (diferida)"); $o += 32 }
}

$names | Sort-Object -Unique | ForEach-Object { $_ }
$bad = $names | Where-Object { $_ -match '^(vcruntime|msvcp|vcomp|concrt|ucrtbase|api-ms-win-crt)' }
if ($bad) {
    Write-Error "Depende del runtime de Visual C++ o UCRT: $($bad -join ', ')"
    exit 1
}
Write-Host "OK: no hay dependencias del runtime de Visual C++." -ForegroundColor Green
