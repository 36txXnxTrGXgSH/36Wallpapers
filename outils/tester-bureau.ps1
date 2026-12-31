# Essai reel : le fond anime reste devant le fond de Windows et derriere les icones.
#
# Lance une copie portable jetable de l'appli (la configuration de l'utilisateur n'est ni
# lue ni modifiee), puis fait ce que fait Explorer quand on change de fond Windows : sa
# fenetre repasse devant. L'appli doit remettre l'ordre toute seule. Environ 15 s.
#
#   .\outils\tester-bureau.ps1 [-Version debug]
#
# Code de sortie : nombre de verifications en echec. Fichier sans accents (PowerShell 5.1).

param([string]$Version = 'release')

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$build = Join-Path $root "target\$Version"
if (Get-Process -Name '36Wallpapers' -ErrorAction SilentlyContinue) {
    Write-Host '36Wallpapers tourne deja : fermez-le (icone, Quitter) avant cet essai.' -ForegroundColor Yellow
    exit 99
}
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Ordre {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
    static List<KeyValuePair<string, IntPtr>> Enfants() {
        var r = new List<KeyValuePair<string, IntPtr>>();
        for (var h = GetWindow(FindWindow("Progman", null), 5); h != IntPtr.Zero; h = GetWindow(h, 2)) {
            var s = new StringBuilder(128); GetClassName(h, s, 128); r.Add(new KeyValuePair<string, IntPtr>(s.ToString(), h));
        }
        return r;
    }
    public static string Liste() { return string.Join(" > ", Enfants().ConvertAll(e => e.Key).ToArray()); }
    static int Rang(string c) { return Enfants().FindIndex(e => e.Key == c); }
    public static bool Moderne() { return Rang("SHELLDLL_DefView") >= 0 && Rang("WorkerW") >= 0; }
    public static bool Juste() {
        int i = Rang("SHELLDLL_DefView"), s = Rang("36WallpapersSurface"), w = Rang("WorkerW");
        return s >= 0 && i < s && s < w;
    }
    public static void FondWindowsDevant() {
        var e = Enfants(); IntPtr i = e.Find(x => x.Key == "SHELLDLL_DefView").Value, w = e.Find(x => x.Key == "WorkerW").Value;
        SetWindowPos(w, i, 0, 0, 0, 0, 0x13);
    }
}
'@
if (-not [Ordre]::Moderne()) { Write-Host 'Ancienne disposition du bureau : rien a essayer.'; exit 0 }

$script:echecs = 0
function Check([string]$name, [bool]$ok, [string]$detail) {
    if (-not $ok) { $script:echecs++ }
    Write-Host ("{0}  {1}{2}" -f $(if ($ok) { 'OK    ' } else { 'ECHEC ' }), $name, $(if ($detail) { " ($detail)" }))
}
function Wait-Order([double]$seconds) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while (-not [Ordre]::Juste() -and $watch.Elapsed.TotalSeconds -lt $seconds) { Start-Sleep -Milliseconds 5 }
    return $watch.ElapsedMilliseconds
}

$work = Join-Path $env:TEMP "36w-bureau-$PID"
New-Item -ItemType Directory -Force (Join-Path $work 'donnees') | Out-Null
Copy-Item (Join-Path $build '36Wallpapers.exe'), (Join-Path $build '*.dll') $work
Set-Content (Join-Path $work 'LISEZ-MOI.md') 'copie d essai' -Encoding ascii
$video = (Join-Path $root 'exemples\aurore-1080p.mp4').Replace('\', '/')
$config = "version = 1`nactive = true`nnotifications = false`nvideo = `"$video`"`n[audio]`nenabled = false`n"
[IO.File]::WriteAllText((Join-Path $work 'donnees\config.toml'), $config, (New-Object Text.UTF8Encoding $false))
$app = Start-Process (Join-Path $work '36Wallpapers.exe') -WorkingDirectory $work -PassThru
try {
    $ms = Wait-Order 20
    Check 'Fond anime entre les icones et le fond de Windows' ([Ordre]::Juste()) "$ms ms"
    Write-Host "        $([Ordre]::Liste())"
    foreach ($i in 1..3) {
        Start-Sleep -Milliseconds 900
        [Ordre]::FondWindowsDevant()
        $hidden = -not [Ordre]::Juste()
        $ms = Wait-Order 4
        Check "Fond de Windows repasse devant, essai $i : ordre retabli" ($hidden -and [Ordre]::Juste()) "$ms ms"
    }
    Check 'Appli toujours la' (-not $app.HasExited)
}
finally {
    if (-not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
}
$log = Get-ChildItem $work -Recurse -Filter '*.log*' | Sort-Object LastWriteTime | Select-Object -Last 1
$bad = @(Get-Content $log.FullName | Where-Object { $_ -match ' (WARN|ERROR) ' })
Check 'Journal sans erreur ni avertissement' ($bad.Count -eq 0) ($bad | Select-Object -First 1)
Remove-Item $work -Recurse -Force
exit $script:echecs
