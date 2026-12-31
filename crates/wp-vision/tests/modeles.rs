//! Essai réel avec les modèles, sur une image calculée (aucune image extérieure) :
//! `cargo test -p wp-vision -- --ignored`. Dossier : `MODELES`, sinon `modeles` à la racine.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use wp_scene::catalog::Subject;
use wp_scene::{Picture, sample};
use wp_vision::{Detector, Found, Place};

fn models() -> PathBuf {
    std::env::var_os("MODELES").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modeles"),
        PathBuf::from,
    )
}

fn area(found: &[Found], subject: Subject) -> Option<&wp_scene::Mask> {
    found
        .iter()
        .find(|f| f.subject == subject)
        .and_then(|f| match &f.place {
            Place::Area(mask) => Some(mask),
            Place::Points(_) => None,
        })
}

#[test]
#[ignore = "nécessite les modèles (docs/MODELES.md)"]
fn the_sample_landscape_is_understood() {
    let truth = sample::scene(1280, 720).unwrap();
    let found = Detector::new(&models())
        .unwrap()
        .scan(&truth.decode_picture())
        .unwrap();
    for subject in [Subject::Sky, Subject::Water] {
        let seen = area(&found, subject).unwrap_or_else(|| panic!("{subject:?} non trouvé"));
        let zone = truth
            .scene
            .zones
            .iter()
            .find(|z| z.subject == subject)
            .unwrap();
        let real = &truth.areas[&zone.id];
        // Recouvrement : commun / réuni.
        let (mut both, mut any) = (0u32, 0u32);
        for y in 0..90 {
            for x in 0..160 {
                #[allow(clippy::cast_precision_loss)]
                let (u, v) = ((x as f32 + 0.5) / 160.0, (y as f32 + 0.5) / 90.0);
                let (a, b) = (seen.sample(u, v) > 0.5, real.sample(u, v) > 0.5);
                both += u32::from(a && b);
                any += u32::from(a || b);
            }
        }
        assert!(both * 100 > any * 70, "{subject:?} : {both} / {any}");
    }
}

#[test]
#[ignore = "nécessite les modèles (docs/MODELES.md)"]
fn nothing_is_invented_on_a_plain_picture() {
    let detector = Detector::new(&models()).unwrap();
    let found = detector
        .scan(&Picture::plain(800, 500, [96, 92, 90]))
        .unwrap();
    assert!(found.is_empty(), "{} zones", found.len());
}

#[test]
fn a_missing_folder_is_reported() {
    let err = Detector::new(Path::new("dossier-absent")).unwrap_err();
    assert!(err.to_string().contains("decor.onnx"), "{err}");
}
