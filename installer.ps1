# Installe dans bin\ les dependances natives de 36Wallpapers (rien sur le systeme) :
#  - bin\ffmpeg : FFmpeg 9.1 LGPL "shared" (DLL + en-tetes + .lib), build BtbN
#  - bin\llvm   : libclang.dll, utilise par bindgen a la COMPILATION seulement
# Relancer le script remplace les versions presentes. Fichier sans accents (PowerShell 5.1).

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest est 10x plus lent avec la barre
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = $PSScriptRoot
$bin = Join-Path $root 'bin'
$tmp = Join-Path $bin '_telechargements'
New-Item -ItemType Directory -Force $bin, $tmp | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem

# --- FFmpeg ----------------------------------------------------------------------------
$ffmpegName = 'ffmpeg-n9.1-latest-win64-lgpl-shared-9.1'
$ffmpegUrl = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/$ffmpegName.zip"
$ffmpegZip = Join-Path $tmp "$ffmpegName.zip"
$ffmpegDir = Join-Path $bin 'ffmpeg'

Write-Host "Telechargement de FFmpeg 9.1 (~80 Mo)..."
Invoke-WebRequest -Uri $ffmpegUrl -OutFile $ffmpegZip -UseBasicParsing
$ffmpegHash = (Get-FileHash $ffmpegZip -Algorithm SHA256).Hash

Write-Host "Extraction de FFmpeg..."
if (Test-Path $ffmpegDir) { Remove-Item $ffmpegDir -Recurse -Force }
[IO.Compression.ZipFile]::ExtractToDirectory($ffmpegZip, $tmp)
Move-Item (Join-Path $tmp $ffmpegName) $ffmpegDir
foreach ($required in 'include\libavcodec\avcodec.h', 'lib\avcodec.lib', 'bin\ffmpeg.exe') {
    if (-not (Test-Path (Join-Path $ffmpegDir $required))) { throw "FFmpeg incomplet : $required manquant" }
}

# --- libclang --------------------------------------------------------------------------
# Paquet PyPI "libclang" 18.1.1 (roue Windows = archive zip), empreinte verifiee.
$clangUrl = 'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl'
$clangSha = '4DD2D3B82FAB35E2BF9CA717D7B63AC990A3519C7E312F19FA8E86DCC712F7FB'
$clangWhl = Join-Path $tmp 'libclang.whl'
$llvmDir = Join-Path $bin 'llvm'

Write-Host "Telechargement de libclang 18.1.1 (~26 Mo)..."
Invoke-WebRequest -Uri $clangUrl -OutFile $clangWhl -UseBasicParsing
if ((Get-FileHash $clangWhl -Algorithm SHA256).Hash -ne $clangSha) { throw "Empreinte SHA-256 de libclang invalide" }

New-Item -ItemType Directory -Force $llvmDir | Out-Null
$zip = [IO.Compression.ZipFile]::OpenRead($clangWhl)
try {
    $entry = $zip.Entries | Where-Object { $_.FullName -like '*clang/native/libclang.dll' } | Select-Object -First 1
    if (-not $entry) { throw "libclang.dll absent de l'archive" }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $llvmDir 'libclang.dll'), $true)
} finally { $zip.Dispose() }

# --- Nettoyage et trace ----------------------------------------------------------------
Remove-Item $tmp -Recurse -Force
@(
    "Installe le $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
    "FFmpeg   : $ffmpegName (BtbN, tag latest) SHA256=$ffmpegHash"
    "libclang : 18.1.1 (PyPI) SHA256=$clangSha"
) | Set-Content (Join-Path $bin 'VERSIONS.txt') -Encoding ASCII

Write-Host "OK : dependances installees dans $bin"
