# 36Wallpapers

Fond d'écran **animé** pour Windows 10/11, avec **enregistrement d'écran** et **replay**
(les dernières secondes gardées en mémoire, sauvegardées d'une touche). Vidéos, GIF et
images tournent derrière les icônes du bureau, sur un ou plusieurs écrans, et se mettent
en pause d'eux-mêmes quand personne ne les voit.

Rust · wgpu (DirectX 12) · FFmpeg · egui. En français, réalisé avec Claude.

👉 **Page de présentation : https://36txxnxtrgxgsh.github.io/36Wallpapers/**

> 🔒 **Aucune connexion internet sans votre accord** : 36Wallpapers fonctionne entièrement
> hors ligne (pas de compte, pas de statistiques, pas de mise à jour automatique, aucun port
> ouvert). Une seule fonction utilise internet, la recherche d'images libres : elle est
> **coupée d'origine** et n'envoie que les mots tapés, quand vous cliquez sur *Chercher*.
> Tout reste sur votre PC. Seuls les scripts de **compilation** (`installer.ps1`,
> `installer-outils.ps1`) téléchargent des outils, et uniquement si vous compilez
> vous-même.

![36Wallpapers : la bibliothèque devant un fond animé](docs/images/01-accueil.png)

## Télécharger

Dans la page **[Releases](https://github.com/36txXnxTrGXgSH/36Wallpapers/releases/latest)** :

| Fichier | Pour qui |
|---|---|
| `36Wallpapers-<version>.msi` | **Installation classique**, sans droits administrateur : installe dans `%LOCALAPPDATA%\Programs\36Wallpapers`, ajoute un raccourci au menu Démarrer, se désinstalle par *Paramètres → Applications*. Données dans `%LOCALAPPDATA%\36Wallpapers` (gardées aux mises à jour). |
| `36Wallpapers-<version>-portable.zip` | **Version portable** : à décompresser où vous voulez (clé USB comprise), puis lancer `36Wallpapers.exe`. Toutes les données restent dans le dossier (`donnees\`, `logs\`), rien ailleurs. |

Prérequis : Windows 10 ou 11 64 bits, carte graphique compatible DirectX 12. L'encodage
matériel (NVIDIA NVENC ou AMD AMF) est recommandé pour l'enregistrement ; sinon un
encodeur logiciel prend le relais.

L'exécutable n'est pas signé numériquement : au premier lancement, Windows peut afficher
« Windows a protégé votre ordinateur » → *Informations complémentaires* → *Exécuter quand
même*.

Pour essayer tout de suite : importez le dossier [`exemples/`](exemples/) (vidéos, GIF et
image **dessinés par programme**, domaine public). Les captures de cette page ont été
faites avec ces exemples.

## Fonctionnalités

### Fond d'écran animé
- **Vidéos** (MP4, WebM, MKV, MOV, AVI, M4V, WMV), **GIF animés** et **images** (PNG,
  JPEG, WebP, BMP, TIFF) derrière les icônes du bureau, y compris sur Windows 11 24H2 et
  suivants.
- **Multi-écrans** : un fond commun, un **fond propre par écran**, ou un **panorama**
  étalé sur plusieurs écrans comme une seule image. Option **désynchronisée** (chaque
  écran lit le fond commun avec un décalage).
- Écrans reconnus par **modèle + définition** (EDID) : ils retrouvent leur fond quand on
  les rebranche, même si Windows change leur numéro.
- Boucle **sans à-coup** (un second décodeur prépare le retour au début), fondu de boucle.
- **Décodage matériel** (D3D11VA) et affichage **zéro copie** : l'image décodée ne quitte
  jamais la carte graphique. Une vidéo 1080p60 sur deux écrans coûte environ **2 % de CPU**.
- **Son du fond** calé sur l'image, volume général et par vidéo, et **ducking** : le fond
  baisse le son quand une autre application en joue.
- Icône près de l'horloge : bascule fond animé / fond Windows, pause, choix d'une vidéo,
  lancement au démarrage de Windows. Relancer l'application ouvre sa fenêtre.

### Créer un fond animé
- Partez d'une **image** ou d'un **monde 3D**, puis ajoutez des **effets** : eau, nuages,
  feu, pluie, neige, lucioles, aurore, lumières, spectre musical… Chacun a ses curseurs, ses
  couleurs et son lien facultatif avec la **musique** ou la **souris**.
- **Animation automatique** : l'application trouve le ciel, l'eau, les arbres, le feu, les
  lampes, la lune, les visages, les cheveux, les animaux, puis les anime. Le calcul se fait
  sur votre processeur, en quelques secondes, avec six petits modèles fournis (69 Mo).
- **Cadre au choix** : l'image garde sa définition d'origine, ou s'adapte à celle de l'écran ou à une
  autre ; on la déplace et on l'agrandit à la souris dans ce cadre.
- **Personnages** : respiration, clignement des yeux, regard qui suit le curseur, cheveux et
  vêtements au vent, un réglage par partie.
- **Demande écrite** : « pluie légère et lucioles vertes », « enlève la brume ».
- **Images libres** (option) : Wikimedia Commons, WordPress Photos, Art Institute of Chicago,
  Cleveland Museum of Art, The Met, avec auteur, licence et source gardés dans la scène.
- **Assistant IA** (option) : Ollama ou LM Studio sur votre PC, ou une autre IA par
  copier-coller. Un effet écrit par une IA ne peut que calculer une couleur ; il est contrôlé
  puis essayé à l'écart.
- **Qualité automatique** : la finesse baisse toute seule sur un PC modeste.

Liste complète : [docs/CONNECTEURS.md](docs/CONNECTEURS.md).

### Pause intelligente
- Pause **écran par écran** quand une application est en plein écran (jeu, vidéo) ou
  que des fenêtres cachent le fond (agrandie, ou côte à côte) ; pause à la session
  verrouillée et sur batterie. La dernière image reste affichée et l'animation repart
  aussitôt.
- Profils **Qualité / Équilibré / Économie / Personnalisé**.
- **Veille profonde** : pendant un jeu ou une session verrouillée, la mémoire des décodeurs
  est rendue après un délai, puis la vidéo reprend **à la même image**. Le fond, lui, ne
  disparaît jamais.
- Pause manuelle depuis l'icône ou un raccourci.

### Bibliothèque
- Import par bouton ou **glisser-déposer**, vignettes et analyse en arrière-plan (durée,
  définition, cadence, piste son ♪).
- **Catégories** : Vidéos, Clips (vos enregistrements), GIF, Images ; **favoris**, **tags**,
  recherche, tri.
- **Filtres cumulables** : format (21:9, 16:9, 16:10, 4:3, 9:16 et autres formats mobiles…),
  définition (3440×1440, 1920×1080…), *adapté à l'écran* choisi.
- **Clic droit** : appliquer sur tous les écrans ou un écran précis, modifier, tags,
  **Infos** (fichier, pistes, codecs, débits, dates), afficher dans l'explorateur, export,
  retrait (avec corbeille, récupérable).

![Menu clic droit d'un média de la bibliothèque](docs/images/03-menu-clic-droit.png)

### Éditeur
Réglages **en direct** (le bureau change pendant que vous bougez les curseurs), avec
aperçu identique au rendu final :
- **Lecture** : début, fin, vitesse, fondu de boucle.
- **Cadrage** : remplir, adapter (bandes noires), étirer ; zoom et décalage ; **rognage**
  gauche / haut / droite / bas.
- **Couleurs** : luminosité, contraste, saturation, teinte, gamma, gains RVB, **courbes
  RVB**.
- **Flou** (uniforme, radial, tilt-shift, zoom, mouvement) et **vignettage** (rond, ovale,
  rectangle, couleur).
- **Presets** réutilisables, son coupé ou volume propre à la vidéo, **aperçu animé**.

![L'éditeur : cadrage, couleurs et effets](docs/images/04-editeur.png)

### Capture d'écran et replay
- **Enregistrement** d'un écran, d'une fenêtre ou d'une **zone dessinée**, jusqu'en
  **4K60**, avec le **son système** et le **micro** (mixés, périphériques au choix).
- Encodage matériel **NVENC** (NVIDIA) ou **AMF** (AMD), sinon **OpenH264** logiciel ;
  H.264 ou HEVC.
- **Capture HDR10** automatique quand l'écran est en HDR : HEVC Main10, BT.2020, PQ, avec
  les métadonnées lues par les lecteurs. À la lecture, une vidéo HDR est ramenée
  proprement en SDR (fond, vignettes, aperçu, export).
- **Replay (clip instantané)** : les 30 s à 5 min passées restent en mémoire ; **F9**
  enregistre le clip (écrit en quelques dizaines de millisecondes), ajouté à la
  bibliothèque.
- **Raccourcis globaux** et **notifications** Windows (fin d'enregistrement, clip
  sauvegardé).

![L'onglet Capture](docs/images/05-capture.png)

### Export et partage
- **Export MP4** (H.264 + AAC) ou **WebM** (VP9 + Opus) avec tous les réglages de
  l'éditeur appliqués.
- **Packs `.36wp`** : une vidéo et ses réglages, à partager ou réimporter.
- **Moments forts** : repère les passages intenses d'une capture (son et changements
  d'image) et en fait des extraits.
- **Séquences d'images** numérotées converties en vidéo.
- **Sauvegarde / restauration** de la configuration et de la bibliothèque (`.zip`), avec
  sauvegarde automatique avant chaque restauration.

### Paramètres et confort
- Cadence maximale, son du fond, profils de performance, délai de veille profonde,
  démarrage avec Windows, notifications, langue (français / anglais).
- Onglet **Accueil** : schéma des écrans à leur position réelle avec leur fond, statistiques
  (CPU, mémoire, GPU) de l'application.

![Les paramètres](docs/images/06-parametres.png)

## Confidentialité

- **Aucune connexion internet sans votre accord**, aucun compte, aucune télémétrie. La
  fenêtre et le fond d'écran communiquent entre eux par messages Windows (`WM_COPYDATA`),
  sans port réseau.
- Recherche d'images libres : coupée d'origine (*Paramètres → Création*). Activée, elle envoie
  les mots tapés aux sites choisis, qui voient votre adresse IP comme tout site web.
- Détection et animation : calculées sur votre PC, vos images n'en sortent jamais.
- Configuration, bibliothèque (chemins de vos médias), vignettes, captures et journaux
  restent sur votre PC : dans `%LOCALAPPDATA%\36Wallpapers` (version installée) ou dans
  le dossier de l'application (version portable).
- La désinstallation du MSI garde vos données ; supprimez ce dossier pour tout effacer.

## Compiler depuis les sources

Prérequis : Rust (rustup, MSVC) et les Build Tools de Visual Studio.

```powershell
installer.bat                       # télécharge FFmpeg 9.1 LGPL et libclang dans bin\ (rien n'est installé sur le PC)
demarrer.bat                        # compile en release et lance l'appli
powershell -File verifier.ps1       # format, clippy, tests, doc, cargo audit, cargo deny
powershell -File empaqueter.ps1 -Msi  # zip portable + MSI dans dist\ (WiX : installer-outils.ps1)
```

- Guide complet de l'utilisateur et tests manuels : [LISEZ-MOI.md](LISEZ-MOI.md).
- Architecture (processus, crates, flux d'image, threads, code `unsafe`) :
  [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Analyse technique et étapes de réalisation : [docs/ANALYSE.md](docs/ANALYSE.md).
- Modèles de détection (à placer dans `modeles\`) : [docs/MODELES.md](docs/MODELES.md).
- Régénérer les exemples : `outils\generer-exemples.ps1`.

Organisation : un workspace Rust de 10 crates (`wp-core` logique pure et testée, `wp-ffi`
seul crate à `unsafe` libre pour Win32/WGC/WASAPI, `wp-codec` FFmpeg, `wp-render` wgpu,
`wp-scene` effets et scènes, `wp-vision` détection, `wp-capture`, `wp-system`, `wp-ui` egui,
`app`). La CI GitHub Actions lance la même
vérification que `verifier.ps1`.

## Idées pour la suite et évolutions envisagées

Rien de tout cela n'est encore fait ; c'est la liste des pistes étudiées, par ordre de
priorité. Toutes resteront **utilisables hors ligne** : ce qui touche au réseau ne
fonctionnerait que sur le réseau local, désactivé par défaut.

1. **Playlists et rotation automatique** : changer de fond toutes les X minutes (au hasard
   ou dans l'ordre) à partir d'un tag, des favoris ou d'une catégorie ; programmation selon
   l'heure (fond calme le soir, lumineux le matin) ; écran par écran.
2. **Éclairage d'ambiance** : des lampes connectées prennent la couleur dominante du fond
   ou de l'écran capturé, façon « ambilight ».
3. **Clips plus faciles à partager** : export à taille cible (10, 25 ou 50 Mo) avec
   compression calculée automatiquement ; détection des moments forts **pendant** la
   capture, pour que le replay sauvegarde seul les passages intenses ; découpe rapide puis
   export direct.

Autres pistes :

| Idée | Ce que ça apporte |
|---|---|
| Fonds selon l'heure | la scène change de lumière du matin au soir |
| Vraie profondeur | une carte de profondeur calculée sur le PC, pour une parallaxe qui suit le relief |
| Télécommande locale | changer de fond, mettre en pause ou sauver un clip depuis une tablette ou un téléphone, sur le réseau local seulement |
| IA locale | tags automatiques des médias par un modèle de vision exécuté sur la carte graphique, agrandissement des vieux clips basse définition |
| Écran de verrouillage | une image du fond animé devient aussi le fond de l'écran de verrouillage |
| Fond affiché en vrai HDR | afficher les vidéos HDR en HDR sur un écran HDR, au lieu de les ramener en SDR |
| Métadonnées HDR complètes | ajouter MaxCLL / MaxFALL aux captures HDR10 |

## Licences

- 36Wallpapers est un **logiciel propriétaire, tous droits réservés** ([LICENSE](LICENSE)). L'utilisation
  personnelle et gratuite des versions publiées est autorisée ; modifier, redistribuer ou vendre
  l'application ou son code demande l'accord écrit de l'auteur. Les versions 1.0.0 et 1.0.1 restent
  sous licence MIT.
- Composants tiers : [NOTICE.md](NOTICE.md).
- Les paquets embarquent les DLL de **FFmpeg 9.1** (build LGPL de BtbN), sous licence
  **LGPL v3 ou ultérieure**, liées dynamiquement et non modifiées (texte et avis dans le
  dossier `licences\` des paquets).
- Les bibliothèques Rust utilisées et leurs licences sont contrôlées par `cargo deny`
  ([deny.toml](deny.toml)).
- Les médias du dossier `exemples/` et les images de `docs/` sont dessinés par programme
  et placés dans le domaine public.
