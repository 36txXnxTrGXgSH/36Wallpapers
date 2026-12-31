//! RustyFiles peut dessiner son propre bureau (fond et icônes) par-dessus celui de Windows,
//! et donc par-dessus le fond animé. Il a une option pour ça : « Live wallpaper apps »
//! (`desktop_live_wallpaper`) rend son bureau transparent dès qu'un fond animé est là, et
//! ses icônes restent devant.
//!
//! On ne lit que son fichier de réglages, et on n'y change que cette ligne, seulement quand
//! l'utilisateur le demande. RustyFiles relit ce fichier tout seul.

use std::path::{Path, PathBuf};

/// Exécutable, comme le donne `wp_ffi::desktop::desktop_cover`.
pub const PROGRAM: &str = "rustyfiles.exe";
const OPTION: &str = "desktop_live_wallpaper";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("réglages de RustyFiles introuvables")]
    Missing,
    #[error("réglages de RustyFiles illisibles")]
    Unreadable,
    #[error("écriture des réglages de RustyFiles : {0}")]
    Io(#[from] std::io::Error),
}

/// Fichier de réglages d'une installation normale (une copie portable a le sien ailleurs).
pub fn settings_path() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("rustyfiles")
        .join("settings.toml");
    path.is_file().then_some(path)
}

/// Le bureau de RustyFiles laisse-t-il voir un fond animé ? `None` : on ne sait pas.
pub fn shows_live_wallpapers(path: &Path) -> Option<bool> {
    let table = parse(&std::fs::read_to_string(path).ok()?)?;
    Some(option(&table))
}

/// Active l'option, sans toucher au reste du fichier.
pub fn show_live_wallpapers(path: &Path) -> Result<(), Error> {
    let before = std::fs::read_to_string(path).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => Error::Missing,
        _ => Error::Io(err),
    })?;
    let after = enabled(&before).ok_or(Error::Unreadable)?;
    if after == before {
        return Ok(());
    }
    // Remplacement d'un coup : RustyFiles ne lit jamais un fichier à moitié écrit.
    let draft = path.with_extension("toml.36w");
    std::fs::write(&draft, after)?;
    std::fs::rename(&draft, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&draft);
    })?;
    Ok(())
}

fn parse(text: &str) -> Option<toml::Table> {
    text.trim_start_matches('\u{feff}').parse().ok()
}

fn option(table: &toml::Table) -> bool {
    table.get(OPTION).and_then(toml::Value::as_bool) == Some(true)
}

/// Le même fichier avec l'option à `true` ; `None` s'il n'est pas compris.
fn enabled(text: &str) -> Option<String> {
    let before = parse(text)?;
    if option(&before) {
        return Some(text.to_owned());
    }
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let line = format!("{OPTION} = true{end}");
    let (mark, body) = match text.strip_prefix('\u{feff}') {
        Some(body) => ("\u{feff}", body),
        None => ("", text),
    };
    let key = |old: &str| old.split('=').next().unwrap_or_default().trim() == OPTION;
    let out = if body.lines().any(key) {
        let lines = body.split_inclusive('\n');
        let lines = lines.map(|old| if key(old) { line.as_str() } else { old });
        format!("{mark}{}", lines.collect::<String>())
    } else {
        // Première ligne du fichier : jamais au milieu d'une liste ni dans une section.
        format!("{mark}{line}{body}")
    };
    // Rien d'autre ne doit avoir changé.
    let mut expected = before;
    expected.insert(OPTION.to_owned(), toml::Value::Boolean(true));
    (parse(&out)? == expected).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_option_changes() {
        let text = "\u{feff}dock_enabled = true\r\nshell_desktop_cover = true\r\n\r\n[keybindings]\r\n\"ctrl-k\" = \"NewFolder\"\r\n";
        let out = enabled(text).unwrap();
        assert_eq!(
            out,
            text.replace(
                "dock_enabled",
                "desktop_live_wallpaper = true\r\ndock_enabled"
            )
        );
        assert_eq!(enabled(&out).unwrap(), out, "déjà activé : rien à faire");
        let off = "a = 1\ndesktop_live_wallpaper = false\nb = 2\n";
        assert_eq!(
            enabled(off).unwrap(),
            "a = 1\ndesktop_live_wallpaper = true\nb = 2\n"
        );
        assert_eq!(
            enabled("a = 1").unwrap(),
            "desktop_live_wallpaper = true\na = 1"
        );
        assert_eq!(enabled("").unwrap(), "desktop_live_wallpaper = true\n");
    }

    #[test]
    fn a_file_we_do_not_understand_is_left_alone() {
        assert_eq!(enabled("a = = 1"), None);
        // Ligne semblable au milieu d'un texte : la remplacer changerait autre chose.
        let text = "a = \"\"\"\ndesktop_live_wallpaper = false\n\"\"\"\n";
        assert_eq!(enabled(text), None);
    }

    /// Les vrais réglages de RustyFiles : des listes de listes, avant la première section.
    #[test]
    fn a_list_of_lists_is_not_split() {
        let text = "a = true\ncolumns = [\n    [\n        \"Name\",\n        240,\n    ],\n]\n\n[keys]\nb = 1\n";
        let out = enabled(text).unwrap();
        assert_eq!(out, format!("desktop_live_wallpaper = true\n{text}"));
    }

    #[test]
    fn the_file_is_replaced_in_one_go() {
        let dir = std::env::temp_dir().join(format!("36w-rustyfiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        assert!(matches!(show_live_wallpapers(&path), Err(Error::Missing)));
        std::fs::write(&path, "shell_desktop_cover = true\n").unwrap();
        assert_eq!(shows_live_wallpapers(&path), Some(false));
        show_live_wallpapers(&path).unwrap();
        assert_eq!(shows_live_wallpapers(&path), Some(true));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "aucun reste");
        std::fs::write(&path, "pas du toml").unwrap();
        assert_eq!(shows_live_wallpapers(&path), None);
        assert!(matches!(
            show_live_wallpapers(&path),
            Err(Error::Unreadable)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
