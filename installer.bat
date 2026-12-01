@echo off
rem Installe FFmpeg et libclang dans bin\ (rien sur le systeme), puis compile 36Wallpapers.
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0installer.ps1"
if errorlevel 1 (
    echo Echec de l'installation des dependances.
    pause
    exit /b 1
)
cargo build --release
if errorlevel 1 (
    echo Echec de la compilation.
    pause
    exit /b 1
)
echo Installation terminee. Lancez demarrer.bat
pause
endlocal
