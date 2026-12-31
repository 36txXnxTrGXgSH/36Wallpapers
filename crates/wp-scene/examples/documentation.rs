//! Réécrit `docs/CONNECTEURS.md` d'après le catalogue des connecteurs.

fn main() -> std::io::Result<()> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/CONNECTEURS.md");
    std::fs::write(path, wp_scene::catalog::documentation())
}
