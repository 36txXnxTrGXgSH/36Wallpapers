# Genere les medias d'exemple (dossier exemples\) et, avec -Tests, les videos de test
# (donnees\test\) utilisees par les tests reels. Tout est dessine par programme avec
# FFmpeg (aucune photo ni capture reelle) : domaine public.
#
# Prerequis : installer.bat (FFmpeg dans bin\ffmpeg).
# Usage : powershell -ExecutionPolicy Bypass -File outils\generer-exemples.ps1 [-Tests]
param([switch]$Tests)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$ffmpeg = Join-Path $root 'bin\ffmpeg\bin\ffmpeg.exe'
if (-not (Test-Path $ffmpeg)) { throw "FFmpeg absent : lancer d'abord installer.bat" }

function Invoke-FFmpeg([string[]]$arguments) {
    & $ffmpeg -hide_banner -loglevel error -y @arguments
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg a echoue : $arguments" }
}

# H.264 logiciel (OpenH264) : lisible partout, sans carte graphique particuliere.
$h264 = @('-c:v', 'libopenh264', '-b:v', '5M', '-pix_fmt', 'yuv420p', '-movflags', '+faststart')

$out = Join-Path $root 'exemples'
New-Item -ItemType Directory -Force $out | Out-Null

Write-Host 'aurore-1080p.mp4 (degrade en spirale, 16:9)'
Invoke-FFmpeg (@('-f', 'lavfi', '-i',
    'gradients=s=1920x1080:r=30:d=12:c0=0x07122e:c1=0x14b38a:c2=0x6a3cff:c3=0x0b2a5a:c4=0x1fd0c0:nb_colors=5:type=spiral:speed=0.012:seed=36,vignette=PI/5') +
    $h264 + @((Join-Path $out 'aurore-1080p.mp4')))

Write-Host 'ocean-ultrawide-21x9.mp4 (plasma, 2560x1080)'
Invoke-FFmpeg (@('-f', 'lavfi', '-i',
    "nullsrc=s=640x270:r=30:d=12,format=gbrp,geq=r='70+35*sin(X/23+T*1.1)+25*sin((X+Y)/37+T*0.8)':g='120+50*sin(Y/19+T*0.9)+35*sin(X/41-T*0.7)':b='190+45*sin((X-Y)/29+T*1.2)+20*sin(Y/13-T)',scale=2560:1080:flags=bicubic") +
    $h264 + @((Join-Path $out 'ocean-ultrawide-21x9.mp4')))

Write-Host 'fractale-zoom.mp4 (Mandelbrot, 16:9)'
Invoke-FFmpeg (@('-f', 'lavfi', '-i',
    'mandelbrot=s=640x360:rate=30:maxiter=600:start_scale=3:end_scale=0.003:end_pts=360:start_x=-0.743643887037151:start_y=0.13182590420533:inner=period,trim=end=12,scale=1920:1080:flags=lanczos') +
    $h264 + @((Join-Path $out 'fractale-zoom.mp4')))

Write-Host 'nuances-portrait-9x16.mp4 (degrade radial, mobile)'
Invoke-FFmpeg (@('-f', 'lavfi', '-i',
    'gradients=s=1080x1920:r=30:d=12:c0=0x2b0a3d:c1=0xff7a59:c2=0xffc14d:c3=0x3d1a6e:nb_colors=4:type=radial:speed=0.02:seed=9') +
    $h264 + @((Join-Path $out 'nuances-portrait-9x16.mp4')))

Write-Host 'spectre-musical.mp4 (accord synthetique + spectre, avec son)'
$chord = "0.06*sin(2*PI*110*t)+0.09*sin(2*PI*220*t)*pow(abs(sin(PI*(t*0.75-0/8))),6)+0.09*sin(2*PI*261.63*t)*pow(abs(sin(PI*(t*0.75-1/8))),6)+0.09*sin(2*PI*329.63*t)*pow(abs(sin(PI*(t*0.75-2/8))),6)+0.09*sin(2*PI*392*t)*pow(abs(sin(PI*(t*0.75-3/8))),6)+0.09*sin(2*PI*440*t)*pow(abs(sin(PI*(t*0.75-4/8))),6)+0.09*sin(2*PI*523.25*t)*pow(abs(sin(PI*(t*0.75-5/8))),6)+0.09*sin(2*PI*659.25*t)*pow(abs(sin(PI*(t*0.75-6/8))),6)+0.09*sin(2*PI*783.99*t)*pow(abs(sin(PI*(t*0.75-7/8))),6)"
# Canal droit decale : le spectre se colore selon la difference gauche/droite.
$chord2 = $chord.Replace('t*0.75', 't*0.6')
Invoke-FFmpeg (@('-f', 'lavfi', '-i', "aevalsrc='$chord|$chord2':s=48000:d=12",
    '-filter_complex', '[0:a]asplit[a1][a2];[a1]showcqt=s=1920x1080:r=30:bar_g=2:sono_g=4[v]',
    '-map', '[v]', '-map', '[a2]') + $h264 + @('-c:a', 'aac', '-b:a', '160k', (Join-Path $out 'spectre-musical.mp4')))

Write-Host 'jeu-de-la-vie.gif (automate cellulaire, GIF anime)'
Invoke-FFmpeg @('-f', 'lavfi', '-i',
    'life=s=240x135:mold=10:r=12:ratio=0.12:death_color=#203060:life_color=#ffaa28:mold_color=#101828,trim=end=8,scale=480:270:flags=neighbor,split[a][b];[a]palettegen[p];[b][p]paletteuse',
    (Join-Path $out 'jeu-de-la-vie.gif'))

Write-Host 'spirale-mandelbrot.png (image fixe 2560x1440)'
Invoke-FFmpeg @('-f', 'lavfi', '-i',
    'mandelbrot=s=2560x1440:maxiter=2000:start_x=-0.743643887037151:start_y=0.13182590420533:start_scale=0.004:inner=period',
    '-frames:v', '1', (Join-Path $out 'spirale-mandelbrot.png'))

if ($Tests) {
    $t = Join-Path $root 'donnees\test'
    New-Item -ItemType Directory -Force $t | Out-Null
    Write-Host 'Videos de test (donnees\test)'
    Invoke-FFmpeg (@('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=60:d=10') + $h264 + @((Join-Path $t 'test_1080p60.mp4')))
    Invoke-FFmpeg (@('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=60:d=10', '-f', 'lavfi', '-i', 'sine=f=440:d=10:sample_rate=48000') +
        $h264 + @('-c:a', 'aac', '-ac', '2', (Join-Path $t 'test_1080p60_son.mp4')))
    Invoke-FFmpeg @('-f', 'lavfi', '-i', 'testsrc2=s=1280x720', '-frames:v', '1', (Join-Path $t 'test_image.png'))
    Invoke-FFmpeg @('-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=10:d=3', (Join-Path $t 'test_anim.gif'))
}
Write-Host 'Termine.'
