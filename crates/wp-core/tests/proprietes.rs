//! Tests par propriétés (proptest) des calculs critiques : des milliers d'entrées
//! aléatoires, y compris absurdes, pour vérifier les invariants plutôt que des exemples.

use proptest::prelude::*;
use wp_core::config::Config;
use wp_core::effects::{self, CurvePoints, Curves, WallpaperSettings};
use wp_core::fit::{self, FitMode, Span};
use wp_core::highlights;
use wp_core::media::{Aspect, same_shape};

fn any_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        any::<f32>(),
        Just(f32::NAN),
        Just(f32::INFINITY),
        -10.0f32..10.0
    ]
}

proptest! {
    /// Quoi qu'il y ait dans un fichier de réglages, `sanitized` donne des valeurs finies
    /// dans leurs bornes, et le résultat est stable (idempotent).
    #[test]
    fn sanitized_settings_are_finite_and_stable(
        speed in any_f32(), zoom in any_f32(), contrast in any_f32(), gamma in any_f32(),
        blur in any_f32(), vignette in any_f32(), volume in any_f32(), curve in any_f32(),
    ) {
        let s = WallpaperSettings {
            speed, zoom, contrast, gamma, blur, vignette, volume,
            curves: Curves { master: [curve; 5], ..Curves::default() },
            ..WallpaperSettings::default()
        }
        .sanitized();
        for v in [s.speed, s.zoom, s.contrast, s.gamma, s.blur, s.vignette, s.volume] {
            prop_assert!(v.is_finite());
        }
        prop_assert!(s.curves.master.iter().all(|v| (0.0..=1.0).contains(v)));
        prop_assert!(s.gamma > 0.0 && s.speed > 0.0 && s.zoom >= 1.0);
        prop_assert_eq!(s.clone().sanitized(), s);
    }

    /// Le traitement des couleurs reste dans [0, 1] pour tout réglage sain.
    #[test]
    fn grading_stays_in_range(
        rgb in prop::array::uniform3(0.0f32..=1.0),
        brightness in -1.0f32..1.0, contrast in 0.0f32..3.0, saturation in 0.0f32..3.0,
        hue in -180.0f32..180.0, gamma in 0.2f32..5.0,
    ) {
        let s = WallpaperSettings { brightness, contrast, saturation, hue, gamma, ..WallpaperSettings::default() };
        let out = effects::grade(rgb, &s);
        prop_assert!(out.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)), "{:?}", out);
    }

    /// Une courbe aux points croissants donne une table croissante (pas d'inversion).
    #[test]
    fn increasing_curves_stay_monotone(mut points in prop::array::uniform5(0.0f32..=1.0)) {
        points.sort_by(f32::total_cmp);
        let curve: CurvePoints = points;
        let table = effects::curve_table(&curve);
        prop_assert!(table.windows(2).all(|w| w[1] >= w[0] - 1e-5));
    }

    /// Mode « remplir » : la portion de vidéo affichée ne sort jamais de l'image, quels
    /// que soient zoom et décalage.
    #[test]
    fn cover_never_shows_outside_the_video(
        vw in 16u32..8000, vh in 16u32..8000, sw in 16u32..8000, sh in 16u32..8000,
        zoom in 1.0f32..4.0, px in -1.0f32..1.0, py in -1.0f32..1.0,
    ) {
        let t = fit::transform(FitMode::Cover, zoom, [px, py], (vw, vh), (sw, sh));
        for k in 0..2 {
            prop_assert!(t.offset[k] >= -1e-4, "{:?}", t);
            prop_assert!(t.offset[k] + t.scale[k] <= 1.0 + 1e-4, "{:?}", t);
            prop_assert!(t.scale[k] > 0.0);
        }
    }

    /// Panorama : les portions de deux écrans côte à côte se touchent sans trou ni
    /// chevauchement.
    #[test]
    fn panorama_portions_are_contiguous(w1 in 100u32..5000, w2 in 100u32..5000, h in 100u32..3000) {
        let canvas = (w1 + w2, h);
        let whole = fit::transform(FitMode::Stretch, 1.0, [0.0, 0.0], canvas, canvas);
        let left = Span { canvas, offset: (0, 0) }.apply(whole, (w1, h));
        let right = Span { canvas, offset: (w1, 0) }.apply(whole, (w2, h));
        prop_assert!((left.offset[0] + left.scale[0] - right.offset[0]).abs() < 1e-4);
        prop_assert!((right.offset[0] + right.scale[0] - 1.0).abs() < 1e-4);
    }

    /// Les moments forts proposés restent dans la vidéo et ne se chevauchent jamais.
    #[test]
    fn highlights_are_inside_and_disjoint(
        loudness in prop::collection::vec(-80.0f32..0.0, 4..800),
        window in 1.0f64..30.0, max in 1usize..8,
    ) {
        #[allow(clippy::cast_precision_loss)]
        let duration = loudness.len() as f64 * highlights::BLOCK;
        let found = highlights::pick(&loudness, &[], duration, window, max);
        prop_assert!(found.len() <= max);
        for h in &found {
            prop_assert!(h.start >= 0.0 && h.end <= duration + 1e-9 && h.start < h.end);
            prop_assert!((0.0..=1.0).contains(&h.score));
        }
        for w in found.windows(2) {
            prop_assert!(w[0].end <= w[1].start + 1e-9);
        }
    }

    /// Classement des formats : symétrique avec la comparaison de proportions.
    #[test]
    fn aspect_classification_is_consistent(w in 1u32..10_000, h in 1u32..10_000, k in 1u32..4) {
        // Même forme à une autre échelle : même format.
        prop_assert_eq!(Aspect::classify(w, h), Aspect::classify(w * k, h * k));
        prop_assert!(same_shape((w, h), (w * k, h * k)));
    }

    /// Une configuration enregistrée puis relue est identique.
    #[test]
    fn config_roundtrip(max_fps in 1u32..240, span in any::<bool>(), desync in any::<bool>()) {
        let dir = std::env::temp_dir().join(format!("36wp-prop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("c-{max_fps}-{span}-{desync}.toml"));
        let config = Config { max_fps, span, desync, ..Config::default() };
        config.save(&path).unwrap();
        prop_assert_eq!(Config::load(&path).unwrap(), config);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
    }
}
