//! Pack portable `.36wp` : un fond d'écran prêt à partager — le média, ses réglages
//! (éditeur), son titre et ses tags — dans une seule archive.
//!
//! Format : archive zip contenant `pack.toml` (description), `reglages.toml` et
//! `media/<nom du fichier>` (stocké sans compression : les vidéos le sont déjà).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::effects::WallpaperSettings;

/// Extension des packs.
pub const EXTENSION: &str = "36wp";
const MANIFEST: &str = "pack.toml";
const SETTINGS: &str = "reglages.toml";
const MEDIA_DIR: &str = "media/";
/// Version du format de pack.
const FORMAT: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("archive : {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("ce n'est pas un pack 36Wallpapers")]
    NotAPack,
    #[error("pack d'une version plus récente de 36Wallpapers (format {0})")]
    TooNew(u32),
}

type Result<T> = std::result::Result<T, PackError>;

/// Description d'un pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackInfo {
    pub format: u32,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Nom du fichier média dans le pack.
    pub media: String,
}

/// Pack importé : média extrait, réglages et description.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedPack {
    pub info: PackInfo,
    pub media_path: PathBuf,
    pub settings: WallpaperSettings,
}

/// Crée le pack `dest` à partir du média `media`, de ses réglages, titre et tags.
pub fn create(
    media: &Path,
    settings: &WallpaperSettings,
    title: &str,
    tags: &[String],
    dest: &Path,
) -> Result<PackInfo> {
    let name = media
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| std::io::Error::other("nom de fichier manquant"))?;
    let info = PackInfo {
        format: FORMAT,
        title: title.to_owned(),
        tags: tags.to_vec(),
        media: name.clone(),
    };
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dest)?);
    let text = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(MANIFEST, text)?;
    zip.write_all(toml_string(&info)?.as_bytes())?;
    zip.start_file(SETTINGS, text)?;
    zip.write_all(toml_string(settings)?.as_bytes())?;
    // Média : copié par flux (pas chargé en mémoire), sans recompression ; « large file »
    // pour les vidéos de plus de 4 Go.
    let stored = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(std::fs::metadata(media)?.len() >= u64::from(u32::MAX));
    zip.start_file(format!("{MEDIA_DIR}{name}"), stored)?;
    std::io::copy(&mut std::fs::File::open(media)?, &mut zip)?;
    zip.finish()?;
    Ok(info)
}

fn toml_string<T: Serialize>(value: &T) -> Result<String> {
    toml::to_string(value).map_err(|e| PackError::Io(std::io::Error::other(e.to_string())))
}

/// Lit la description d'un pack.
pub fn inspect(src: &Path) -> Result<PackInfo> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src)?)?;
    read_info(&mut zip)
}

fn read_info(zip: &mut zip::ZipArchive<std::fs::File>) -> Result<PackInfo> {
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| PackError::NotAPack)?
        .read_to_string(&mut text)?;
    let info: PackInfo = toml::from_str(&text).map_err(|_| PackError::NotAPack)?;
    if info.format > FORMAT {
        return Err(PackError::TooNew(info.format));
    }
    // Nom de média sûr : pas de chemin.
    if info.media.is_empty() || info.media.contains(['/', '\\', ':']) || info.media.starts_with('.')
    {
        return Err(PackError::NotAPack);
    }
    Ok(info)
}

/// Extrait le pack `src` dans `dir` (sans écraser un fichier existant : un suffixe est
/// ajouté au besoin) et renvoie le média et ses réglages.
pub fn import(src: &Path, dir: &Path) -> Result<ImportedPack> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src)?)?;
    let info = read_info(&mut zip)?;
    let settings = {
        let mut text = String::new();
        match zip.by_name(SETTINGS) {
            Ok(mut f) => {
                f.read_to_string(&mut text)?;
                toml::from_str::<WallpaperSettings>(&text)
                    .unwrap_or_default()
                    .sanitized()
            }
            Err(_) => WallpaperSettings::default(),
        }
    };
    std::fs::create_dir_all(dir)?;
    let media_path = unique_path(dir, &info.media);
    let mut entry = zip
        .by_name(&format!("{MEDIA_DIR}{}", info.media))
        .map_err(|_| PackError::NotAPack)?;
    let mut out = std::fs::File::create(&media_path)?;
    std::io::copy(&mut entry, &mut out)?;
    Ok(ImportedPack {
        info,
        media_path,
        settings,
    })
}

/// `dir/name`, ou `dir/stem (2).ext`… s'il existe déjà.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_roundtrip() {
        let base = std::env::temp_dir().join(format!("36wp-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let media = base.join("Mon fond.mp4");
        std::fs::write(&media, vec![7u8; 100_000]).unwrap();
        let settings = WallpaperSettings {
            contrast: 1.4,
            trim_start: 2.0,
            ..WallpaperSettings::default()
        };
        let pack = base.join("Mon fond.36wp");
        create(&media, &settings, "Mon fond", &["nature".into()], &pack).unwrap();
        assert_eq!(inspect(&pack).unwrap().title, "Mon fond");

        let target = base.join("packs");
        let a = import(&pack, &target).unwrap();
        assert_eq!(a.media_path, target.join("Mon fond.mp4"));
        assert_eq!(std::fs::read(&a.media_path).unwrap(), vec![7u8; 100_000]);
        assert!((a.settings.contrast - 1.4).abs() < f32::EPSILON);
        assert_eq!(a.info.tags, vec!["nature"]);
        // Deuxième import : pas d'écrasement.
        let b = import(&pack, &target).unwrap();
        assert_eq!(b.media_path, target.join("Mon fond (2).mp4"));
        let _ = std::fs::remove_dir_all(base);
    }
}
