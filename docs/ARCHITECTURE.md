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
- relancée alors qu'elle tourne déjà, l'appli envoie `OpenWindow` par ce même chemin à celle qui tourne, puis
  s'arrête ; sans réponse (5 s au plus pour la trouver, 2 s pour répondre), elle ouvre elle-même la fenêtre ;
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
├─ wp-scene    scènes créées dans l'appli : catalogue des effets, shaders WGSL, zones,
│              demandes écrites, contrôle des réponses d'IA, qualité automatique ;
│              sans Windows ni GPU
├─ wp-vision   détection du décor et des personnages (ONNX par tract, sur le processeur)
├─ wp-capture  enregistrement (WGC → NVENC + son mixé), replay buffer en mémoire
├─ wp-system   icône, raccourcis globaux, notifications, démarrage avec Windows, dialogues,
│              son du PC analysé, images libres, assistant local
├─ wp-ui       fenêtre egui (processus --ui)
└─ app         exécutable : orchestration, sessions, son du fond, surveillance
```

Dépendances : `app` → tout ; `wp-ui` → `wp-core`, `wp-codec`, `wp-ffi`, `wp-system` ;
`wp-render`, `wp-system`, `wp-vision`, `wp-ui` et `app` → `wp-scene` ; `wp-ui` → `wp-vision`,
`wp-render` ; `wp-capture` → `wp-codec`, `wp-ffi` ; `wp-codec` / `wp-render` / `wp-system` → `wp-core`.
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

`app::watch` observe, via `wp-ffi::activity`, toutes les 500 ms (100 ms quand des fenêtres
cachent le fond, et aussitôt qu'un événement `SetWinEventHook` signale un mouvement) :
- les fenêtres plein écran ou agrandies, écran par écran ;
- la part du bureau que l'ensemble des fenêtres laisse visible (`wp-core::occlusion`) ;
- la session verrouillée ;
- la batterie ;
- la pause manuelle demandée depuis l'icône.

Les règles de `wp-core::performance` décident de la pause de chaque écran.

- Un décodeur s'arrête quand tous ses écrans sont en pause.
- Les fenêtres du fond ne sont **jamais** détruites par une pause : sans aucun rendu, la
  surface garde sa dernière image.
- Caché par de simples fenêtres : tout reste prêt, la reprise est immédiate (les threads en
  pause sont réveillés par `unpark`, pas par une attente périodique).
- Jeu, verrouillage, batterie ou pause manuelle, après le délai du profil et avec **tous**
  les écrans en pause (`performance::can_release`) : veille profonde. `Session::rest`
  ferme les décodeurs et rend leurs textures ; `Session::wake` les rouvre à la même image
  et les rebranche sur les rendus (`OutputControl::feed`).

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
  placés sous les icônes (`desktop.rs`). L'ordre est revu à chaque ronde (`keep_in_front`) : Explorer
  recrée sa `WorkerW` devant nous quand le fond Windows change. `desktop_cover` reconnaît un bureau
  dessiné par un autre programme (RustyFiles), que `wp_system::rustyfiles` règle à la demande.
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
| `donnees\scenes\*.36scene` | scènes créées (archive zip : `scene.json`, image, `zones/*.png`, `apercu.jpg`) |
| `modeles\*.onnx` | modèles de détection, à côté de l'exe |
| `donnees\etat.toml` | statistiques (fenêtre ouverte seulement) |
| `logs\` | journaux rotatifs quotidiens (`tracing-appender`) |

## 9. Création de fonds animés

```
image ─► wp-vision (fil à part, 2 à 6 s) ─► zones : surfaces et points
                                               │
 demande écrite ─► wp_scene::request ──────────┤
 réponse d'IA ──► wp_scene::assistant ─────────┤ (contrôle, essai caché si effet écrit)
 clics, pinceau ─► wp-ui (create*.rs) ─────────┤
                                               ▼
                 Scene (données JSON) ─► donnees\scenes\*.36scene
                                               ▼
        wp_scene::shader : UN programme WGSL assemblé par scène, réglages en uniformes
                                               ▼
        wp-render::scene : SceneImage (aperçu) ou SceneRenderer (bureau, qualité auto)
```

- **Une scène est une donnée**, jamais un programme : fond (image, dégradé, monde 3D), zones, liste
  d'effets avec leurs réglages, origine de l'image. Tout ce qui est lu est borné par `Scene::clean`.
- **Catalogue** (`wp_scene::catalog`) : un effet s'y déclare une fois (nom, zones admises, réglages, mots
  reconnus). L'interface, le format, les demandes écrites, la notice donnée aux IA et
  [CONNECTEURS.md](CONNECTEURS.md) en sont tirés. Ajouter un effet : une entrée au catalogue et une
  fonction dans `crates/wp-scene/src/shaders/`.
- **Cadre** (`Scene::canvas`, `wp_scene::framing`) : définition pour laquelle l'image est composée. Le même
  calcul (`framing::view`) sert à l'aperçu, au bureau et à l'outil *Cadrer* (`create_frame.rs`). Hors de
  l'image, le shader dessine sa copie floue ou une couleur. Sans cadre, l'image remplit chaque écran.
- **Bouger un curseur** ne change qu'un uniforme ; ajouter un effet recompile le programme.
- **Qualité automatique** (`wp_scene::pace`) : la carte mesure son temps par image ; trop long, la
  finesse baisse par paliers, puis la cadence. Elle remonte quand la charge retombe.
- **Souris et touches** (`wp_ffi::input`) : état lu au moment du dessin, sans crochet global ; quatre
  touches choisies au plus, seulement quand la scène est visible.
- **Enregistrement** : l'éditeur écrit le fichier, le bureau le relit (contrôle toutes les 0,4 s) et
  l'échange sans coupure.

### Effet écrit par une IA

Une fonction WGSL qui rend une couleur. Le langage n'a ni fichier, ni réseau, ni accès au système : c'est
lui, le bac à sable. Quatre barrières avant l'affichage :

1. contrôle du texte (`wp_scene::custom`) : mots interdits, pas de liaison ni de texture, taille limitée ;
2. boucles à compte fixe (96 tours au plus) et travail total plafonné, pour ne pas bloquer la carte ;
3. compilation par `naga`, sans carte graphique ;
4. essai caché (`wp_render::scene::trial`) : refuse ce qui plante, ce qui est trop lent et ce qui clignote plus de trois
   fois par seconde (épilepsie).

### Réseau

`wp_ffi::http` (WinHTTP, intégré à Windows) est le seul code qui se connecte. Il exige `https`, sauf vers
ce PC, une liste de serveurs donnée par l'appelant et revérifiée à chaque redirection, sans cookie ni
identifiant, avec une taille et une durée bornées. Deux appelants, tous deux dans la fenêtre :

| Module | Serveurs admis | Déclencheur |
|---|---|---|
| `wp_system::gallery` | Wikimedia, WordPress, artic.edu, clevelandart.org, metmuseum.org | option activée **et** clic sur *Chercher* |
| `wp_system::assistant` | ce PC seulement | clic sur *Demander* ou *Voir les modèles* |

### Détection

Six modèles chargés l'un après l'autre et libérés aussitôt (voir [MODELES.md](MODELES.md)). Le décor donne la
silhouette ; les autres ne regardent que là. Les zones sont accrochées aux contours par un filtre guidé.
Une trouvaille incertaine est proposée (`Zone::unsure`), jamais animée d'office.

## 10. Vérification et livraison

| Commande | Rôle |
|---|---|
| `verifier.ps1` | format, clippy `-D warnings`, tests, `cargo doc` sans avertissement, `cargo audit`, `cargo deny` |
| `verifier.ps1 -Complet` | ajoute les tests réels (GPU, NVENC, vidéos de test, micro) |
| `empaqueter.ps1 [-Msi]` | zip portable et MSI par utilisateur (WiX 3.14) |
| `.github/workflows/ci.yml` | la même chose sur GitHub Actions |
