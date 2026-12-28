# Licence et conformité

> Mis à jour le 28/12/2026. Le texte qui fait foi est [LICENSE](../LICENSE). Ce document aide à rester en
> règle ; ce n'est pas un avis juridique.

## 1. Licence de 36Wallpapers

Propriétaire, tous droits réservés, depuis le 28/12/2026.

| | Permis sans demander | Demande un accord écrit |
|---|---|---|
| Versions publiées | les télécharger, les utiliser gratuitement pour soi | les modifier, les redistribuer, les vendre |
| Code source | le lire sur GitHub | le réutiliser, l'adapter, en tirer un autre logiciel |

Le dépôt est public : les conditions de GitHub permettent à ses utilisateurs de le voir et de le dupliquer
(« fork ») sur GitHub. Cela ne leur donne aucun autre droit.

## 2. Historique

| Versions | Licence |
|---|---|
| 1.0.0 et 1.0.1 | MIT, définitivement : ce droit ne se reprend pas |
| suivantes | propriétaire ([LICENSE](../LICENSE)) |

## 3. Composants tiers

Liste complète : [NOTICE.md](../NOTICE.md).

| Licence | Composants | Compatible avec une licence propriétaire ? | À respecter |
|---|---|---|---|
| LGPL v3 ou ultérieure | FFmpeg 9.1 | oui, sous conditions | DLL séparées et remplaçables ; signaler leur usage ; joindre les textes LGPL v3 et GPL v3 ; autoriser l'ingénierie inverse pour les modifier |
| MIT, Apache 2.0, BSD, ISC, Zlib, BSL, Unicode, CC0, Unlicense, WTFPL | bibliothèques Rust | oui | reproduire les avis de copyright |
| OFL 1.1, Ubuntu Font Licence | polices d'egui | oui | ne pas vendre les polices seules, garder leur licence |

## 4. Avant chaque version

1. `cargo deny check licenses` : refuse toute licence absente de [deny.toml](../deny.toml).
2. Vérifier que FFmpeg vient bien d'une version LGPL : `ffmpeg -version` ne doit contenir ni `--enable-gpl` ni `--enable-nonfree`.
3. Refuser toute nouvelle dépendance GPL ou AGPL ; une bibliothèque LGPL doit rester remplaçable par l'utilisateur.
4. `empaqueter.ps1` joint `LICENSE`, la licence de FFmpeg et `AVIS.txt` : le vérifier dans le zip et le MSI.
