<#
.SYNOPSIS
  Empaqueta la version release: dist\ColibriIMG.exe y dist\ColibriIMG-v<version>-windows-x64.zip
  (con ColibriIMG.exe, ColibriIMG-modo-seguro.cmd, README.md y LEEME.txt en la raiz). Comprueba antes que el .exe no importe
  el runtime de Visual C++.
#>
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$exe = 'target\release\colibri-img.exe'
& powershell -NoProfile -File scripts\list-imports.ps1 $exe
if ($LASTEXITCODE -ne 0) { throw 'El ejecutable depende del runtime de Visual C++.' }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item $exe dist\ColibriIMG.exe -Force
$stage = Join-Path $env:TEMP "colibri-pack-$version"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage | Out-Null
Copy-Item dist\ColibriIMG.exe, packaging\ColibriIMG-modo-seguro.cmd, README.md, packaging\LEEME.txt $stage
$zip = "dist\ColibriIMG-v$version-windows-x64.zip"
Remove-Item $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path "$stage\*" -DestinationPath $zip
Remove-Item $stage -Recurse -Force
Write-Host "Listo: $zip"