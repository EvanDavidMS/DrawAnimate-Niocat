# Publica una versión nueva de DrawAnimate · Niocat.
#
#   .\publicar.ps1 0.2.0
#
# Sube la versión en Cargo.toml, hace commit, crea la etiqueta v0.2.0 y la sube.
# GitHub Actions compila, firma y publica el Release; las apps instaladas se
# actualizan solas la próxima vez que se abran.

param([Parameter(Mandatory = $true)][string]$Version)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Usa el formato 1.2.3 (sin la v)" }
if (git status --porcelain) { Write-Host "Hay cambios sin guardar; se incluirán en esta versión." -ForegroundColor Yellow }

$toml = Get-Content Cargo.toml -Raw
$toml = [regex]::Replace($toml, '(?m)^version = ".+"', "version = `"$Version`"", 1)
Set-Content Cargo.toml $toml -NoNewline

cargo test --release --bin DrawAnimate-Niocat
if ($LASTEXITCODE -ne 0) { throw "Las pruebas fallaron; no se publica." }

git add -A
git commit -m "Versión $Version"
git tag "v$Version"
git push
git push origin "v$Version"

Write-Host ""
Write-Host "Listo. GitHub está compilando v${Version}:" -ForegroundColor Green
Write-Host "https://github.com/EvanDavidMS/DrawAnimate-Niocat/actions"
