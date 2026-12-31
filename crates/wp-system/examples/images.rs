//! Essai réel de la recherche d'images : `images <mots> [dossier]`.
//! Affiche les résultats ; avec un dossier, y range la première image de chaque source.

use wp_system::gallery::Source;

fn main() {
    let mut args = std::env::args().skip(1);
    let words = args.next().unwrap_or_else(|| "lac de montagne".into());
    let dir = args.next().map(std::path::PathBuf::from);
    std::thread::scope(|scope| {
        for source in Source::ALL {
            let (words, dir) = (&words, &dir);
            scope.spawn(move || {
                let start = std::time::Instant::now();
                let found = match source.search(words, 0) {
                    Ok(found) => found,
                    Err(err) => return println!("{} : ÉCHEC {err}", source.name()),
                };
                let mut out = format!(
                    "{} : {} en {:.1?}\n",
                    source.name(),
                    found.len(),
                    start.elapsed()
                );
                for f in found.iter().take(3) {
                    out += &format!("   {} | {}x{}\n", f.credit().line(), f.width, f.height);
                }
                if let Some(first) = found.first() {
                    let thumb = first.load_thumb().map(|b| b.len());
                    out += &format!("   vignette {thumb:?}\n");
                    if let Some(dir) = dir {
                        match first.load_picture() {
                            Ok(bytes) => {
                                let name = source.name().replace(' ', "-").to_lowercase();
                                let saved = std::fs::write(dir.join(format!("{name}.jpg")), &bytes);
                                out += &format!("   image {} octets {saved:?}\n", bytes.len());
                            }
                            Err(err) => out += &format!("   image : ÉCHEC {err}\n"),
                        }
                    }
                }
                print!("{out}");
            });
        }
    });
}
