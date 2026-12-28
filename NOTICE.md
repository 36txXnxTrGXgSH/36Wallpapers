# Avis de propriété et composants tiers

**36Wallpapers** : © 2026 36txXnxTrGXgSH. Tous droits réservés.

Logiciel propriétaire. Sans autorisation écrite de l'auteur, il est interdit de le modifier, de le
redistribuer, de le vendre ou d'en tirer un autre logiciel. Pouvoir lire le code ici ne donne aucun droit
de réutilisation. Texte complet : [LICENSE](LICENSE).

## Composants tiers

Ils restent sous leur propre licence.

| Composant | Licence | Source |
|---|---|---|
| **FFmpeg 9.1** (avcodec, avformat, avutil, swresample, swscale), compilé par BtbN | **LGPL v3 ou ultérieure** | https://ffmpeg.org, https://github.com/BtbN/FFmpeg-Builds |
| 246 bibliothèques Rust, dont egui et wgpu | MIT, Apache 2.0, BSD, ISC, Zlib, BSL 1.0, Unicode 3.0, CC0, Unlicense, WTFPL | https://crates.io, versions exactes dans `Cargo.lock` |
| Polices fournies avec egui (Hack, Ubuntu Light, Noto Emoji) | MIT et Bitstream Vera, Ubuntu Font Licence 1.0, OFL 1.1 | https://github.com/emilk/egui |

## FFmpeg

Les DLL sont liées dynamiquement, non modifiées et livrées en fichiers séparés à côté de l'exécutable.
Vous pouvez les remplacer par toute version compatible de FFmpeg 9.x. Le texte de leur licence est dans le
dossier `licences\` des paquets.

Les médias du dossier `exemples/` et les images de `docs/`, dessinés par programme, sont dans le domaine public.
