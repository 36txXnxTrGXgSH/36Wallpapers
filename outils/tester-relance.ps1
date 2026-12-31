# Essai reel : relancer 36Wallpapers quand il tourne deja ouvre sa fenetre.
#
# Tout se passe sur un bureau Windows invisible, avec une copie portable jetable et ses
# propres verrous (WP36_ESSAI, version debug seulement) : rien n'apparait a l'ecran, et
# le 36Wallpapers de l'utilisateur peut continuer de tourner. Environ 40 s.
#
#   cargo build --bin 36Wallpapers
#   .\outils\tester-relance.ps1
#
# Code de sortie : nombre de verifications en echec. Fichier sans accents (PowerShell 5.1).

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$build = Join-Path $root 'target\debug'
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.ComponentModel; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class Cache {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct SI { public int cb; public string r1, desktop, title; public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
    [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr p, t; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct WC { public uint style; public Proc proc; public int a, b; public IntPtr inst, icon, cur, bg; public string menu, name; }
    [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
    delegate IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l);
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktop(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetThreadDesktop(IntPtr d);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr d, EnumProc p, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClass(ref WC c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateWindowEx(uint e, string c, string t, uint s, int x, int y, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProc(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint a, uint b);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessage(ref MSG m);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("ntdll.dll")] static extern int NtSuspendProcess(IntPtr h);
    static IntPtr desk; static string name; static Proc keep; static Exception fault;
    public static void Ouvrir(string n) {
        name = n; desk = CreateDesktop(n, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
        if (desk == IntPtr.Zero) throw new Win32Exception();
        // Fausse barre des taches : sans elle, Windows refuse l'icone et l'appli s'arrete.
        var ready = new ManualResetEvent(false);
        var t = new Thread(() => {
            try {
                if (!SetThreadDesktop(desk)) throw new Win32Exception();
                keep = (h, m, w, l) => m == 0x4A ? (IntPtr)1 : DefWindowProc(h, m, w, l);
                var c = new WC { proc = keep, name = "Shell_TrayWnd" }; RegisterClass(ref c);
                if (CreateWindowEx(0, "Shell_TrayWnd", "", 0, 0, 0, 10, 10, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero) == IntPtr.Zero) throw new Win32Exception();
            } catch (Exception e) { fault = e; }
            ready.Set();
            MSG msg; while (fault == null && GetMessage(out msg, IntPtr.Zero, 0, 0) > 0) DispatchMessage(ref msg);
        });
        t.IsBackground = true; t.Start(); ready.WaitOne();
        if (fault != null) throw fault;
    }
    public static void Fermer() { CloseDesktop(desk); }
    public static int Lancer(string exe, string dir) {
        var si = new SI { desktop = "WinSta0\\" + name }; si.cb = Marshal.SizeOf(typeof(SI)); PI pi;
        // CREATE_NO_WINDOW : jamais de console, meme sur le bureau visible.
        if (!CreateProcess(exe, new StringBuilder("\"" + exe + "\""), IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, dir, ref si, out pi)) throw new Win32Exception();
        CloseHandle(pi.t); CloseHandle(pi.p); return pi.pid;
    }
    static List<IntPtr> Trouver(bool classe, string texte) {
        var r = new List<IntPtr>();
        EnumDesktopWindows(desk, (h, l) => { var s = new StringBuilder(200); if (classe) GetClassName(h, s, 200); else GetWindowText(h, s, 200); if (s.ToString() == texte) r.Add(h); return true; }, IntPtr.Zero);
        return r;
    }
    public static bool Prete(string classe) { return Trouver(true, classe).Count > 0; }
    public static int Fenetres(string titre) { return Trouver(false, titre).FindAll(h => IsWindowVisible(h)).Count; }
    public static bool Reduite(string titre) { return Trouver(false, titre).Exists(h => IsIconic(h)); }
    public static void Reduire(string titre) { foreach (var h in Trouver(false, titre)) PostMessage(h, 0x112, (IntPtr)0xF020, IntPtr.Zero); }
    public static void Quitter(string titre) { foreach (var h in Trouver(false, titre)) PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
    public static void Figer(IntPtr process) { NtSuspendProcess(process); }
}
'@

$script:echecs = 0
function Check([string]$name, [bool]$ok, [string]$detail) {
    if (-not $ok) { $script:echecs++ }
    Write-Host ("{0}  {1}{2}" -f $(if ($ok) { 'OK    ' } else { 'ECHEC ' }), $name, $(if ($detail) { " ($detail)" }))
}
function Wait-That([scriptblock]$test, [double]$seconds) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $test) -and $watch.Elapsed.TotalSeconds -lt $seconds) { Start-Sleep -Milliseconds 50 }
    return $watch.ElapsedMilliseconds
}
# Processus de la copie seulement : jamais ceux de l'appli de l'utilisateur.
function Get-Copy { @(Get-Process -Name '36Wallpapers' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) }

$title = '36Wallpapers ' + [char]0xB7 + ' Studio'
$work = Join-Path $env:TEMP "36w-relance-$PID"
$exe = Join-Path $work '36Wallpapers.exe'
New-Item -ItemType Directory -Force (Join-Path $work 'donnees') | Out-Null
Copy-Item (Join-Path $build '36Wallpapers.exe'), (Join-Path $build '*.dll') $work
Set-Content (Join-Path $work 'LISEZ-MOI.md') 'copie d essai' -Encoding ascii
# Fond desactive : ce bureau n'a pas d'Explorer.
$config = "version = 1`nactive = false`nnotifications = false`n[audio]`nenabled = false`n"
[IO.File]::WriteAllText((Join-Path $work 'donnees\config.toml'), $config, (New-Object Text.UTF8Encoding $false))
$env:WP36_ESSAI = "relance$PID"
[Cache]::Ouvrir("36w-relance-$PID")
try {
    [void][Cache]::Lancer($exe, $work)
    # Deuxieme lancement aussitot : l'appli n'a pas fini de demarrer.
    Start-Sleep -Milliseconds 150
    [void][Cache]::Lancer($exe, $work)
    $ms = Wait-That { [Cache]::Fenetres($title) -eq 1 } 25
    Check 'Deux lancements coup sur coup : la fenetre s ouvre' ([Cache]::Fenetres($title) -eq 1) "$ms ms"
    [void](Wait-That { (Get-Copy).Count -le 2 } 5)
    Check 'Une seule appli et une seule fenetre' ((Get-Copy).Count -eq 2) "$((Get-Copy).Count) processus"

    [Cache]::Reduire($title)
    [void](Wait-That { [Cache]::Reduite($title) } 5)
    $reduced = [Cache]::Reduite($title)
    [void][Cache]::Lancer($exe, $work)
    $ms = Wait-That { -not [Cache]::Reduite($title) } 10
    Check 'Fenetre reduite : elle est rouverte' ($reduced -and -not [Cache]::Reduite($title)) "$ms ms"
    [void](Wait-That { (Get-Copy).Count -le 2 } 5)
    Check 'Toujours une seule fenetre' ([Cache]::Fenetres($title) -eq 1 -and (Get-Copy).Count -eq 2)

    [Cache]::Quitter($title)
    [void](Wait-That { (Get-Copy).Count -eq 1 } 10)
    $closed = [Cache]::Fenetres($title) -eq 0 -and (Get-Copy).Count -eq 1
    [void][Cache]::Lancer($exe, $work)
    $ms = Wait-That { [Cache]::Fenetres($title) -eq 1 } 20
    Check 'Fenetre fermee : elle s ouvre de nouveau' ($closed -and [Cache]::Fenetres($title) -eq 1) "$ms ms"

    [Cache]::Quitter($title)
    [void](Wait-That { (Get-Copy).Count -eq 1 } 10)
    # Seule l'appli reste : l'un ou l'autre des deux premiers lancements.
    [Cache]::Figer((Get-Copy)[0].Handle)
    [void][Cache]::Lancer($exe, $work)
    $ms = Wait-That { [Cache]::Fenetres($title) -eq 1 } 25
    Check 'Appli bloquee : la fenetre s ouvre quand meme' ([Cache]::Fenetres($title) -eq 1) "$ms ms"
}
finally {
    Get-Copy | ForEach-Object { $_.Kill(); $_.WaitForExit() }
    [Cache]::Fermer()
    Remove-Item Env:\WP36_ESSAI
}
$lines = Get-ChildItem $work -Recurse -Filter '*.log*' | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 }
# Raccourcis pris par l'appli de l'utilisateur, et appli figee par l'essai : attendus.
$bad = @($lines | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'raccourci|ne r.pond pas' })
Check 'Journaux sans erreur inattendue' ($bad.Count -eq 0) ($bad | Select-Object -First 1)
Remove-Item $work -Recurse -Force
exit $script:echecs
