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
| 313 bibliothèques Rust, dont egui, wgpu et tract | MIT, Apache 2.0, BSD, ISC, Zlib, BSL 1.0, Unicode 3.0, CC0, Unlicense, WTFPL | https://crates.io, versions exactes dans `Cargo.lock` |
| Modèles de détection : EfficientViT-Seg, MediaPipe Face Landmarker, RTMPose | Apache 2.0 | [docs/MODELES.md](docs/MODELES.md) |
| Modèles de détection : Anime-Face-Segmentation (© 2025 siyeong), anime-face-detector (© 2021 hysts) | MIT | [docs/MODELES.md](docs/MODELES.md) |
| Méthodes d'animation d'une image, d'après **AnimatedWall** | MIT, © 2026 Cateye-dev | https://github.com/Cateye-dev/AnimatedWall |
| Polices fournies avec egui (Hack, Ubuntu Light, Noto Emoji) | MIT et Bitstream Vera, Ubuntu Font Licence 1.0, OFL 1.1 | https://github.com/emilk/egui |

## AnimatedWall

L'onglet *Créer* reprend des idées et des méthodes d'AnimatedWall, réécrites en Rust et en WGSL. Sa licence :

> MIT License. Copyright (c) 2026 Cateye-dev
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
> documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
> rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
> persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
> Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
> WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
> COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
> OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## FFmpeg

Les DLL sont liées dynamiquement, non modifiées et livrées en fichiers séparés à côté de l'exécutable.
Vous pouvez les remplacer par toute version compatible de FFmpeg 9.x. Le texte de leur licence est dans le
dossier `licences\` des paquets.

Les médias du dossier `exemples/` et les images de `docs/`, dessinés par programme, sont dans le domaine public.
