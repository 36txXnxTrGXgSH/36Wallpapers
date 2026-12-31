//! Fichier `.36scene` : une archive zip avec `scene.json`, l'image, les zones et un aperçu.
//! Un seul fichier à déplacer, à partager ou à mettre à la corbeille.

use std::collections::BTreeMap;
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::Arc;

use zip::write::SimpleFileOptions;

use crate::catalog::Subject;
use crate::mask::{self, Mask};
use crate::picture::Picture;
use crate::scene::{Background, Canvas, FORMAT, Scene};

pub const EXTENSION: &str = "36scene";
const SCENE: &str = "scene.json";
const PREVIEW: &str = "apercu.jpg";
const PICTURES: [&str; 3] = ["image.jpg", "image.png", "image.webp"];
const ZONES: &str = "zones/";
/// Garde-fous : un fichier reçu ne doit pas pouvoir remplir la mémoire.
const MAX_TEXT: u64 = 2 << 20;
const MAX_PICTURE: u64 = 128 << 20;
const MAX_ZONE: u64 = 8 << 20;

#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    #[error("fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("archive : {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("description de la scène : {0}")]
    Json(#[from] serde_json::Error),
    #[error("image : {0}")]
    Image(#[from] image::ImageError),
    #[error("ce n'est pas une scène 36Wallpapers")]
    NotAScene,
    #[error("scène d'une version plus récente de 36Wallpapers (format {0})")]
    TooNew(u32),
    #[error("élément trop gros dans la scène : {0}")]
    TooBig(String),
}

/// Une scène et ses fichiers.
#[derive(Debug, Clone, Default)]
pub struct Bundle {
    pub scene: Scene,
    /// Image d'origine, telle quelle (JPEG, PNG ou WebP).
    pub picture: Option<Arc<Vec<u8>>>,
    /// Zones de surface, par identifiant (partagées : copier une scène ne coûte rien).
    pub areas: BTreeMap<String, Arc<Mask>>,
    /// Aperçu JPEG, pour la bibliothèque.
    pub preview: Option<Arc<Vec<u8>>>,
}

impl Bundle {
    /// Scène à partir d'une image (octets d'un fichier JPEG, PNG ou WebP).
    pub fn from_picture(bytes: Vec<u8>, title: &str) -> Result<Self, BundleError> {
        // Vérifie que l'image se lit avant de créer quoi que ce soit.
        let picture = Picture::decode(&bytes)?;
        let (width, height) = Picture::size_of(&bytes).unwrap_or((picture.width, picture.height));
        Ok(Self {
            scene: Scene {
                title: title.to_owned(),
                background: Background::Picture {
                    focus: [0.5, 0.5],
                    zoom: 1.0,
                },
                // L'image garde sa définition tant qu'on n'en choisit pas une autre.
                canvas: Some(Canvas::new(width, height)),
                ..Scene::default()
            },
            picture: Some(Arc::new(bytes)),
            ..Self::default()
        })
    }

    pub fn load(path: &Path) -> Result<Self, BundleError> {
        Self::read(std::fs::File::open(path)?)
    }

    pub fn read(source: impl Read + Seek) -> Result<Self, BundleError> {
        let mut zip = zip::ZipArchive::new(source)?;
        let text = entry(&mut zip, SCENE, MAX_TEXT)?.ok_or(BundleError::NotAScene)?;
        let mut scene: Scene = serde_json::from_slice(&text)?;
        if scene.format > FORMAT {
            return Err(BundleError::TooNew(scene.format));
        }
        for dropped in scene.clean() {
            tracing::warn!(élément = %dropped, "écarté de la scène");
        }
        let mut picture = None;
        for name in PICTURES {
            if picture.is_none() {
                picture = entry(&mut zip, name, MAX_PICTURE)?.map(Arc::new);
            }
        }
        if picture.is_none() && matches!(scene.background, Background::Picture { .. }) {
            scene.background = Background::default();
        }
        let mut areas = BTreeMap::new();
        let ids: Vec<String> = scene.areas().map(|z| z.id.clone()).collect();
        for id in ids {
            let mask = entry(&mut zip, &format!("{ZONES}{id}.png"), MAX_ZONE)?
                .and_then(|bytes| Mask::from_png(&bytes).ok());
            match mask {
                Some(mask) => {
                    areas.insert(id, Arc::new(mask));
                }
                // Zone sans dessin : elle disparaît, l'effet joue alors partout.
                None => scene.zones.retain(|z| z.id != id),
            }
        }
        scene.clean();
        let preview = entry(&mut zip, PREVIEW, MAX_ZONE)?.map(Arc::new);
        Ok(Self {
            scene,
            picture,
            areas,
            preview,
        })
    }

    /// Aperçu seul, sans lire le reste (vignettes de la bibliothèque).
    pub fn load_preview(path: &Path) -> Result<Option<Picture>, BundleError> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
        if zip.by_name(SCENE).is_err() {
            return Err(BundleError::NotAScene);
        }
        match entry(&mut zip, PREVIEW, MAX_ZONE)? {
            Some(bytes) => Ok(Some(Picture::decode(&bytes)?)),
            None => Ok(None),
        }
    }

    /// Écrit la scène (fichier temporaire puis renommage : jamais de scène à moitié écrite).
    pub fn save(&self, path: &Path) -> Result<(), BundleError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("36scene.tmp");
        let written = (|| {
            let file = self.write(std::fs::File::create(&tmp)?)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn write<W: Write + Seek>(&self, target: W) -> Result<W, BundleError> {
        let mut zip = zip::ZipWriter::new(target);
        let text =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        // Les images sont déjà compressées.
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file(SCENE, text)?;
        zip.write_all(&serde_json::to_vec_pretty(&self.scene)?)?;
        if let Some(bytes) = &self.picture {
            let ext = crate::picture::is_supported(bytes).ok_or(BundleError::NotAScene)?;
            zip.start_file(format!("image.{ext}"), stored)?;
            zip.write_all(bytes)?;
        }
        for zone in self.scene.areas() {
            if let Some(mask) = self.areas.get(&zone.id) {
                zip.start_file(format!("{ZONES}{}.png", zone.id), stored)?;
                zip.write_all(&mask.to_png()?)?;
            }
        }
        if let Some(bytes) = &self.preview {
            zip.start_file(PREVIEW, stored)?;
            zip.write_all(bytes)?;
        }
        Ok(zip.finish()?)
    }

    /// Image du fond ; un dégradé quand la scène n'en a pas.
    pub fn decode_picture(&self) -> Picture {
        if let (Background::Picture { .. }, Some(bytes)) = (&self.scene.background, &self.picture) {
            match Picture::decode(bytes) {
                Ok(picture) => return picture,
                Err(err) => tracing::error!(%err, "image de la scène illisible"),
            }
        }
        let (top, bottom) = match &self.scene.background {
            Background::Colors { top, bottom } => (top.as_str(), bottom.as_str()),
            _ => ("#101a33", "#2b4a6f"),
        };
        let color = |text| crate::scene::parse_hex(text).unwrap_or([0.1, 0.15, 0.25]);
        Picture::gradient(color(top), color(bottom))
    }

    /// Zone de ciel dont les nuages ont besoin d'être prolongés derrière le décor.
    pub fn plate(&self, picture: &Picture) -> Option<Picture> {
        let clouds = self.scene.layers.iter().find(|l| l.effect == "clouds")?;
        let sky = self.area(clouds.zone.as_ref()?)?;
        Some(mask::extend_behind(picture, &sky))
    }

    /// Dessin d'une zone tel que le rendu l'utilise. La lune et le soleil sortent du ciel :
    /// les nuages passent autour, les étoiles ne brillent pas dessus.
    pub fn area(&self, id: &str) -> Option<Mask> {
        let mut mask = Mask::clone(self.areas.get(id)?);
        if self.scene.zone(id)?.subject == Subject::Sky {
            let moons = self
                .scene
                .zones
                .iter()
                .filter(|z| z.subject == Subject::Moon);
            for p in moons.flat_map(|z| &z.points) {
                mask.brush(p.x, p.y, p.radius * 1.35, true);
            }
        }
        Some(mask)
    }
}

/// Contenu d'un élément de l'archive, `None` s'il n'y est pas.
fn entry<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> Result<Option<Vec<u8>>, BundleError> {
    let file = match zip.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    // La taille annoncée peut mentir : on limite aussi la lecture.
    let mut out = Vec::new();
    file.take(max + 1).read_to_end(&mut out)?;
    if out.len() as u64 > max {
        return Err(BundleError::TooBig(name.to_owned()));
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Layer, Zone};
    use std::io::Cursor;

    fn sample() -> Bundle {
        let picture = Picture::plain(64, 36, [10, 120, 200]);
        let mut b = Bundle::from_picture(picture.to_png().unwrap(), "Essai").unwrap();
        b.scene.zones.push(Zone {
            id: "ciel".into(),
            name: "Ciel".into(),
            subject: Subject::Sky,
            points: vec![],
            unsure: false,
        });
        let mut mask = Mask::for_picture(64, 36);
        mask.brush(0.5, 0.2, 0.3, false);
        b.areas.insert("ciel".into(), Arc::new(mask));
        b.scene.layers.push(Layer::new("clouds").on_zone("ciel"));
        b
    }

    #[test]
    fn round_trip() {
        let b = sample();
        let bytes = b.write(Cursor::new(Vec::new())).unwrap();
        let back = Bundle::read(bytes).unwrap();
        assert_eq!(back.scene, b.scene);
        assert_eq!(back.picture, b.picture);
        assert_eq!(back.areas, b.areas);
        assert!(back.plate(&back.decode_picture()).is_some());
    }

    #[test]
    fn save_replaces_in_one_step() {
        let dir = std::env::temp_dir().join(format!("36wp-scene-{}", std::process::id()));
        let path = dir.join("a.36scene");
        sample().save(&path).unwrap();
        let mut again = sample();
        again.scene.title = "Deux".into();
        again.save(&path).unwrap();
        assert_eq!(Bundle::load(&path).unwrap().scene.title, "Deux");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_drawing_removes_the_zone() {
        let mut b = sample();
        b.areas.clear();
        let back = Bundle::read(b.write(Cursor::new(Vec::new())).unwrap()).unwrap();
        assert!(back.scene.zones.is_empty());
        assert_eq!(back.scene.layers[0].zone, None);
    }

    #[test]
    fn other_archives_and_newer_formats_are_refused() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("autre.txt", SimpleFileOptions::default())
            .unwrap();
        let bytes = zip.finish().unwrap();
        assert!(matches!(Bundle::read(bytes), Err(BundleError::NotAScene)));
        assert!(Bundle::read(Cursor::new(b"rien".to_vec())).is_err());

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(SCENE, SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"format": 99}"#).unwrap();
        assert!(matches!(
            Bundle::read(zip.finish().unwrap()),
            Err(BundleError::TooNew(99))
        ));
    }

    #[test]
    fn an_oversized_element_is_refused() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(SCENE, SimpleFileOptions::default()).unwrap();
        // Compressé, il est minuscule ; déplié, il dépasse la limite.
        zip.write_all(&vec![b' '; MAX_TEXT as usize + 10]).unwrap();
        assert!(matches!(
            Bundle::read(zip.finish().unwrap()),
            Err(BundleError::TooBig(_))
        ));
    }
}
