# 36Wallpapers — Analyse technique et plan

*Version 0.9 — 01/12/2026 — étapes 0 à 12 réalisées (roadmap et compléments du cahier des charges) (voir LISEZ-MOI pour l'état et les mesures).*

**Décisions validées (30/11/2026)** : UI **egui** · codec **FFmpeg 9.1 LGPL shared + libclang 18 téléchargés dans `bin\`** (7.1 n'est plus publié par BtbN ; les ffmpeg.exe déjà présents sont statiques) · priorité **lecture** puis capture · commentaires/docs/logs **en français**, identifiants Rust **en anglais**.

**Écarts à l'architecture prévue** : les types d'image NV12, le slot partagé et le recadrage sont dans `wp-core` (pour que `wp-render` ne lie pas FFmpeg) ; `wp-codec` a son propre module `unsafe` (`hw`, accélération D3D11VA) car ffmpeg-next n'expose pas le décodage matériel.

| Étape | État | Mesure |
|---|---|---|
| 0. Preuve de concept | ✅ validée | dégradé 2 écrans : 0,5 % CPU |
| 1. MVP lecture | ✅ validée | vidéo 1080p60 2 écrans : 1,9 % CPU, 60 i/s, 205 Mo |
| 2. MVP UI | ✅ validée | fenêtre egui en processus séparé (~180 Mo, seulement quand elle est ouverte) ; IPC `WM_COPYDATA` → rendu relancé en ~0,1 s |
| 3. Capture | ✅ testée en réel (4K60 sur la télé), à valider | écran ou fenêtre, WGC → NVENC (H.264/HEVC) + son AAC ; **4K60 : 0 image perdue**, NVENC ~60 %, CPU 0,3 %. Zone dessinée reportée à l'étape 4 |
| 4. Replay + clip instantané | ✅ testée, à valider (correctif : raccourci maintenu) | replay de paquets encodés (30 s–5 min), F9 → clip écrit en 59 ms ; raccourcis globaux ; notifications ; capture d'une zone |
| 5. Éditeur | ✅ validée (01/12/2026) | découpe, vitesse, fondu de boucle sans gel (2 décodeurs), cadrage, couleurs, flou, vignettage, presets ; réglages en direct ; GPU 3,6 → 4,9 % avec flou 30 px sur 3 écrans |
| 5 bis. Retours | ✅ validés (01/12/2026) | formes de flou (uniforme, radial, tilt-shift, zoom, mouvement) et de vignettage (ronde, ovale, rectangle, couleur) ; choix des écrans (clé modèle + définition) ; retrait de capture qui ne revient plus + corbeille |
| 6. Audio | ✅ validée (01/12/2026) | son calé sur l'image (WASAPI, recalage > 45 ms), boucle, volume général et par vidéo, muet, ducking (sessions audio des autres applis) ; +0,1 % CPU |
| 7. Multi-écran | ✅ validée (01/12/2026) | un fond propre par écran (`[[displays]]`, un décodeur par fond), panorama (transformation UV par portion du canevas), onglet Accueil (schéma des écrans), GIF et images (image fixe : 0 % CPU), filtres format / définition / écran, catégories, replay expliqué (+ son système, case dans l'icône) |
| 8. Pause intelligente | ✅ validée (01/12/2026) + veille profonde | pause par écran (plein écran, fenêtre agrandie), verrouillage, batterie ; un décodeur ne s'arrête que si tous ses écrans sont en pause ; reprise sans saut ; profils Qualité / Équilibré / Économie ; statistiques dans l'Accueil (`etat.toml`, écrit seulement fenêtre ouverte) ; CPU 2,8 → 0,1 % quand la télé est en plein écran |
| 9. Export et extras | ✅ validée (01/12/2026) + catégorie Clips | veille profonde (VRAM 502 → 113 Mo, reprise à la même image) ; export MP4 (NVENC + AAC) / WebM (VP9 + Opus) avec tous les réglages (rendu CPU identique au shader) ; pack `.36wp` ; moments forts (son + changements d'image) ; sauvegarde/restauration `.zip` avec sauvegarde automatique préalable et migration |
| 10. Industrialisation | ✅ validée (01/12/2026) | zéro copie GPU (D3D11 → D3D12 par textures NV12 partagées, repli RAM automatique ; CPU 2,41 → 1,53 %, GPU 11,8 → 5,8 %) ; `verifier.ps1` + CI GitHub Actions ; `cargo deny` (licences, failles, sources) ; zip portable et MSI par utilisateur (WiX 3.14) ; données dans `%LOCALAPPDATA%` en mode installé |
| 11. Compléments du cahier des charges | ✅ validée (01/12/2026) | micro + choix des périphériques (mixage), encodage AMF / OpenH264 sans NVIDIA, courbes RVB (CPU + GPU), aperçu animé, séquences d'images, désynchronisation, pause manuelle et raccourcis de l'icône, statistiques GPU (compteurs PDH), tests par propriétés (proptest), `cargo doc` / `cargo audit` dans la vérification, ARCHITECTURE.md |
| 11 bis. Retours | ✅ validés (01/12/2026) | rognage gauche/haut/droite/bas (CPU + GPU, avant cadrage) ; icône ♪ des médias avec bande sonore (migration v4 `has_audio`, vérification en arrière-plan) ; fenêtre Infos (fichier, pistes, codecs, débits, dates, bibliothèque) ; HDR vérifié : écrans en SDR 8 bits, capture HDR en attente |
| 12. Capture HDR10 | ✅ livrée, à valider | détection DXGI (G2084/P2020), WGC scRGB FP16 → shaders D3D11 → P010 (BT.2020, PQ, plage limitée) → HEVC Main10 NVENC avec métadonnées ; 3440×1440 HDR sans image perdue ; lecture HDR → SDR (GPU et CPU) pour fond, vignettes, aperçu, export |
| 13. Pause sans disparition du fond | ✅ livrée, à valider (31/12/2026) | fenêtres et dernière image toujours gardées, décodeurs libérés seulement en plein écran ou session verrouillée ; essai `outils\tester-pause.ps1` |
| 14 à 21. Création de fonds animés | ✅ livrées, à valider (31/12/2026) | scènes, effets, détection locale, personnages, demandes écrites, images libres, assistants IA : [PLAN-CREATION.md](PLAN-CREATION.md), essais : [RAPPORT-TESTS.md](RAPPORT-TESTS.md) |

## 0. Configuration de développement

| Élément | Valeur | Conséquence |
|---|---|---|
| OS | Windows 11 Pro **build 26300** (canal Insider) | La structure Progman/WorkerW a changé depuis 24H2 → l'intégration bureau doit gérer les deux dispositions et être testée en premier. |
| GPU | RTX 3080 10 Go (Ampere), **partagée** avec des modèles d'IA locaux | NVENC/NVDEC sont des blocs séparés des cœurs CUDA : la capture ne vole presque rien aux modèles. En revanche la VRAM est précieuse → budget VRAM strict pour le rendu. Pas d'encodage AV1 (Ada seulement) ; décodage AV1 OK. |
| CPU / RAM | Ryzen 7 5700X, 32 Go | Replay buffer en RAM confortable (voir §3.3). |
| Écrans | **2 écrans** : ultrawide 3440×1440 (principal) + tablette 1472×920 à droite, en second écran via **36Screenlink** (écran virtuel) ; une télé 4K s'y ajoute parfois | Multi-écrans réel dès le MVP : DPI et ratios très différents (21:9 vs 16:10), écran virtuel qui peut apparaître/disparaître à chaud → gérer `WM_DISPLAYCHANGE`. Le fond affiché sur la tablette est aussi encodé/streamé par 36Screenlink → cadence réduite par défaut sur cet écran (option « 30 FPS max sur écrans virtuels »). |
| Rust | 1.99 stable MSVC | OK. |
| FFmpeg | des `ffmpeg.exe` déjà présents sur le poste, mais **tous statiques** : ni DLL ni en-têtes | Inutilisables comme bibliothèque. **Décision** : `installer.bat` télécharge FFmpeg 7.1 *shared* (DLL + en-têtes + `.lib`) et libclang (compilation uniquement) dans `bin\`. |
| libclang | absent | Requis par `bindgen` (`ffmpeg-sys-next`) à la compilation seulement ; mis dans `bin\llvm\`, non distribué avec l'exe. |
| Dossier | dossier du projet, vide au départ | Tout (cible de build, FFmpeg, données, logs) reste dans ce dossier. |

## 1. Choix de stack, crate par crate

| Besoin | Choix recommandé | Alternatives | Pourquoi |
|---|---|---|---|
| API Win32 / WinRT | `windows` (Microsoft) | `windows-sys` pour les appels plats | Couvre Win32 + WinRT (Graphics Capture, notifications), typé, maintenu par Microsoft. |
| Rendu | `wgpu` backend **DX12** | DX11 direct via `windows` | Shaders WGSL portables, un seul moteur pour le bureau **et** la prévisualisation dans l'UI egui. DX11 en repli si le swapchain DX12 pose problème sur la fenêtre enfant de Progman (risque n°1, §6). |
| Fenêtrage | `winit` | Win32 brut | La fenêtre wallpaper est créée en Win32 brut (styles spéciaux), l'UI passe par winit/eframe. |
| Capture écran | Windows Graphics Capture (WGC) via `windows` | Desktop Duplication (DXGI) | WGC : capture fenêtre ou écran, bordure jaune désactivable sur Win11, fonctionne avec les jeux en plein écran fenêtré. DXGI en repli pour le plein écran exclusif ancien. |
| Codec | **`ffmpeg-next`** + DLL FFmpeg 7.x dans `bin\` | Media Foundation natif ; `gstreamer-rs` | FFmpeg couvre tous les formats demandés (MP4/WebM/MKV/séquences d'images), NVENC/NVDEC/QSV/AMF via une seule API. Media Foundation = zéro dépendance mais pas de WebM/MKV propre. GStreamer = trop lourd à embarquer. |
| Audio capture | `wasapi` (loopback + *process loopback* pour capturer un seul jeu) | `cpal` | `cpal` ne gère pas le process loopback ; `wasapi` donne le contrôle des formats. |
| Audio lecture | WASAPI partagé direct (`windows`), dans `wp-ffi` | `cpal` | Même code COM que la capture, conversion de format par Windows (AUTOCONVERTPCM), pas de dépendance en plus. |
| UI | **`egui` / `eframe`** (rendu wgpu) | Tauri ; Slint | Rust pur, même GPU/même wgpu que le rendu (prévisualisation sans copie), léger (~10 Mo), démarre vite, cohabite bien avec la tray. Tauri = WebView2 (+100 Mo RAM) mais UI plus « jolie ». Slint = bon compromis mais écosystème plus petit. |
| Tray | `tray-icon` + `muda` (menus) | — | Standard de facto (équipe Tauri), compatible winit. |
| Raccourcis globaux | `global-hotkey` | `RegisterHotKey` brut | Même équipe, gestion propre du thread de messages. |
| Notifications | `tauri-winrt-notification` | WinRT brut | Toasts Windows natifs. |
| Démarrage auto | Clé `HKCU\…\Run` via `windows-registry` | Planificateur de tâches | Pas besoin d'admin. |
| Config | `serde` + `toml` (config) / `serde_json` (bibliothèque) | — | TOML lisible à la main, versionné pour la migration. |
| Bibliothèque | `rusqlite` (bundled) | JSON seul | Tags, recherche, tri, filtres → SQLite est le bon outil, un seul fichier dans `donnees\`. |
| Logs | `tracing` + `tracing-subscriber` + `tracing-appender` | — | Logs rotatifs journaliers dans `logs\`. |
| Erreurs | `thiserror` (crates) + `anyhow` (app) | — | Comme demandé. |
| Concurrence | `std::thread` dédiés pour les boucles temps réel + `crossbeam-channel` ; `tokio` (I/O, minuteurs, export) ; `rayon` (vignettes, analyse) ; `parking_lot` | — | Les boucles capture/décodage/rendu ne doivent pas tourner sur un exécuteur async (latence imprévisible). |
| Stats | `sysinfo` (CPU/RAM) + `nvml-wrapper` (GPU NVIDIA) | Compteurs PDH « GPU Engine » | NVML précis sur la 3080 ; PDH en repli pour AMD/Intel. |
| i18n | `rust-i18n` (fichiers YAML FR/EN) | `fluent` | Simple, macros à la compilation. |
| Tests | `cargo test`, `proptest`, `insta` (snapshots config) | — | — |

## 2. Architecture

### 2.1 Workspace

```
36Wallpapers/
├─ Cargo.toml                 workspace, profils release/release-natif
├─ rust-toolchain.toml  clippy.toml  deny.toml  rustfmt.toml
├─ .github/workflows/ci.yml   build + test + clippy + fmt + audit/deny
├─ installer.bat              télécharge FFmpeg + LLVM (bindgen) dans bin\, compile
├─ demarrer.bat
├─ LISEZ-MOI.md   docs/ (ANALYSE, ARCHITECTURE, GUIDE-UTILISATEUR, GUIDE-DEV, PLAN-TESTS)
├─ bin/            ffmpeg (DLL + en-têtes), llvm (libclang pour bindgen) — hors git
├─ donnees/        bibliotheque.sqlite, captures/, vignettes/, presets/ — hors git
├─ logs/
└─ crates/
   ├─ wp-core      modèles, config (+ migration), bibliothèque, presets, profils, i18n — 0 dépendance Windows
   ├─ wp-ffi       TOUT le code `unsafe` Win32 (WorkerW, WGC, WASAPI, registre, SHQueryUserNotificationState)
   ├─ wp-capture   capture écran/fenêtre/zone, replay buffer, détection de moments forts
   ├─ wp-codec     décodage (NVDEC/D3D11VA → NV12/P010), encodage (NVENC → x264 repli), mux, export
   ├─ wp-render    wgpu : une sortie par écran, shaders (YUV→RGB, réglages, LUT, flou, vignette, fondu de boucle)
   ├─ wp-audio     capture loopback/micro, lecture, ducking
   ├─ wp-system    tray, hotkeys, démarrage auto, toasts, pause intelligente, stats
   ├─ wp-ui        egui : bibliothèque, éditeur, paramètres, prévisualisation
   └─ app          binaire `36Wallpapers.exe`, orchestration
```

Le prompt proposait `capture` à la fois métier et FFI ; je sépare **`wp-ffi`** pour qu'il n'y ait qu'un seul endroit où `unsafe` est autorisé (`#![forbid(unsafe_code)]` dans toutes les autres crates — vérifié à la compilation).

### 2.2 Flux de données

```
LECTURE WALLPAPER (par écran)
  fichier ──► [thread décodeur]  FFmpeg NVDEC ──NV12/P010──► pool de 3-4 trames
                                                         │ (canal borné crossbeam)
                                                         ▼
              [thread rendu] wgpu : upload texture ► shader YUV→RGB + réglages ► swapchain fenêtre WorkerW
                                     │ horloge maître = audio si actif, sinon vsync
              [thread audio] FFmpeg audio ► rééchantillonnage ► cpal  (volume, ducking)

CAPTURE / REPLAY
  WGC (texture D3D11 BGRA/RGBA16F) ──► [thread encodeur] NVENC (zéro copie GPU) ──► paquets H.264/HEVC
  WASAPI loopback/micro ──► [thread audio] PCM ──► AAC/Opus ──► paquets
          paquets ──► anneau mémoire découpé par GOP (30/60/120 s)
          hotkey F9 ──► mux des N dernières secondes ──► MP4 dans donnees\captures + vignette + toast

CONTRÔLE
  UI egui / tray / hotkeys ──commandes──► orchestrateur (app) ──► états des sous-systèmes
  pause intelligente (plein écran, verrouillage, batterie) ──► orchestrateur
```

### 2.3 Threads

- 1 thread **rendu** par écran (ou un seul thread pour le mode panorama/synchro) ; vsync, cadence limitée par le profil (30/60/natif).
- 1 thread **décodeur** par vidéo distincte (deux écrans sur la même vidéo synchronisée = un seul décodeur).
- Capture : 1 thread WGC + 1 encodeur + 1 audio, tous démarrés **seulement** quand le replay buffer est actif.
- Thread **UI** (eframe) : n'existe que quand la fenêtre est ouverte → au repos il ne reste que tray + rendu + décodeur.
- `tokio` (runtime à 2 threads) pour export, import, génération de vignettes, sauvegarde config.

## 3. Points techniques clés et compromis

### 3.1 Intégration bureau (WorkerW)
- Ancien Windows : envoyer `0x052C` à `Progman` → une `WorkerW` apparaît derrière les icônes → on y attache notre fenêtre.
- **Windows 11 24H2+ (votre cas)** : `SHELLDLL_DefView` et la nouvelle `WorkerW` sont des **enfants** de `Progman`. Il faut insérer notre fenêtre comme enfant de Progman, entre DefView (icônes) et WorkerW, avec `WS_EX_LAYERED`. Le code détectera les deux dispositions.
- Redémarrage d'Explorer (`TaskbarCreated`) → réattachement automatique.
- Multi-écrans : une seule WorkerW couvre tout le bureau virtuel → une fenêtre enfant par écran positionnée aux coordonnées du moniteur, DPI-aware v2.

### 3.2 Décodage vidéo
- **MVP** : NVDEC/D3D11VA → copie NV12 en RAM → upload texture wgpu → conversion YUV→RGB dans le shader. 1080p60 ≈ 180 Mo/s de copie, 3440×1440@60 ≈ 450 Mo/s : quelques % de CPU.
- **Itération perf** : zéro copie (texture D3D11 partagée → DX12 via `wgpu::hal`). Gain CPU important mais code `unsafe` délicat → après le MVP, mesures à l'appui.
- **Compromis** : boucle parfaite → on décode le segment in/out et on fait un fondu enchaîné GPU sur les dernières N trames ; pour les clips courts (< 10 s), mise en cache des trames décodées en VRAM (limitée par le budget VRAM du profil).

### 3.3 Capture et replay buffer
- Encodage continu NVENC en mémoire, coupé aux images clés (GOP 1 s) pour que la sauvegarde soit un simple *remux* instantané sans réencodage.
- Mémoire : 3440×1440@60 en HEVC 50 Mb/s ≈ 375 Mo pour 60 s, 750 Mo pour 2 min. 4K60 à 80 Mb/s sur 2 min ≈ 1,2 Go. Plafond configurable.
- **10 bits / HDR** : HEVC Main10 via NVENC (P010). Pas d'AV1 en encodage sur 3080. Par défaut : 8 bits sRGB (compatibilité maximale), 10 bits en option.
- Le replay buffer occupe NVENC en permanence : la 3080 accepte plusieurs sessions, aucun conflit avec les modèles IA (CUDA).

### 3.4 Pause intelligente
- `SHQueryUserNotificationState` (jeu D3D plein écran, présentation) + comparaison rect fenêtre premier plan / moniteur (plein écran fenêtré).
- `WTSRegisterSessionNotification` (verrouillage), `GetSystemPowerStatus` (batterie), occlusion totale du bureau.
- En pause : décodeur arrêté, **VRAM libérée** si pause > 30 s (utile vu le partage avec les modèles IA).

### 3.5 Audio et ducking
- Ducking : énumération des sessions audio (`IAudioSessionManager2` + `IAudioMeterInformation`) toutes les 100 ms ; si une autre session dépasse un seuil → volume du wallpaper baissé en fondu.

## 4. Objectifs de performance (à mesurer, pas promis)

| Scénario | Cible |
|---|---|
| Wallpaper 1080p60 au repos (UI fermée) | CPU < 3 %, RAM < 150 Mo, VRAM < 300 Mo |
| Wallpaper 3440×1440@60 | CPU < 4 % en MVP (copie), < 2 % en zéro copie |
| Replay buffer 1440p60 actif | 0 image perdue, CPU < 5 % |
| Capture 4K60 | 0 image perdue (écran virtuel Parsec en 4K pour le test) |

Mesures : compteurs internes (`tracing` + histogrammes de temps par trame), Tracy optionnel (`tracing-tracy` derrière un *feature*), PresentMon pour les images perdues.

## 5. Plan étape par étape (roadmap)

| Étape | Contenu | Validation |
|---|---|---|
| **0. Preuve de concept** | Fenêtre derrière les icônes sur votre build 26300 + rendu wgpu d'un dégradé animé. | Visible derrière les icônes **sur les deux écrans** (ultrawide + tablette 36Screenlink), icônes cliquables, survit au redémarrage d'Explorer et à la déconnexion/reconnexion de la tablette. **Si ça échoue ici, on ajuste avant tout le reste.** |
| **1. MVP lecture** | Workspace complet + config + logs + import MP4/WebM/MKV + décodage NVDEC + lecture en boucle sur l'écran + tray (pause/reprise/quitter) + démarrage auto. | 1080p60 < 3 % CPU. |
| **2. MVP UI** | egui : bibliothèque (vignettes, favoris, tags, recherche), application d'un wallpaper, paramètres, FR/EN. | — |
| **3. Capture simple** | WGC écran/fenêtre/zone + NVENC + audio loopback → enregistrement start/stop. | 4K60 sans perte. |
| **4. Replay buffer + clip instantané** | Anneau mémoire, hotkeys configurables, toasts. | Sauvegarde < 1 s. |
| **5. Éditeur** | Découpe in/out, fondu de boucle, adaptation (recadrage/zoom/étirement/letterbox), réglages couleur, courbes RVB, flou, vignette, vitesse, presets, prévisualisation temps réel. | — |
| **6. Audio** | Lecture du son du wallpaper, volume/mute, ducking. | — |
| **7. Multi-écrans avancé** | Un wallpaper par écran, panorama, synchro, preview sur écran virtuel Parsec. | — |
| **8. Système** | Pause intelligente complète, profils Économie/Équilibré/Performance, statistiques. | — |
| **9. Export et extras** | Export MP4/WebM, pack portable `.36wp`, détection de moments forts, sauvegarde/restauration config + migration. | — |
| **10. Industrialisation** | Zéro copie GPU, CI, `cargo deny/audit`, MSI (cargo-wix) + zip portable, docs complètes. | — |

Chaque étape = code compilable, `clippy -D warnings` propre, tests, et un point de validation avec vous.

## 6. Risques et contournements

| Risque | Impact | Contournement |
|---|---|---|
| Build Insider 26300 : disposition WorkerW susceptible de changer encore | Wallpaper invisible ou par-dessus les icônes | Étape 0 dédiée ; détection dynamique ; logs détaillés de l'arbre de fenêtres. |
| ~~Swapchain DX12 (flip model) sur fenêtre enfant `WS_EX_LAYERED`~~ | — | **Levé à l'étape 0 (30/11/2026)** : DX12 fonctionne sur la build 26300, 60 FPS sur les deux écrans, 0,5 % CPU. Vulkan reste disponible (`--backend vulkan`). |
| Compilation `ffmpeg-next` sous Windows (bindgen → libclang, en-têtes FFmpeg) | Build difficile | `installer.bat` télécharge FFmpeg *shared* + LLVM dans `bin\` et règle `FFMPEG_DIR` / `LIBCLANG_PATH` localement. Versions figées. |
| Licence FFmpeg (LGPL si build shared sans GPL) | Distribution | DLL dynamiques LGPL ; x264 (GPL) exclu → repli CPU via encodeur LGPL (OpenH264) ou NVENC obligatoire. |
| Jeux anti-triche bloquant la capture | Capture noire | WGC est l'API officielle (rarement bloquée) ; documenté comme limite. |
| VRAM partagée avec les modèles IA | OOM d'un service | Budget VRAM par profil, libération en pause, pas de cache de trames en profil Économie. |
| Code `unsafe` FFI | Sûreté | Confiné à `wp-ffi`, `// SAFETY:` systématique, wrappers RAII (Drop) pour chaque handle COM/Win32, tests. |


## 7. Écarts restants avec le cahier des charges

- **Capture HDR / 10 bits** : faite à l'étape 12 (HDR10). Restent hors champ : les
  métadonnées statiques de mastering (MaxCLL / MaxFALL), facultatives, et l'affichage du
  fond lui-même en HDR (le fond est rendu en SDR, que Windows place au niveau de blanc
  SDR choisi). Une capture HDR
  demanderait une texture WGC 16 bits flottants, une conversion PQ/BT.2020 et du HEVC
  Main10 : à faire si un écran HDR est utilisé.
- **tokio / rayon** : non retenus. Les boucles temps réel sont des threads dédiés (latence
  prévisible), et le parallélisme CPU de l'export passe par `std::thread::scope`, sans
  dépendance de plus.
- **Encodage AMD (AMF)** : branché, mais pas testé faute de carte AMD sur ce poste ; en
  cas d'échec, OpenH264 prend le relais.
