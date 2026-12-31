# Prepare la distribution de 36Wallpapers dans dist\ :
#  - 36Wallpapers-<version>-portable.zip : tout dans un dossier, donnees a cote de l'exe
#  - 36Wallpapers-<version>.msi (option -Msi) : installation par utilisateur, sans droits
#    administrateur ; donnees dans %LOCALAPPDATA%\36Wallpapers
# Prerequis du MSI : WiX 3 dans bin\wix (installer.ps1 -Wix). Fichier sans accents.

# Les modeles de detection viennent de modeles\ (ou du dossier donne par -Modeles).
# -SansModeles : zip sans eux (CI de GitHub, qui ne les a pas). Incompatible avec -Msi.

param([switch]$Msi, [string]$Modeles = '', [switch]$SansModeles)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Set-Location $root

if (-not $Modeles) { $Modeles = Join-Path $root 'modeles' }
if ($SansModeles -and $Msi) { throw 'Le MSI contient les modeles : enlevez -SansModeles.' }
$models = @('decor.onnx', 'visage.onnx', 'visage-dessine.onnx', 'personnage-dessine.onnx', 'corps.onnx', 'animal.onnx')
if ($SansModeles) { $models = @() }
foreach ($m in $models) {
    if (-not (Test-Path (Join-Path $Modeles $m))) { throw "Modele absent : $m (voir docs\MODELES.md, option -Modeles)" }
}

$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "36Wallpapers $version : compilation release..."
# Chemins de compilation retires de l'exe (messages d'erreur internes) : ni dossier du
# projet ni cache cargo de la machine qui compile.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
# Variable « encodee » (separateur 0x1F) : le chemin du projet peut contenir des espaces.
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = (@("--remap-path-prefix=$root=36Wallpapers", "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustupHome=rustup") -join [char]0x1F)
# cargo ecrit sa progression sur stderr : pas une erreur pour PowerShell.
$ErrorActionPreference = 'Continue'
cargo build --release 2>&1 | ForEach-Object { "$_" }
$ErrorActionPreference = 'Stop'
$env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
if ($LASTEXITCODE -ne 0) { throw "Echec de la compilation (l'exe est peut-etre en cours d'execution)." }

$release = Join-Path $root 'target\release'
$dist = Join-Path $root 'dist'
$name = "36Wallpapers-$version"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage, (Join-Path $stage 'docs'), (Join-Path $stage 'licences'), (Join-Path $stage 'modeles') | Out-Null

$files = @('36Wallpapers.exe', 'avcodec-63.dll', 'avformat-63.dll', 'avutil-61.dll', 'swresample-7.dll', 'swscale-10.dll')
foreach ($f in $files) { Copy-Item (Join-Path $release $f) $stage }
Copy-Item (Join-Path $root 'LISEZ-MOI.md') (Join-Path $stage 'docs\LISEZ-MOI.md')
Copy-Item (Join-Path $root 'docs\ANALYSE.md') (Join-Path $stage 'docs\ANALYSE.md')
Copy-Item (Join-Path $root 'docs\ARCHITECTURE.md') (Join-Path $stage 'docs\ARCHITECTURE.md')
foreach ($m in $models) { Copy-Item (Join-Path $Modeles $m) (Join-Path $stage 'modeles') }
Copy-Item (Join-Path $root 'docs\CONNECTEURS.md') (Join-Path $stage 'docs\CONNECTEURS.md')
Copy-Item (Join-Path $root 'docs\MODELES.md') (Join-Path $stage 'docs\MODELES.md')
Copy-Item (Join-Path $root 'NOTICE.md') (Join-Path $stage 'licences\NOTICE.md')
# Toutes les licences des modeles dans un seul fichier.
if (-not $SansModeles) { Get-ChildItem (Join-Path $Modeles 'licences') -Filter *.txt | Sort-Object Name | ForEach-Object {
    "===== $($_.BaseName) ====="
    Get-Content $_.FullName -Encoding UTF8
    ''
} | Set-Content (Join-Path $stage 'licences\Modeles.txt') -Encoding UTF8 }
Copy-Item (Join-Path $root 'bin\ffmpeg\LICENSE.txt') (Join-Path $stage 'licences\FFmpeg-LGPL.txt')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'licences\36Wallpapers.txt')
$ffmpegVersion = (Get-Content (Join-Path $root 'bin\VERSIONS.txt') | Select-String '^FFmpeg').Line
@"
36Wallpapers $version

Ce logiciel utilise FFmpeg (https://ffmpeg.org), sous licence LGPL v3 ou ulterieure,
lie dynamiquement (DLL avcodec, avformat, avutil, swresample, swscale), sans modification.
Version : $ffmpegVersion
Sources : https://github.com/BtbN/FFmpeg-Builds et https://ffmpeg.org/download.html
Texte de la licence : FFmpeg-LGPL.txt. Les DLL peuvent etre remplacees par toute version
compatible de FFmpeg 9.x.

Les modeles de detection (dossier modeles) gardent leur licence : voir Modeles.txt et docs\MODELES.md.
AnimatedWall (MIT, Cateye-dev) : voir NOTICE.md.

Les bibliotheques Rust utilisees et leurs licences sont listees par :
  cargo deny list   (voir deny.toml a la racine des sources)
"@ | Set-Content (Join-Path $stage 'licences\AVIS.txt') -Encoding UTF8

# --- Zip portable : le LISEZ-MOI a cote de l'exe active le mode portable. ---
$portable = Join-Path $dist "$name-portable"
if (Test-Path $portable) { Remove-Item $portable -Recurse -Force }
Copy-Item $stage $portable -Recurse
Copy-Item (Join-Path $root 'LISEZ-MOI.md') (Join-Path $portable 'LISEZ-MOI.md')
$zip = Join-Path $dist "$name-portable.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $portable '*') -DestinationPath $zip -CompressionLevel Optimal
Remove-Item $portable -Recurse -Force
Write-Host ("Zip portable : {0} ({1:N1} Mo)" -f $zip, ((Get-Item $zip).Length / 1MB))

# --- MSI ---
if ($Msi) {
    $wix = Join-Path $root 'bin\wix'
    $candle = Join-Path $wix 'candle.exe'
    $light = Join-Path $wix 'light.exe'
    if (-not (Test-Path $candle)) { throw "WiX absent : lancer d'abord .\installer.ps1 -Wix" }
    $obj = Join-Path $dist "$name.wixobj"
    $msiPath = Join-Path $dist "$name.msi"
    & $candle -nologo "-dVersion=$version" "-dSource=$stage" -out $obj (Join-Path $root 'packaging\36Wallpapers.wxs')
    if ($LASTEXITCODE -ne 0) { throw "candle a echoue" }
    # ICE91 : avertissement normal pour une installation par utilisateur.
    & $light -nologo -sice:ICE91 -cultures:fr-fr -out $msiPath $obj
    if ($LASTEXITCODE -ne 0) { throw "light a echoue" }
    Remove-Item $obj, (Join-Path $dist "$name.wixpdb") -ErrorAction SilentlyContinue
    Write-Host ("MSI : {0} ({1:N1} Mo)" -f $msiPath, ((Get-Item $msiPath).Length / 1MB))
}
Remove-Item $stage -Recurse -Force
