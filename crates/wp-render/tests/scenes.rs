//! Essais réels des scènes sur la carte graphique : `cargo test -p wp-render -- --ignored`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Instant;

use wp_render::scene::{SceneImage, TrialError, trial};
use wp_render::{Backend, GpuContext};
use wp_scene::catalog::EFFECTS;
use wp_scene::custom::CustomEffect;
use wp_scene::framing::Placed;
use wp_scene::scene::Layer;
use wp_scene::stage::Stage;
use wp_scene::{Background, Bundle, Canvas, Picture, presets, sample};

fn gpu() -> Arc<GpuContext> {
    GpuContext::new(Backend::Dx12).unwrap()
}

fn with_code(code: &str) -> Bundle {
    let mut bundle = Bundle::default();
    let mut effect = CustomEffect {
        id: "essai".into(),
        name: "Essai".into(),
        code: code.into(),
        ..CustomEffect::default()
    };
    effect.check().unwrap();
    bundle.scene.custom.push(effect);
    bundle.scene.layers.push(Layer::new("custom:essai"));
    bundle
}

const HEAD: &str = "fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f";

#[test]
#[ignore = "nécessite une carte graphique"]
fn the_hidden_trial_judges_custom_effects() {
    let gpu = gpu();
    let calm = with_code(&format!(
        "{HEAD} {{ return mix(col, tint, 0.2 + 0.1 * sin(c.t)); }}"
    ));
    trial(&gpu, &calm).unwrap();
    let flash = with_code(&format!(
        "{HEAD} {{ return vec3f(step(0.5, fract(c.t * 8.0))); }}"
    ));
    assert!(matches!(trial(&gpu, &flash), Err(TrialError::Flashing(_))));
}

#[test]
#[ignore = "nécessite une carte graphique"]
fn every_effect_draws_and_the_scene_moves() {
    let gpu = gpu();
    let start = Instant::now();
    let mut bundle = sample::scene(640, 360).unwrap();
    presets::animate(&mut bundle.scene, presets::Style::Natural);
    let mut image = SceneImage::new(Arc::clone(&gpu), &bundle, (320, 180)).unwrap();
    let shot = |image: &mut SceneImage, bundle: &Bundle, t: f32| {
        let mut stage = Stage::default();
        stage.seek(&bundle.scene, t);
        image.render(&stage).unwrap()
    };
    let (a, b) = (
        shot(&mut image, &bundle, 1.0),
        shot(&mut image, &bundle, 4.0),
    );
    let moved = a
        .rgba
        .iter()
        .zip(&b.rgba)
        .filter(|(a, b)| a.abs_diff(**b) > 3)
        .count();
    assert!(moved > 500, "la scène ne bouge pas ({moved})");

    for effect in EFFECTS.iter().filter(|e| !e.is_world()) {
        let mut one = sample::scene(320, 180).unwrap();
        presets::add(&mut one.scene, Layer::new(effect.id));
        image
            .update(&one, true)
            .unwrap_or_else(|err| panic!("{} : {err}", effect.id));
        let picture = shot(&mut image, &one, 2.0);
        assert!(
            picture.rgba.iter().any(|v| *v > 20 && *v < 250),
            "{} : image vide",
            effect.id
        );
    }
    println!("{} effets en {:.1?}", EFFECTS.len(), start.elapsed());
}

/// Portrait rouge à gauche, vert à droite, sur un écran large.
#[test]
#[ignore = "nécessite une carte graphique"]
#[allow(clippy::cast_possible_truncation)]
fn a_framed_picture_is_whole_and_surrounded() {
    let mut picture = Picture::plain(400, 800, [220, 20, 20]);
    for (i, pixel) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if i % 400 >= 200 {
            pixel.copy_from_slice(&[20, 220, 20, 255]);
        }
    }
    let mut bundle = Bundle::from_picture(picture.to_jpeg(95).unwrap(), "Portrait").unwrap();
    let mut image = SceneImage::new(gpu(), &bundle, (800, 400)).unwrap();
    let mut shot = |bundle: &Bundle| {
        image.update(bundle, false).unwrap();
        let picture = image.render(&Stage::default()).unwrap();
        move |x: u32, y: u32| {
            let i = ((y * picture.width + x) * 4) as usize;
            [picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2]]
        }
    };
    let red = |c: [u8; 3]| c[0] > 180 && c[1] < 60;
    let green = |c: [u8; 3]| c[1] > 180 && c[0] < 60;

    // Entière, au milieu : 200 points de large sur 800 ; autour, elle-même en sombre.
    let at = shot(&bundle);
    for y in [6, 200, 394] {
        assert!(red(at(310, y)) && red(at(390, y)), "{:?}", at(310, y));
        assert!(green(at(410, y)) && green(at(490, y)));
        let (left, right) = (at(100, y), at(700, y));
        assert!((60..160).contains(&left[0]) && left[1] < 60, "{left:?}");
        assert!((60..160).contains(&right[1]) && right[0] < 60, "{right:?}");
    }

    // Couleur unie autour.
    let canvas = bundle.scene.canvas.as_mut().unwrap();
    canvas.around = Some("#204060".into());
    let at = shot(&bundle);
    for x in [2, 290, 510, 797] {
        let c = at(x, 200);
        let near = c
            .iter()
            .zip([0x20u8, 0x40, 0x60])
            .all(|(a, b)| a.abs_diff(b) < 4);
        assert!(near, "{x} : {c:?}");
    }

    // Écran rempli : plus rien autour.
    bundle.scene.canvas.as_mut().unwrap().fill = true;
    let at = shot(&bundle);
    assert!(red(at(4, 200)) && green(at(795, 200)));

    // Cadre 16:9 et image réduite de moitié en haut à gauche.
    let canvas = Canvas::new(800, 400);
    let place = Placed {
        x: 0.0,
        y: 0.0,
        width: 0.125,
        height: 0.5,
    };
    let (focus, zoom) = place.settings(&canvas, 0.5);
    bundle.scene.background = Background::Picture { focus, zoom };
    bundle.scene.canvas = Some(Canvas {
        around: Some("#000000".into()),
        ..canvas
    });
    let at = shot(&bundle);
    assert!(red(at(10, 10)) && green(at(90, 190)));
    assert!(at(110, 100)[1] < 6 && at(50, 210)[0] < 6);
}
