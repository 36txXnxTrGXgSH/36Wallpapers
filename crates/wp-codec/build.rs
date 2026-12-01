//! Copie les DLL FFmpeg (bin\ffmpeg\bin) à côté des exécutables compilés.
//!
//! Les DLL sont liées au chargement : sans elles dans le dossier de l'exe, Windows refuse
//! de lancer 36Wallpapers.exe (et les tests) avant même `main`. On copie dans
//! `target\<profil>` (l'appli) et `target\<profil>\deps` (les tests).

use std::path::{Path, PathBuf};

/// Bibliothèques FFmpeg utilisées (avdevice/avfilter ne le sont pas).
const DLL_PREFIXES: [&str; 5] = [
    "avcodec-",
    "avformat-",
    "avutil-",
    "swscale-",
    "swresample-",
];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let Some(ffmpeg_dir) = std::env::var_os("FFMPEG_DIR").map(PathBuf::from) else {
        println!("cargo::warning=FFMPEG_DIR absent : lancez installer.bat");
        return;
    };
    let dll_dir = ffmpeg_dir.join("bin");
    println!("cargo::rerun-if-changed={}", dll_dir.display());

    // OUT_DIR = target\<profil>\build\wp-codec-<hash>\out
    let Some(profile_dir) = std::env::var_os("OUT_DIR")
        .map(PathBuf::from)
        .and_then(|out| out.ancestors().nth(3).map(Path::to_path_buf))
    else {
        return;
    };

    let Ok(entries) = std::fs::read_dir(&dll_dir) else {
        println!(
            "cargo::warning=DLL FFmpeg introuvables dans {}",
            dll_dir.display()
        );
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.ends_with(".dll") && DLL_PREFIXES.iter().any(|p| name.starts_with(p))) {
            continue;
        }
        for dest_dir in [profile_dir.clone(), profile_dir.join("deps")] {
            let dest = dest_dir.join(name.as_ref());
            let up_to_date =
                dest.metadata().ok().map(|m| m.len()) == entry.metadata().ok().map(|m| m.len());
            if !up_to_date
                && let Err(err) = std::fs::create_dir_all(&dest_dir)
                    .and_then(|()| std::fs::copy(entry.path(), &dest))
            {
                println!("cargo::warning=copie de {name} impossible : {err}");
            }
        }
    }
}
