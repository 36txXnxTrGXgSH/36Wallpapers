# Verification complete avant livraison (la meme que la CI) :
#   1. format (cargo fmt --check)
#   2. clippy sans aucun avertissement (-D warnings)
#   3. tests (dont, avec -Complet, les tests reels : videos de test, NVENC, corbeille...)
#   4. documentation sans avertissement (cargo doc)
#   5. dependances : licences, failles connues, sources (cargo deny, cargo audit, si installes)
# Code de sortie non nul au premier echec. Fichier sans accents (PowerShell 5.1).

param([switch]$Complet)

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$deny = Join-Path $PSScriptRoot 'bin\outils\bin\cargo-deny.exe'
$audit = Join-Path $PSScriptRoot 'bin\outils\bin\cargo-audit.exe'

function Step([string]$title, [scriptblock]$cmd) {
    Write-Host ""
    Write-Host "=== $title ===" -ForegroundColor Cyan
    # Les outils Rust ecrivent leur progression sur stderr : pas une erreur ici.
    $ErrorActionPreference = 'Continue'
    & $cmd 2>&1 | ForEach-Object { "$_" }
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) {
        Write-Host "ECHEC : $title" -ForegroundColor Red
        exit $code
    }
    Write-Host "OK : $title" -ForegroundColor Green
}

$started = Get-Date
Step "Format" { cargo fmt --all -- --check }
Step "Clippy" { cargo clippy --all-targets -- -D warnings }
Step "Tests" { cargo test --workspace }
if ($Complet) {
    Step "Tests reels (videos de test, GPU)" { cargo test --workspace --release -- --ignored --test-threads 1 }
}
Step "Documentation" { $env:RUSTDOCFLAGS = '-D warnings'; cargo doc --no-deps --workspace }
if (Test-Path $audit) {
    Step "Failles connues (cargo audit)" { & $audit audit }
}
if (Test-Path $deny) {
    Step "Dependances (cargo deny)" { & $deny check }
} else {
    Write-Host "cargo-deny absent (installer-outils.ps1) : verification des dependances sautee." -ForegroundColor Yellow
}
Write-Host ""
Write-Host ("Tout est vert en {0:N0} s." -f ((Get-Date) - $started).TotalSeconds) -ForegroundColor Green
