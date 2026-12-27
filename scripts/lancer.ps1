# Compile Cahier en version optimisee puis l'ouvre.
# Usage : .\scripts\lancer.ps1 [fichier.dpr]
param([string]$Fichier)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot

$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }

& $cargo build --release --manifest-path (Join-Path $racine 'Cargo.toml') -p cahier-app
if ($LASTEXITCODE -ne 0) { throw 'La compilation a echoue.' }

$exe = Join-Path $racine 'target\release\cahier.exe'
if ($Fichier) {
    Start-Process -FilePath $exe -ArgumentList ('"{0}"' -f (Resolve-Path -LiteralPath $Fichier).Path)
} else {
    Start-Process -FilePath $exe
}
