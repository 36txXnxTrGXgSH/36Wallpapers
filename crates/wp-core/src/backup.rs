//! Sauvegarde et restauration des réglages : configuration, bibliothèque (SQLite),
//! presets, vignettes et scènes créées, dans une archive `.zip`.
//!
//! Les vidéos elles-mêmes ne sont pas sauvegardées (la bibliothèque ne garde que leur
//! chemin) ; les captures restent dans `donnees\captures`. Une restauration sauvegarde
//! d'abord l'état actuel dans `donnees\sauvegardes\` : elle est donc toujours réversible.
//!
//! Migration : une configuration ancienne est complétée par les valeurs par défaut au
//! chargement ([`crate::config::Config::load`]) et la bibliothèque applique ses migrations
//! SQL à l'ouverture ; une sauvegarde d'une version plus ancienne se restaure donc telle
//! quelle. Une sauvegarde d'une version **plus récente** est refusée.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::config::CURRENT_VERSION;

/// Nom des éléments dans l'archive.
const MANIFEST: &str = "sauvegarde.toml";
const CONFIG: &str = "config.toml";
const LIBRARY: &str = "bibliotheque.sqlite";
const PRESETS: &str = "presets/";
const THUMBNAILS: &str = "vignettes/";
const SCENES: &str = "scenes/";

/// Erreurs de sauvegarde.
#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("archive : {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("bibliothèque : {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("ce n'est pas une sauvegarde de 36Wallpapers")]
    NotABackup,
    #[error("sauvegarde d'une version plus récente de 36Wallpapers (format {0})")]
    TooNew(u32),
}

type Result<T> = std::result::Result<T, BackupError>;

/// Description d'une sauvegarde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Version du format de configuration au moment de la sauvegarde.
    pub format: u32,
    /// Version de l'appli.
    pub app_version: String,
    /// Date (AAAA-MM-JJ HH:MM:SS, heure locale).
    pub created: String,
    /// Nombre de médias de la bibliothèque.
    pub media_count: u32,
    pub preset_count: u32,
}

/// Crée la sauvegarde du dossier de données `data` dans `dest`.
pub fn create(data: &Path, dest: &Path, app_version: &str, created: &str) -> Result<Manifest> {
    let file = std::fs::File::create(dest)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let config = data.join("config.toml");
    if config.is_file() {
        zip.start_file(CONFIG, options)?;
        zip.write_all(&std::fs::read(&config)?)?;
    }

    // Copie cohérente de la base, même ouverte ailleurs (VACUUM INTO).
    let mut media_count = 0;
    let library = data.join("bibliotheque.sqlite");
    if library.is_file() {
        let tmp =
            std::env::temp_dir().join(format!("36wp-sauvegarde-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let conn = rusqlite::Connection::open(&library)?;
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        media_count = conn
            .query_row("SELECT COUNT(*) FROM videos", [], |r| r.get(0))
            .unwrap_or(0);
        drop(conn);
        zip.start_file(LIBRARY, options)?;
        zip.write_all(&std::fs::read(&tmp)?)?;
        let _ = std::fs::remove_file(&tmp);
    }

    let preset_count = add_dir(&mut zip, &data.join("presets"), PRESETS, options)?;
    // Vignettes et scènes : déjà compressées, stockées telles quelles.
    let stored = options.compression_method(zip::CompressionMethod::Stored);
    add_dir(&mut zip, &data.join("vignettes"), THUMBNAILS, stored)?;
    add_dir(&mut zip, &data.join("scenes"), SCENES, stored)?;

    let manifest = Manifest {
        format: CURRENT_VERSION,
        app_version: app_version.to_owned(),
        created: created.to_owned(),
        media_count,
        preset_count,
    };
    zip.start_file(MANIFEST, options)?;
    zip.write_all(
        toml::to_string(&manifest)
            .map_err(|e| std::io::Error::other(e.to_string()))?
            .as_bytes(),
    )?;
    zip.finish()?;
    Ok(manifest)
}

fn add_dir(
    zip: &mut zip::ZipWriter<std::fs::File>,
    dir: &Path,
    prefix: &str,
    options: SimpleFileOptions,
) -> Result<u32> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut count = 0;
    for entry in entries.flatten().filter(|e| e.path().is_file()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        zip.start_file(format!("{prefix}{name}"), options)?;
        zip.write_all(&std::fs::read(entry.path())?)?;
        count += 1;
    }
    Ok(count)
}

/// Lit la description d'une sauvegarde (sans rien restaurer).
pub fn inspect(src: &Path) -> Result<Manifest> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src)?)?;
    read_manifest(&mut zip)
}

fn read_manifest(zip: &mut zip::ZipArchive<std::fs::File>) -> Result<Manifest> {
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| BackupError::NotABackup)?
        .read_to_string(&mut text)?;
    let manifest: Manifest = toml::from_str(&text).map_err(|_| BackupError::NotABackup)?;
    if manifest.format > CURRENT_VERSION {
        return Err(BackupError::TooNew(manifest.format));
    }
    Ok(manifest)
}

/// Restaure `src` dans le dossier de données `data`. La bibliothèque ne doit être ouverte
/// par personne en écriture pendant l'opération (l'appelant ferme sa connexion).
/// Les presets et vignettes actuels sont remplacés ; les scènes de la sauvegarde
/// reprennent leur contenu, celles créées depuis restent.
pub fn restore(src: &Path, data: &Path) -> Result<Manifest> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src)?)?;
    let manifest = read_manifest(&mut zip)?;
    std::fs::create_dir_all(data)?;
    for dir in ["presets", "vignettes"] {
        let path = data.join(dir);
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        }
    }
    // Fichiers annexes de SQLite : ils appartiennent à l'ancienne base.
    for ext in ["sqlite-wal", "sqlite-shm"] {
        let _ = std::fs::remove_file(data.join(format!("bibliotheque.{ext}")));
    }
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(name) = entry.enclosed_name() else {
            continue; // chemin hors de l'archive (« ../ ») : ignoré
        };
        let name = name.to_string_lossy().replace('\\', "/");
        let target: PathBuf = match name.as_str() {
            MANIFEST => continue,
            CONFIG | LIBRARY => data.join(&name),
            n if [PRESETS, THUMBNAILS, SCENES]
                .iter()
                .any(|d| n.starts_with(d))
                && n.matches('/').count() == 1 =>
            {
                data.join(n)
            }
            _ => continue,
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        std::fs::write(&target, bytes)?;
    }
    Ok(manifest)
}

/// Dossier des sauvegardes automatiques (avant restauration).
pub fn auto_dir(data: &Path) -> PathBuf {
    data.join("sauvegardes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::library::Library;

    #[test]
    fn backup_and_restore_roundtrip() {
        let base = std::env::temp_dir().join(format!("36wp-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("donnees");
        std::fs::create_dir_all(data.join("presets")).unwrap();
        std::fs::create_dir_all(data.join("vignettes")).unwrap();
        let config = Config {
            max_fps: 42,
            ..Config::default()
        };
        config.save(&data.join("config.toml")).unwrap();
        {
            let lib = Library::open(&data.join("bibliotheque.sqlite")).unwrap();
            lib.add(Path::new("C:/v/a.mp4")).unwrap();
            lib.add(Path::new("C:/v/b.gif")).unwrap();
        }
        std::fs::write(
            data.join("presets").join("Mon look.toml"),
            "contrast = 1.3\n",
        )
        .unwrap();
        std::fs::write(data.join("vignettes").join("1.png"), [1u8, 2, 3]).unwrap();

        let scenes = data.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::write(scenes.join("Lac.36scene"), b"avant").unwrap();

        let archive = base.join("sauvegarde.zip");
        // La base reste ouverte ailleurs pendant la sauvegarde.
        let open = Library::open(&data.join("bibliotheque.sqlite")).unwrap();
        let manifest = create(&data, &archive, "0.1.0", "2026-12-01 05:00:00").unwrap();
        drop(open);
        assert_eq!((manifest.media_count, manifest.preset_count), (2, 1));
        assert_eq!(inspect(&archive).unwrap(), manifest);

        // Tout change, puis restauration.
        Config::default().save(&data.join("config.toml")).unwrap();
        std::fs::remove_file(data.join("bibliotheque.sqlite")).unwrap();
        std::fs::write(data.join("presets").join("Autre.toml"), "").unwrap();
        std::fs::write(scenes.join("Lac.36scene"), b"apres").unwrap();
        std::fs::write(scenes.join("Nouvelle.36scene"), b"neuve").unwrap();
        restore(&archive, &data).unwrap();
        // La scène sauvegardée revient, celle créée depuis n'est pas perdue.
        assert_eq!(std::fs::read(scenes.join("Lac.36scene")).unwrap(), b"avant");
        assert_eq!(
            std::fs::read(scenes.join("Nouvelle.36scene")).unwrap(),
            b"neuve"
        );
        assert_eq!(Config::load(&data.join("config.toml")).unwrap().max_fps, 42);
        assert_eq!(
            Library::open(&data.join("bibliotheque.sqlite"))
                .unwrap()
                .list()
                .unwrap()
                .len(),
            2
        );
        assert!(data.join("presets").join("Mon look.toml").is_file());
        assert!(!data.join("presets").join("Autre.toml").exists());
        assert_eq!(
            std::fs::read(data.join("vignettes").join("1.png")).unwrap(),
            [1, 2, 3]
        );

        // Un fichier quelconque n'est pas une sauvegarde.
        let other = base.join("autre.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&other).unwrap());
        zip.start_file("x.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        assert!(matches!(inspect(&other), Err(BackupError::NotABackup)));
        let _ = std::fs::remove_dir_all(base);
    }
}
