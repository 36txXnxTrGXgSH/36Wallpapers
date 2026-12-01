# Architecture de 36Wallpapers

Guide du développeur : comment l'application est découpée, comment les données circulent,
quels threads tournent et où se trouve le code `unsafe`. Le guide utilisateur est le
[LISEZ-MOI](../LISEZ-MOI.md) ; l'analyse et la roadmap sont dans [ANALYSE.md](ANALYSE.md).

## 1. Deux processus

| Processus | Lancement | Rôle |
|---|---|---|
| **Appli principale** | `36Wallpapers.exe` | fond d'écran (décodage, rendu, son), capture et replay, icône, raccourcis, pause intelligente |
| **Fenêtre** | `36Wallpapers.exe --ui` (lancée par l'icône) | bibliothèque, éditeur, capture, paramètres, Accueil |

Les deux ne partagent **aucune mémoire** :

- la fenêtre écrit `donnees\config.toml` puis prévient l'appli par `WM_COPYDATA`
  (`wp-ffi::ipc`, aucun port réseau) ;
- l'appli répond par des bits d'état (enregistrement, replay) ;
- elle publie ses statistiques dans `donnees\etat.toml`, seulement quand la fenêtre est
  ouverte.

Une fenêtre qui plante n'arrête jamais le fond d'écran, et la fermer libère toute sa
mémoire (environ 180 Mo).

## 2. Crates

```
crates/
├─ wp-core     logique pure, sans Windows ni GPU ni FFmpeg : configuration, bibliothèque
│              SQLite, effets (CPU, identiques au shader), cadrage, formats, règles de pause,
│              moments forts, packs .36wp, sauvegardes, textes FR/EN
├─ wp-ffi      SEUL crate où `unsafe` est libre : Win32 (WorkerW, écrans, EDID, messages,
│              IPC), capture WGC, WASAPI (loopback, micro, sortie), activité (plein écran,
│              verrouillage), compteurs GPU, corbeille, heure locale
├─ wp-codec    FFmpeg : lecture en boucle (D3D11VA, zéro copie), son, analyse, vignettes,
│              encodage (NVENC → AMF → OpenH264), export MP4/WebM, moments forts,
│              séquences d'images, aperçu animé ; `unsafe` limité à `hw`, `hwenc`, `share`
├─ wp-render   wgpu (DX12) : rendu vidéo (shader `video.wgsl`) et dégradé ; `unsafe`
│              limité à `shared` (import des textures partagées)
├─ wp-capture  enregistrement (WGC → NVENC + son mixé), replay buffer en mémoire
├─ wp-system   icône, raccourcis globaux, notifications, démarrage avec Windows, dialogues
├─ wp-ui       fenêtre egui (processus --ui)
└─ app         exécutable : orchestration, sessions, son du fond, surveillance
```

Dépendances : `app` → tout ; `wp-ui` → `wp-core`, `wp-codec`, `wp-ffi`, `wp-system` ;
`wp-capture` → `wp-codec`, `wp-ffi` ; `wp-codec` / `wp-render` / `wp-system` → `wp-core`.
`wp-core` ne dépend d'aucun autre crate du projet : c'est là que vivent les calculs
testables (tests unitaires et tests par propriétés `crates/wp-core/tests/proprietes.rs`).

## 3. Flux d'une image de fond d'écran

```
fichier ─► démultiplexage (FFmpeg) ─► décodage D3D11VA (NVDEC)
          │
          ├─ zéro copie : CopySubresourceRegion → texture NV12 partagée (réserve de 8)
          │               └─ handle NT ─► D3D12 OpenSharedHandle ─► wgpu (texture NV12)
          └─ repli : av_hwframe_transfer → RAM (NV12) ─► write_texture
                      ▼
               FrameSlot (dernière image, « latest value »)
                      ▼ (un thread de rendu par écran)
               shader video.wgsl : YUV→RVB, cadrage/panorama, flou, couleurs, courbes,
               vignettage, fondu de boucle ─► swapchain de la fenêtre enfant de Progman
```

- **Horloge** : le décodeur présente chaque image à son horaire (`Clock`), découpe et
  vitesse comprises. Un second décodeur (« standby ») prépare le début de boucle pendant
  les temps morts, ce qui supprime le gel au retour au début. La pause arrête l'horloge
  et décale son origine.
- **Son** : `app::audio` décode la piste à part et se cale sur le `SyncPoint` publié par
  la vidéo à chaque image. Il se recale au-delà de 45 ms d'écart. Le ducking s'appuie sur
  les sessions audio des autres applis.
- **Réglages en direct** : `SharedSettings` (`Arc<RwLock<WallpaperSettings>>`) est relu
  par le décodeur et par chaque rendu à chaque image. L'éditeur agit donc sans recharger
  la vidéo.

### Capture HDR10

Écran en HDR (`wp-ffi::hdr::monitor_hdr`) → WGC en `R16G16B16A16_FLOAT` (scRGB) →
`Hdr10Converter` (deux pixel shaders D3D11 compilés au démarrage : plan Y puis plan UV
d'une texture P010 du pool FFmpeg) → `hevc_nvenc` Main10, couleurs BT.2020 / PQ marquées
dans le flux (`hwenc::mark_hdr10`). À la lecture, `ColorInfo::pq` déclenche la
conversion `pq_to_sdr` dans le shader (et sur le CPU pour vignettes, aperçus, export).

## 4. Sessions et écrans

Une **session** (`app::session`) regroupe toutes les surfaces pour une disposition
donnée : écrans, Explorer, fonds. Elle est reconstruite entièrement dans ces cas :
- Explorer redémarre (`TaskbarCreated`) ;
- un écran change (`WM_DISPLAYCHANGE`, ou disposition différente au contrôle de santé
  toutes les 2 s) ;
- le plan d'affichage change (fond, écrans, panorama, désynchronisation).

Le **plan** (`Plan`) associe un fond à chaque écran :
- fond commun ou fond propre (`[[displays]]`) ;
- les écrans sont reconnus par leur clé stable « modèle:LxH » (lue dans l'EDID) ;
- **un décodeur par fond utilisé**, partagé par les écrans qui l'affichent ;
- le panorama calcule pour chaque écran sa portion du canevas commun (`fit::Span`) ;
- la désynchronisation donne une copie décalée du fond commun à chaque écran.

## 5. Threads

| Thread | Rôle |
|---|---|
| principal | pompe Win32, icône, raccourcis, IPC, surveillance (0,5 s), sessions |
| `decodeur-video` (un par fond) | démultiplexage, décodage, zéro copie, horloge |
| `rendu-DISPLAYn` (un par écran) | attente d'une image, dessin, présentation (Fifo) |
| `son-du-fond` | WASAPI sortie, synchro, volume, ducking |
| `capture` / `son-capture` / encodage | WGC, WASAPI loopback + micro (mixés), NVENC |
| fenêtre : `tache`, analyse, aperçu | export, packs, moments forts, sauvegarde ; vignettes ; aperçu animé |

Les boucles temps réel sont des `std::thread` dédiés, pas un exécuteur asynchrone : leur
latence doit être prévisible. Les canaux sont ceux de `std`, l'état partagé passe par
des atomiques et des `Mutex` / `RwLock` très courts.

## 6. Pause intelligente et veille profonde

`app::watch` observe toutes les 500 ms, via `wp-ffi::activity` :
- les fenêtres plein écran ou agrandies, écran par écran ;
- la session verrouillée ;
- la batterie ;
- la pause manuelle demandée depuis l'icône.

Les règles de `wp-core::performance` décident de la pause de chaque écran.

- Un décodeur s'arrête quand tous ses écrans sont en pause.
- Après le délai du profil avec **tous** les écrans en pause, la session est détruite :
  c'est la veille profonde, qui libère ~400 Mo de VRAM. Elle est reconstruite à la même
  position dès qu'un écran redevient visible.

## 7. Code `unsafe`

Les règles de lint suivent les crates :

| Crates | Règle |
|---|---|
| tous | `unsafe_code = "forbid"` |
| `wp-ffi` | `unsafe` libre, chaque bloc commenté `// SAFETY:` |
| `wp-codec`, `wp-render` | `deny`, avec `allow` dans `hw`, `hwenc`, `share` et `shared` |

Partout, `clippy::undocumented_unsafe_blocks = "deny"`.

Points délicats :

- **WorkerW / Progman** (Windows 11 24H2+) : les surfaces sont des enfants de Progman
  placés sous les icônes (`desktop.rs`).
- **Zéro copie** : D3D11 côté FFmpeg et D3D12 côté wgpu. La synchronisation est une
  attente CPU de la copie (requête d'événement) avant publication, avec une réserve de 8
  textures. wgpu-hal utilise `windows` 0.58, d'où le renommage `windows058` dans
  `wp-render`.
- **FFmpeg** : ffmpeg-next n'expose ni D3D11VA ni les contextes matériels. Les pointeurs
  C sont manipulés dans `hw.rs`, `hwenc.rs` et `share.rs`.

## 8. Données

Selon le mode, les données vont à des endroits différents :
- **mode portable** (un `LISEZ-MOI.md` à côté de l'exe ou au-dessus) : dans le dossier de
  l'appli ;
- **mode installé** : dans `%LOCALAPPDATA%\36Wallpapers`.

| Fichier | Contenu |
|---|---|
| `donnees\config.toml` | configuration (versionnée, valeurs manquantes complétées) |
| `donnees\bibliotheque.sqlite` | médias, tags, favoris, réglages par média (migrations SQL) |
| `donnees\vignettes\` `presets\` `captures\` `exports\` `packs\` `imports\` `sauvegardes\` | ce que leur nom indique |
| `donnees\etat.toml` | statistiques (fenêtre ouverte seulement) |
| `logs\` | journaux rotatifs quotidiens (`tracing-appender`) |

## 9. Vérification et livraison

| Commande | Rôle |
|---|---|
| `verifier.ps1` | format, clippy `-D warnings`, tests, `cargo doc` sans avertissement, `cargo audit`, `cargo deny` |
| `verifier.ps1 -Complet` | ajoute les tests réels (GPU, NVENC, vidéos de test, micro) |
| `empaqueter.ps1 [-Msi]` | zip portable et MSI par utilisateur (WiX 3.14) |
| `.github/workflows/ci.yml` | la même chose sur GitHub Actions |
