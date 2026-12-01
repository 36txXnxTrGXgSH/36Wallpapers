@echo off
rem Lance 36Wallpapers (compile en release si besoin), puis ferme cette fenetre.
rem L'appli se pilote ensuite depuis son icone pres de l'horloge.
rem Arguments transmis tels quels, ex. : demarrer.bat --backend vulkan --fps 30
setlocal
cd /d "%~dp0"
cargo build --release
if errorlevel 1 (
    echo Echec de la compilation. Si l'exe est verrouille, quittez 36Wallpapers via son icone.
    pause
    exit /b 1
)
start "" "target\release\36Wallpapers.exe" %*
endlocal
