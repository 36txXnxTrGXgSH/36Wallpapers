# Outils de developpement de 36Wallpapers, installes dans bin\ (rien sur le systeme) :
#  - bin\wix    : WiX Toolset 3.14.1 (binaires officiels), pour construire le MSI
#  - bin\outils : cargo-deny et cargo-audit (licences, failles connues des dependances)
# Utilises par empaqueter.ps1 -Msi et verifier.ps1. Fichier sans accents (PowerShell 5.1).

param([switch]$SansCargo)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = $PSScriptRoot
$bin = Join-Path $root 'bin'
$tmp = Join-Path $bin '_telechargements'
New-Item -ItemType Directory -Force $bin, $tmp | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem

# --- WiX 3.14.1 --------------------------------------------------------------------------
$wixUrl = 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip'
$wixZip = Join-Path $tmp 'wix314-binaries.zip'
$wixDir = Join-Path $bin 'wix'
Write-Host "Telechargement de WiX 3.14.1 (~40 Mo)..."
Invoke-WebRequest -Uri $wixUrl -OutFile $wixZip -UseBasicParsing
$wixHash = (Get-FileHash $wixZip -Algorithm SHA256).Hash
if (Test-Path $wixDir) { Remove-Item $wixDir -Recurse -Force }
[IO.Compression.ZipFile]::ExtractToDirectory($wixZip, $wixDir)
if (-not (Test-Path (Join-Path $wixDir 'candle.exe'))) { throw "WiX incomplet : candle.exe manquant" }
Write-Host "WiX : SHA256=$wixHash"

# --- cargo-deny, cargo-audit -------------------------------------------------------------
if (-not $SansCargo) {
    $outils = Join-Path $bin 'outils'
    Write-Host "Compilation de cargo-deny et cargo-audit dans bin\outils (quelques minutes)..."
    # cargo ecrit sa progression sur stderr : pas une erreur pour PowerShell.
    $ErrorActionPreference = 'Continue'
    cargo install --locked --root $outils cargo-deny cargo-audit 2>&1 | ForEach-Object { "$_" }
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw "cargo install a echoue" }
}

Remove-Item $tmp -Recurse -Force
Add-Content (Join-Path $bin 'VERSIONS.txt') "WiX      : 3.14.1 (wix3141rtm) SHA256=$wixHash" -Encoding ASCII
Write-Host "OK : outils installes dans $bin"
