# Essai reel de la pause : le fond doit rester en place quand des fenetres le cachent.
#
# Lance une copie portable jetable de l'appli (la configuration de l'utilisateur n'est ni
# lue ni modifiee) et la cache avec des fenetres temoins placees tout au fond, sans prendre
# le focus. Les autres fenetres du PC sont ignorees (option --fenetres-de).
#
#   .\outils\tester-pause.ps1               essai complet (environ 1 min)
#   .\outils\tester-pause.ps1 -Images dossier   garde les images du bureau (diagnostic)
#   .\outils\tester-pause.ps1 -Video a.36scene -Autre b.36scene
#       meme essai avec une scene, puis enregistrement d'une autre version par dessus
#   -Version debug : essaie target\debug au lieu de target\release
#
# Code de sortie : nombre de verifications en echec. Fichier sans accents (PowerShell 5.1).

param([string]$Video = '', [string]$Images = '', [string]$Autre = '', [string]$Version = 'release')

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$release = Join-Path $root "target\$Version"
if (-not $Video) { $Video = Join-Path $root 'exemples\aurore-1080p.mp4' }
if (Get-Process -Name '36Wallpapers' -ErrorAction SilentlyContinue) {
    Write-Host '36Wallpapers tourne deja : fermez-le (icone, Quitter) avant cet essai.' -ForegroundColor Yellow
    exit 99
}

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System; using System.Collections.Generic; using System.Drawing; using System.Drawing.Imaging;
using System.Runtime.InteropServices; using System.Text; using System.Windows.Forms;
public class Temoin : Form {
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
    public Temoin(int x, int y, int w, int h) {
        FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; ShowInTaskbar = false;
        BackColor = Color.FromArgb(40, 60, 80); Bounds = new Rectangle(x, y, w, h);
    }
    protected override bool ShowWithoutActivation { get { return true; } }
    // Tout au fond, sans activer : les fenetres de l'utilisateur restent devant.
    public void Place(int x, int y, int w, int h) { SetWindowPos(Handle, (IntPtr)1, x, y, w, h, 0x0010); }
}
public static class Bureau {
    delegate bool Enum(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Enum f, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Enum f, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
    struct RECT { public int L, T, R, B; }
    static string Cls(IntPtr h) { var s = new StringBuilder(128); GetClassName(h, s, 128); return s.ToString(); }
    // Surfaces du fond anime (fenetres enfants du bureau), visibles.
    public static string Surfaces() {
        var found = new SortedSet<long>();
        EnumWindows((h, l) => {
            var c = Cls(h);
            if (c == "Progman" || c == "WorkerW")
                EnumChildWindows(h, (k, m) => { if (Cls(k) == "36WallpapersSurface" && IsWindowVisible(k)) found.Add(k.ToInt64()); return true; }, IntPtr.Zero);
            return true;
        }, IntPtr.Zero);
        return string.Join(",", found);
    }
    // Image du bureau seul, meme cache par des fenetres (PW_RENDERFULLCONTENT).
    public static Bitmap Image() {
        var h = FindWindow("Progman", null); RECT r; GetWindowRect(h, out r);
        var b = new Bitmap(r.R - r.L, r.B - r.T, PixelFormat.Format32bppRgb);
        using (var g = Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
        return b;
    }
    // Ecart moyen (0 a 255) entre deux images, sur une grille de points.
    public static double Ecart(Bitmap a, Bitmap b) {
        double sum = 0; int n = 0;
        for (int y = 5; y < Math.Min(a.Height, b.Height); y += 23) for (int x = 5; x < Math.Min(a.Width, b.Width); x += 23) {
            Color p = a.GetPixel(x, y), q = b.GetPixel(x, y);
            sum += (Math.Abs(p.R - q.R) + Math.Abs(p.G - q.G) + Math.Abs(p.B - q.B)) / 3.0; n++;
        }
        return n == 0 ? 0 : sum / n;
    }
    public static double Lumiere(Bitmap a) { using (var noir = new Bitmap(a.Width, a.Height)) { using (var g = Graphics.FromImage(noir)) g.Clear(Color.Black); return Ecart(a, noir); } }
}
'@
[void][Bureau]::SetProcessDpiAwarenessContext([IntPtr](-4))

$script:fails = 0
function Check([string]$what, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:fails++ }
    $color = if ($ok) { 'Green' } else { 'Red' }
    $state = if ($ok) { 'OK   ' } else { 'ECHEC' }
    Write-Host ("{0} {1}  {2}" -f $state, $what, $detail) -ForegroundColor $color
}
function Wait-Ms([int]$ms) {
    $end = [DateTime]::UtcNow.AddMilliseconds($ms)
    while ([DateTime]::UtcNow -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 }
}
function Read-Journal {
    $file = Get-ChildItem (Join-Path $work 'logs') -Filter '36wallpapers.log*' -ErrorAction SilentlyContinue | Select-Object -Last 1
    if (-not $file) { return @() }
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', 'ReadWrite,Delete')
    try { (New-Object IO.StreamReader($stream, [Text.Encoding]::UTF8)).ReadToEnd() -split "`n" } finally { $stream.Dispose() }
}
# Premiere ligne du journal posterieure a $since qui contient $pattern ; attend au plus $ms.
function Find-Line([string]$pattern, [DateTime]$since, [int]$ms = 3000) {
    $end = [DateTime]::UtcNow.AddMilliseconds($ms)
    do {
        foreach ($line in (Read-Journal)) {
            if ($line -match '^(\S+Z)\s' ) {
                $at = [DateTime]::Parse($Matches[1], $null, 'AdjustToUniversal')
                if ($at -ge $since -and $line -match $pattern) { return [pscustomobject]@{ At = $at; Text = $line.Trim() } }
            }
        }
        Wait-Ms 50
    } while ([DateTime]::UtcNow -lt $end)
    return $null
}
function Get-VramMb {
    $path = "\GPU Process Memory(pid_$($app.Id)_*)\Dedicated Usage"
    try { [math]::Round(((Get-Counter $path -ErrorAction Stop).CounterSamples | Measure-Object CookedValue -Sum).Sum / 1MB) } catch { -1 }
}
function Save-Image($bitmap, [string]$name) {
    if ($Images) { [void](New-Item -ItemType Directory -Force $Images); $bitmap.Save((Join-Path (Resolve-Path $Images) "$name.png")) }
}

# --- copie portable jetable ---
$work = Join-Path ([IO.Path]::GetTempPath()) ("36wallpapers-essai-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
[void](New-Item -ItemType Directory "$work\donnees")
Copy-Item "$release\36Wallpapers.exe", "$release\*.dll" $work
$scene = $Video -like '*.36scene'
if ($scene) {
    # Copie : l'essai remplace le fichier.
    Copy-Item -LiteralPath $Video "$work\essai.36scene"
    $Video = "$work\essai.36scene"
}
Set-Content "$work\LISEZ-MOI.md" 'Copie d''essai.' -Encoding ascii
$config = @"
version = 1
active = true
video = '$Video'
max_fps = 60
notifications = false

[performance]
profile = "custom"
deep_sleep_s = 3
"@
[IO.File]::WriteAllText("$work\donnees\config.toml", $config, (New-Object Text.UTF8Encoding($false)))

$app = $null
$windows = @()
try {
    $begin = [DateTime]::UtcNow
    $app = Start-Process "$work\36Wallpapers.exe" -ArgumentList '--logs', 'debug', '--duree', '150', '--fenetres-de', $PID -PassThru -WindowStyle Hidden
    Check 'demarrage du rendu' ($null -ne (Find-Line $(if ($scene) { 'sc.ne d.marr.e' } else { 'premier format d.image' }) $begin 10000))
    Wait-Ms 1500
    $surfaces = [Bureau]::Surfaces()
    Check 'surfaces du fond presentes' ($surfaces -ne '') $surfaces
    $a = [Bureau]::Image(); Wait-Ms 700; $b = [Bureau]::Image()
    $visible = [Bureau]::Lumiere($a) -gt 2
    $moves = [Bureau]::Ecart($a, $b)
    Check 'le fond bouge avant la pause' ($visible -and $moves -gt 0.05) ("ecart {0:N2}" -f $moves)
    Save-Image $a 'avant'

    # --- 1. deux fenetres cote a cote sur chaque ecran ---
    $screens = [Windows.Forms.Screen]::AllScreens
    $t = [DateTime]::UtcNow
    foreach ($s in $screens) {
        $w = $s.WorkingArea; $half = [int]($w.Width / 2)
        foreach ($r in @(@($w.X, $half), @(($w.X + $half), ($w.Width - $half)))) {
            $f = New-Object Temoin($r[0], $w.Y, $r[1], $w.Height); $f.Show(); $f.Place($r[0], $w.Y, $r[1], $w.Height)
            $windows += $f
        }
    }
    $line = Find-Line 'fond en pause.*Hidden' $t
    Check 'pause quand deux fenetres cachent le fond' ($null -ne $line) $(if ($line) { "{0:N0} ms" -f ($line.At - $t).TotalMilliseconds })
    Wait-Ms 400
    $p1 = [Bureau]::Image(); $cpu = $app.TotalProcessorTime; $t0 = [DateTime]::UtcNow
    Wait-Ms 7000
    $app.Refresh()
    $load = ($app.TotalProcessorTime - $cpu).TotalMilliseconds / ([DateTime]::UtcNow - $t0).TotalMilliseconds * 100
    $p2 = [Bureau]::Image()
    Check 'image figee et conservee (7 s, veille a 3 s)' ([Bureau]::Ecart($p1, $p2) -lt 0.02 -and [Bureau]::Lumiere($p2) -gt 2) ("ecart {0:N3}" -f [Bureau]::Ecart($p1, $p2))
    Check 'decodeurs gardes derriere des fenetres' ($null -eq (Find-Line 'veille profonde' $t 0))
    Check 'surfaces inchangees' ([Bureau]::Surfaces() -eq $surfaces)
    Check 'presque aucun calcul en pause' ($load -lt 5) ("{0:N1} % d'un coeur" -f $load)

    # --- 2. reprise au demasquage, plusieurs fois ---
    $delays = @(); $firsts = @()
    foreach ($i in 1..5) {
        $t = [DateTime]::UtcNow
        for ($k = 1; $k -lt $windows.Count; $k += 2) { $f = $windows[$k]; $f.Place($f.Left + 400, $f.Top, $f.Width, $f.Height) }
        $r = Find-Line 'premi.re image apr.s reprise.* ms=(\d+)' $t
        if ($r) { $delays += ($r.At - $t).TotalMilliseconds; [void]($r.Text -match 'ms=(\d+)'); $firsts += [int]$Matches[1] }
        Wait-Ms 900
        $t = [DateTime]::UtcNow
        for ($k = 1; $k -lt $windows.Count; $k += 2) { $f = $windows[$k]; $f.Place($f.Left - 400, $f.Top, $f.Width, $f.Height) }
        [void](Find-Line 'fond en pause' $t); Wait-Ms 200
    }
    $max = ($delays | Measure-Object -Maximum).Maximum
    Check 'reprise en moins de 250 ms (5 essais)' ($delays.Count -eq 5 -and $max -lt 250) ("fenetre ecartee -> image : {0} ms ; reprise -> image : {1} ms" -f (($delays | ForEach-Object { '{0:N0}' -f $_ }) -join ', '), ($firsts -join ', '))

    # --- 3. plein ecran (jeu) : decodeurs liberes, image gardee ---
    $before = Get-VramMb
    foreach ($cycle in 1..3) {
        $full = @(); $t = [DateTime]::UtcNow
        foreach ($s in $screens) { $w = $s.Bounds; $f = New-Object Temoin($w.X, $w.Y, $w.Width, $w.Height); $f.Show(); $f.Place($w.X, $w.Y, $w.Width, $w.Height); $full += $f }
        $line = Find-Line 'fond en pause.*Fullscreen' $t
        Wait-Ms 300; $g1 = [Bureau]::Image()
        $sleep = Find-Line 'veille profonde : d.codeurs lib.r.s' $t 6000
        Wait-Ms 800; $g2 = [Bureau]::Image()
        $kept = $line -and $sleep -and [Bureau]::Ecart($g1, $g2) -lt 0.02 -and [Bureau]::Lumiere($g2) -gt 2 -and [Bureau]::Surfaces() -eq $surfaces
        $memory = ''
        if ($cycle -eq 1) { $memory = "memoire graphique {0} -> {1} Mo" -f $before, (Get-VramMb); Save-Image $g2 'repos' }
        Check "plein ecran, cycle $cycle : decodeurs liberes, image gardee" $kept $memory
        # Le jeu se ferme ; les fenetres cote a cote aussi (elles etaient dessous).
        if ($cycle -eq 1) { $windows | ForEach-Object { $_.Close() }; $windows = @(); Wait-Ms 100 }
        $t = [DateTime]::UtcNow
        $full | ForEach-Object { $_.Close() }
        $r = Find-Line 'premi.re image apr.s reprise' $t 5000
        Check "retour au bureau, cycle $cycle" ($r -and [Bureau]::Surfaces() -eq $surfaces) $(if ($r) { "animation repartie en {0:N0} ms, image affichee pendant ce temps" -f ($r.At - $t).TotalMilliseconds })
        Wait-Ms 500
    }
    $a = [Bureau]::Image(); Wait-Ms 700; $b = [Bureau]::Image()
    Check 'le fond bouge a nouveau' ([Bureau]::Ecart($a, $b) -gt 0.05) ("ecart {0:N2}" -f [Bureau]::Ecart($a, $b))
    if ($scene -and $Autre) {
        # L'editeur enregistre : le fond change sans redemarrer.
        $before = [Bureau]::Image(); $t = [DateTime]::UtcNow
        Copy-Item -LiteralPath $Autre $Video -Force
        (Get-Item $Video).LastWriteTime = Get-Date
        $line = Find-Line 'sc.ne recharg.e' $t 3000
        Wait-Ms 1200; $after = [Bureau]::Image()
        Save-Image $after 'autre-scene'
        Check 'scene modifiee affichee sans redemarrer' ($line -and [Bureau]::Ecart($before, $after) -gt 5 -and [Bureau]::Surfaces() -eq $surfaces) ("ecart {0:N1}" -f [Bureau]::Ecart($before, $after))
        $app.Refresh(); $cpu = $app.TotalProcessorTime; $t0 = [DateTime]::UtcNow
        Wait-Ms 4000; $app.Refresh()
        $load = ($app.TotalProcessorTime - $cpu).TotalMilliseconds / ([DateTime]::UtcNow - $t0).TotalMilliseconds * 100
        Check 'scene animee : moins d''un quart de coeur' ($load -lt 25) ("{0:N1} % d'un coeur" -f $load)
    }
    $errors = @(Read-Journal | Where-Object { $_ -match '\s(ERROR|WARN)\s' })
    Check 'journal sans erreur' ($errors.Count -eq 0) ($errors -join ' | ')
} finally {
    $windows | ForEach-Object { $_.Close() }
    if ($app -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force; Wait-Ms 500 }
    if ($Images -and (Test-Path "$work\logs")) { Copy-Item "$work\logs\*" $Images -Force }
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host ''
if ($script:fails) { Write-Host "$($script:fails) verification(s) en echec." -ForegroundColor Red } else { Write-Host 'Tout est vert.' -ForegroundColor Green }
exit $script:fails
