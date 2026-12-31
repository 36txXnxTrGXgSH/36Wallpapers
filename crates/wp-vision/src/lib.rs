//! Détection locale : ce que montre une image (ciel, eau, végétation, feu, lumières, lune,
//! personnages, animaux) et où, sur le processeur, sans carte graphique ni connexion.
//!
//! Six petits réseaux ONNX (voir [`models`]) sont lus un par un par un moteur écrit en
//! Rust (`tract`), puis rendus aussitôt : rien ne reste en mémoire après l'analyse. Ce que
//! les réseaux ignorent (flammes, bougies, lune, fenêtres éclairées) se cherche par la
//! couleur et la lumière.
//!
//! Chaque chose trouvée est **sûre** ou non. Le décor est regardé deux fois, dont une en
//! miroir : si les deux avis divergent, la zone est proposée mais ne s'anime pas toute
//! seule. Mieux vaut une rivière immobile qu'une montagne qui ondule.
//!
//! La méthode (groupes de l'ADE20K, second regard en miroir, seuils de confiance) reprend
//! celle d'Animated Wall (MIT) ; voir `NOTICE.md`.

mod decor;
mod figures;
mod lights;
pub mod models;
mod net;
mod patch;
mod refine;

use std::path::{Path, PathBuf};

use wp_scene::catalog::Subject;
use wp_scene::{Mask, Picture, Point};

use models::Model;

#[derive(Debug, thiserror::Error)]
pub enum VisionError {
    #[error("modèle absent : {}", .0.display())]
    Missing(PathBuf),
    #[error("modèle {name} : {reason}")]
    Model { name: &'static str, reason: String },
}

/// Où se trouve une chose : une surface, ou des points.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Area(Mask),
    Points(Vec<Point>),
}

/// Une chose trouvée dans l'image.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub subject: Subject,
    pub place: Place,
    /// Assez sûre pour s'animer sans demander.
    pub sure: bool,
}

/// Analyse d'images. Ne garde que le dossier des modèles.
#[derive(Debug, Clone)]
pub struct Detector {
    dir: PathBuf,
}

impl Detector {
    /// Vérifie que les modèles sont là.
    pub fn new(dir: &Path) -> Result<Self, VisionError> {
        for model in Model::ALL {
            let path = dir.join(model.file());
            if !path.is_file() {
                return Err(VisionError::Missing(path));
            }
        }
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    /// Cherche le décor et les personnages. Quelques secondes au plus.
    pub fn scan(&self, picture: &Picture) -> Result<Vec<Found>, VisionError> {
        let start = std::time::Instant::now();
        let guide = refine::Guide::new(picture);
        // Une image unie n'a rien à animer, mais le réseau y voit volontiers un ciel.
        if guide.contrast() < 0.012 {
            return Ok(Vec::new());
        }
        let decor = decor::look(&self.dir, picture, &guide)?;
        let mut found = decor.found;
        // Un personnage manqué n'empêche pas d'animer le décor.
        match figures::look(&self.dir, picture, &guide, &decor.person, &decor.animal) {
            Ok(more) => found.extend(more),
            Err(err) => tracing::warn!(%err, "personnages non analysés"),
        }
        tracing::info!(
            trouve = found.len(),
            surs = found.iter().filter(|f| f.sure).count(),
            ms = start.elapsed().as_millis(),
            "image analysée"
        );
        Ok(found)
    }
}
