# 36Wallpapers

Fond d'écran animé pour Windows, écrit en Rust.

> État : **1.1.3** : bouton *Laisser voir le fond animé* réparé. **1.1.2** : relancer l'appli ouvre sa fenêtre. **1.1.1** : corrections de la création de fonds animés (cadre de l'image, boutons de la
> bibliothèque, fond caché par Windows ou RustyFiles). **1.1.0** : création (étapes 13 à 21, voir
> [docs/PLAN-CREATION.md](docs/PLAN-CREATION.md)). Avant elle : **étape 12** (capture HDR10) puis **étape 11** (compléments du cahier des charges) : micro et choix des
> périphériques, encodage sans NVIDIA, courbes RVB, aperçu animé, séquences d'images,
> écrans désynchronisés, statistiques GPU, pause manuelle. Étape 10 : affichage zéro
> copie, vérifications automatiques, zip portable et installateur MSI. Export MP4/WebM, packs `.36wp`, moments
> forts, sauvegarde de la configuration. Le fond se met en pause tout seul quand
> personne ne le voit (jeu en plein écran, fenêtre agrandie, session verrouillée).
> Une vidéo, un GIF ou une image tourne derrière les
> icônes de chaque écran choisi — un fond commun, un fond propre par écran, ou un panorama
> étalé sur plusieurs écrans —, découpé, accéléré, recadré, retouché et fondu en boucle
> selon ses réglages, avec son son calé sur l'image et baissé automatiquement quand une
> autre appli joue. Une fenêtre (Accueil, Bibliothèque, Capture, Paramètres) gère le tout,
> et l'appli enregistre un écran, une fenêtre
> ou une zone jusqu'en 4K60 avec le son système, y compris les dernières secondes déjà
> passées (F9). Analyse complète et roadmap : [docs/ANALYSE.md](docs/ANALYSE.md).

## Installer (utilisateur)

Deux façons, au choix, sans droits administrateur :

| Paquet | Installation | Données (configuration, bibliothèque, captures, journaux) |
|---|---|---|
| `36Wallpapers-<version>.msi` | double-clic : installe dans `%LOCALAPPDATA%\Programs\36Wallpapers`, raccourci dans le menu Démarrer, lance l'appli ; désinstallation par *Paramètres → Applications* | `%LOCALAPPDATA%\36Wallpapers` (gardées à la désinstallation et aux mises à jour) |
| `36Wallpapers-<version>-portable.zip` | dézipper n'importe où (clé USB comprise) et lancer `36Wallpapers.exe` | à côté de l'exe (`donnees\`, `logs\`) : le `LISEZ-MOI.md` présent dans le dossier active le mode portable |

Prérequis : Windows 10/11 64 bits, carte graphique DirectX 12. Les paquets se construisent
avec `empaqueter.ps1` (voir *Développement*).

## Compiler depuis les sources (une fois)

```
installer.bat
```

Télécharge dans `bin\` (rien n'est installé sur le PC) puis compile :

| Dépendance | Rôle | Taille |
|---|---|---|
| FFmpeg 9.1 LGPL *shared* (build BtbN) | décodage vidéo (DLL + en-têtes) | ~80 Mo |
| libclang 18.1.1 (PyPI, SHA-256 vérifiée) | génération des liaisons FFmpeg, **compilation seulement** | ~26 Mo |

Les versions et empreintes installées sont notées dans `bin\VERSIONS.txt`. Prérequis :
Rust (rustup) et les outils de compilation MSVC (Visual Studio Build Tools).

## Lancer

```
demarrer.bat
```

Compile si besoin, lance l'appli (sans fenêtre console) et se ferme. Tout se pilote
depuis l'**icône près de l'horloge** (disque en dégradé = fond animé, gris = fond Windows) :

- **clic gauche** : bascule entre le fond animé et le fond Windows d'origine ;
- **clic droit** :
  - *Ouvrir 36Wallpapers* : la fenêtre de bibliothèque et de paramètres (voir plus bas) ;
  - *Fond animé* (case à cocher) ;
  - *Choisir une vidéo…* : MP4, WebM, MKV, MOV, AVI, M4V, WMV ;
  - *Revenir au dégradé (sans vidéo)* ;
  - *Lancer au démarrage de Windows* (case à cocher, sans droits administrateur) ;
  - *Quitter 36Wallpapers*.

Windows 11 range d'abord les nouvelles icônes dans le menu caché `^` : glissez-la sur la
barre des tâches, ou activez-la dans *Paramètres → Personnalisation → Barre des tâches →
Autres icônes de la barre d'état système*.

La vidéo **remplit** chaque écran sans déformation : sur l'ultrawide 21:9, une vidéo 16:9
est rognée en haut et en bas ; sur la tablette 16:10, légèrement sur les côtés.

Une seule instance à la fois : relancer 36Wallpapers quand il tourne déjà ouvre sa fenêtre (ou la
ramène devant si elle est réduite ou cachée), même si l'appli en marche ne répond plus.

### La fenêtre

**Accueil** (onglet ouvert par défaut) : schéma des écrans branchés, **à leur position
réelle**, chacun rempli de la vignette de son fond avec le même cadrage que sur le bureau
(bord bleu : fond commun ; bord orange : fond propre ; gris : écran non utilisé, fond
Windows). Sous le schéma :
- **Panorama** : le fond commun s'étend sur tous ses écrans comme une seule image (une
  vidéo 7280×2160 sur l'ultrawide + la télé, par exemple), au lieu d'être répété.
- Une fiche par écran : son fond actuel, *Choisir dans la bibliothèque…* (la bibliothèque
  s'ouvre avec le bandeau « Choisissez un fond pour … » : *Appliquer* ou double-clic donne
  alors ce fond à cet écran seulement), *Revenir au fond commun*, *Ne plus utiliser cet
  écran* / *Utiliser cet écran*.
- **Fond caché par un autre programme** : si RustyFiles dessine son propre bureau par-dessus celui de
  Windows, un encadré le dit, avec le bouton *Laisser voir le fond animé*. Il active l'option
  « Live wallpaper apps » de RustyFiles (`desktop_live_wallpaper`) et rien d'autre : son bureau devient
  transparent, ses icônes restent devant l'animation. L'appli n'y touche jamais d'elle-même.


**Bibliothèque** :
- *+ Importer des vidéos…* (sélection multiple), ou **glisser-déposer** des fichiers sur la
  fenêtre : vidéos (MP4, WebM, MKV, MOV, AVI, M4V, WMV), **GIF animés** et **images**
  (PNG, JPEG, WebP, BMP, TIFF).
- **Volet de gauche** : catégories *Tout*, *Vidéos*, *GIF*, *Images* (avec leur nombre),
  et *Favoris*.
- **Filtres cumulables** (deuxième ligne) : *Format* (paysage 32:9, 21:9, 2:1, 16:9, 16:10,
  3:2, 4:3, 5:4, 1:1 ; portrait/mobiles 4:5, 3:4, 2:3, 9:16, 9:19,5, 9:20, 9:21 ; autres),
  *Définition* (celles présentes dans la bibliothèque, nommées : 3440×1440 · UWQHD,
  3840×2160 · 4K UHD…), *Adapté à l'écran* (médias aux mêmes proportions qu'un écran
  branché, à 3 % près), et *Effacer les filtres*. Chaque carte affiche son format.
- **Clic droit → Appliquer sur ▸** *Tous les écrans* ou un écran précis (✔ = mêmes
  proportions que l'écran) : chaque écran peut avoir son propre fond, autant de fonds que
  d'écrans. *Appliquer* (bouton ou double-clic) = tous les écrans, fonds propres retirés.
- Une image fixe ne coûte rien une fois affichée (décodée une fois, 0 % CPU) ; un GIF est
  décodé en logiciel (léger). L'éditeur masque *Lecture* et *Son* pour les images. Chaque vidéo est analysée en arrière-plan (durée, définition, cadence) et reçoit
  une vignette prise à 10 % de sa durée.
- **Appliquer** (ou double-clic sur la vignette) : la vidéo passe en fond d'écran.
- ☆/★ : favori ; **clic droit** sur une carte : appliquer, modifier, favori, *Modifier les
  tags…*, afficher dans l'explorateur, *Retirer de la bibliothèque*. Le retrait demande
  confirmation et propose de **mettre aussi le fichier à la corbeille** (coché d'office pour
  les captures, récupérable). Une capture retirée n'est plus ré-importée automatiquement ;
  la ré-importer à la main annule le retrait.
- Recherche (nom ou tag), filtre *Favoris*, filtre par tag, tri par nom / date d'ajout / durée.
- En bas : case *Fond animé actif*, menu **🖵 Écrans** (tous, ou seulement ceux cochés : les
  autres gardent le fond Windows), bouton **🔊/🔇** du son, et nom du fond actuel. La vidéo
  choisie depuis l'icône rejoint automatiquement la bibliothèque.
- Les écrans sont reconnus par **modèle + définition** (lus dans l'EDID, ex. « ECRAN34UW —
  3440×1440 »), pas par leur numéro `DISPLAYxx` qui change à chaque branchement. Un écran
  choisi mais débranché reste dans la liste (« débranché ») et retrouve le fond à son retour.

**Paramètres** : cadence maximale (10 à 144 i/s), **son du fond** (voir plus bas),
démarrage avec Windows, langue
(français / anglais, appliquée aussi au menu de l'icône), dossier des données.

La fenêtre est un **processus séparé** (`36Wallpapers.exe --ui`) : la fermer libère toute
sa mémoire (~180 Mo, dont les polices japonaises/chinoises/coréennes), et un plantage de
la fenêtre n'interrompt jamais le fond d'écran. Elle modifie `config.toml` puis prévient
l'appli par un message Windows (`WM_COPYDATA`) — aucun port réseau.

### Enregistrer l'écran

- **Icône** → clic droit → *Démarrer l'enregistrement* (l'icône devient rouge) ; même entrée
  pour arrêter.
- **Fenêtre** → onglet *Capture* : source (écran principal, un écran précis, ou une
  fenêtre — bouton ⟳ pour actualiser la liste), cadence 30/60/120 i/s, débit, codec
  H.264/HEVC, son système ; gros bouton *Démarrer / Arrêter* et chronomètre.
- Fichiers dans `donnees\captures\Capture_AAAA-MM-JJ_HH-MM-SS.mp4`, ajoutés seuls à la
  bibliothèque une fois terminés (prêts à devenir des fonds d'écran).
- MP4 **fragmenté** : lisible même si le PC s'éteint pendant l'enregistrement.
- Tout se passe dans la carte graphique (capture Windows Graphics Capture → copie GPU →
  NVENC) ; le préréglage NVENC s'adapte à la définition pour ne jamais perdre d'image.
- Plus de 4096 px de large en H.264 : passage automatique en HEVC.

### Éditeur d'un fond d'écran

Bibliothèque → bouton **✎** d'une carte (ou clic droit → *Modifier…*). Aperçu à gauche
(aux proportions de l'écran principal, à l'image du point de début), réglages à droite :

| Section | Réglages |
|---|---|
| Lecture et boucle | début, fin (ou fin de la vidéo), vitesse × 0,25 à × 3, fondu de boucle (0 à 3 s) |
| Cadrage | Remplir / Adapter (bandes noires) / Étirer, zoom × 1 à × 3, décalage horizontal et vertical |
| Couleurs | luminosité, contraste, saturation, teinte, gamma, niveaux rouge / vert / bleu |
| Son | volume de cette vidéo, couper le son de cette vidéo |
| Effets | flou (px) et sa **forme** : uniforme, radial (net au centre), tilt-shift (bande nette inclinable, effet maquette), zoom (traînée vers un point), mouvement (traînée orientée) — avec centre, taille de la zone nette et angle selon la forme ; vignettage et sa **forme** (ronde, ovale, rectangle), son début, sa douceur et sa couleur |
| Presets | intégrés (Neutre, Cinéma, Vif, Noir et blanc, Rêve, Nuit, Maquette (tilt-shift), Projecteur (radial), Discret sous les icônes) et les vôtres (★), dans `donnees\presets\*.toml` |

- **Fond d'écran actuel** : chaque réglage s'applique **en direct** sur le bureau, sans
  recharger la vidéo ; *Annuler* rétablit l'état d'origine.
- *Enregistrer* garde les réglages avec la vidéo (bibliothèque) ; *Enregistrer et
  appliquer* en fait aussi le fond d'écran. *Appliquer* depuis la bibliothèque reprend
  toujours les réglages enregistrés de la vidéo.
- Un preset ne contient que l'aspect (couleurs, flou, vignettage) : l'appliquer ne touche
  ni à la découpe ni au cadrage.
- Le fondu de boucle fond les dernières secondes dans la première image de la boucle :
  plus de saut visible au retour au début.

### Créer un fond animé

Onglet **Créer**. Une scène est un fichier `.36scene` dans `donnees\scenes\` ; elle s'enregistre toute
seule et rejoint la bibliothèque.

1. **Choisir un point de départ** : une image (bouton, ou dépôt d'un fichier), le paysage d'exemple, un
   monde 3D, ou une image libre. Depuis la bibliothèque : clic droit → *Animer cette image…*.
2. **Laisser faire** : le décor et les personnages sont cherchés (2 à 6 s), les zones trouvées
   apparaissent et s'animent. *Annuler* (Ctrl+Z) revient à l'image nue. À désactiver dans
   *Paramètres → Création*.
3. **Corriger**, onglet *Zones* : peindre, gommer, agrandir, adoucir, ou déplacer les points (yeux, lampes).
   Une zone « pas sûr » n'est jamais animée d'office : bouton *Animer*.
4. **Choisir le cadre**, au-dessus de l'aperçu (voir ci-dessous).
5. **Ajouter des effets** à gauche, régler à droite. ☆ garde un réglage dans *Mes réglages* et dans
   *Réglages rapides…* (clic droit dans la bibliothèque).
6. *Appliquer au bureau*. Ensuite, chaque changement se voit en direct.

| Outil | Usage |
|---|---|
| *Calme / Naturel / Vif* | repose les effets qui vont avec les zones, avec cette force |
| *Ambiances* | une série d'effets d'un clic (orage, hiver, nuit féerique, concert…) |
| Barre du bas | demande écrite : « pluie légère et lucioles vertes », « enlève la brume », « plus calme » |
| *Part commandée* | l'effet suit le volume, les graves, la frappe ou la souris |
| *Scène → Touches* | quatre touches au plus font réagir la scène ; rien n'est enregistré |
| *Assistant IA* | voir ci-dessous |

**Cadre de l'image.** Une image importée garde **sa propre définition** : la scène est composée dans un
cadre de cette taille, quel que soit l'écran.

| Commande | Effet |
|---|---|
| *Cadre* (liste) | image d'origine, écran actuel, définitions courantes, ou *Suivre chaque écran* (l'image remplit toujours l'écran, comme avant la 1.1.1) |
| Deux nombres à côté | toute autre définition, de 64 à 16 384 points |
| *Cadrer* | déplacer et redimensionner l'image dans le cadre : glisser ; coins ou molette pour la taille ; elle se colle aux bords et au milieu |
| *Remplir*, *Image entière*, *Taille réelle*, *Centrer* | placements tout faits |
| *Voir sur l'écran* | montre le résultat sur un écran de la forme du tien |
| *Scène → Sur un écran d'une autre forme* | montrer tout le cadre (d'origine) ou remplir l'écran en coupant ses bords |
| *Scène → Autour de l'image* | l'image elle-même, floue et assombrie, ou une couleur |

Les scènes faites avant la 1.1.1 suivent chaque écran ; choisir *Image d'origine* leur rend leur taille.

**Images libres.** Coupée d'origine : *Activer la recherche*, puis des mots en français ou en anglais.
Cinq sources : Wikimedia Commons, WordPress Photos, Art Institute of Chicago, Cleveland Museum of Art,
The Met. L'auteur, la licence et la page d'origine restent dans la scène (*Scène → Origine de l'image*).
Respecter la licence si l'on partage le résultat : « CC BY » demande de citer l'auteur.

**Assistant IA.** Écrire la demande dans la barre du bas, puis :
- *Demander* : une IA de ce PC (Ollama ou LM Studio, adresse dans *Paramètres → Création*) ;
- ou *Copier la demande*, la coller dans ChatGPT, Gemini ou Claude, et recoller la réponse.

L'IA reçoit la liste des effets et le nom des zones, jamais l'image. Case *Autoriser un effet écrit par
l'IA* : elle peut alors écrire un effet, contrôlé puis essayé à l'écart avant de s'afficher.

**Modèles de détection** : [docs/MODELES.md](docs/MODELES.md). **Tous les effets** :
[docs/CONNECTEURS.md](docs/CONNECTEURS.md).

### Pause intelligente et profils

Le fond ne sert à rien quand il est caché : il se met alors **en pause**, écran par
écran. Plus de décodage ni de rendu sur cet écran, et le son s'arrête si l'écran de la
vidéo sonore est en pause. **La dernière image reste affichée** : le fond ne disparaît
jamais, et il reprend exactement là où il en était, sans saut. L'appli regarde :
- les fenêtres **en plein écran** (jeu, vidéo, présentation), y compris les jeux en plein
  écran exclusif signalés par Windows ;
- les fenêtres **agrandies** (le fond n'est plus visible) ;
- les fenêtres **ordinaires qui, ensemble, cachent tout** : deux fenêtres côte à côte, une
  grande fenêtre étirée… (moins de 0,5 % du bureau encore visible) ;
- la **session verrouillée** (Win+L) ;
- l'**alimentation** (sur batterie, pour un PC portable).

Les surimpressions transparentes (NVIDIA, Discord…), les fenêtres d'outils et les fenêtres
d'un autre bureau virtuel sont ignorées.

La vérification a lieu toutes les 0,5 s, toutes les 0,1 s quand des fenêtres cachent le
fond, et aussitôt qu'une fenêtre passe devant, est déplacée ou réduite. Mesuré : le fond
repart **2 à 111 ms** après le déplacement de la fenêtre.

**Paramètres → Performances et pause intelligente** : trois profils, ou chaque règle à la
main (le profil devient alors *Personnalisé*) :

| Profil | Plein écran | Caché par des fenêtres | Verrouillage | Batterie | Cadence |
|---|---|---|---|---|---|
| Qualité | pause de l'écran | — | pause | — | réglage général |
| **Équilibré** (défaut) | pause de l'écran | pause de l'écran | pause | pause | réglage général |
| Économie | pause de **tous** les écrans | pause de l'écran | pause | pause | 30 i/s max |

Un décodeur partagé par plusieurs écrans ne s'arrête que si **tous** ses écrans sont en
pause.

**Caché par des fenêtres** : décodeurs et textures restent prêts, aussi longtemps que
nécessaire. La reprise est immédiate, mais la mémoire n'est pas rendue.

**Veille profonde** : pendant un jeu, une session verrouillée, une pause manuelle ou sur
batterie, si **tous** les écrans restent en pause plus longtemps que le délai choisi (30 s
en Équilibré, 10 s en Économie, 5 min en Qualité, ou jamais), l'appli libère ses décodeurs
et leurs textures : mémoire graphique **220 → 121 Mo** avec une vidéo 1080p sur un écran
3440×1440 (mesuré ; davantage en 4K). Les fenêtres du fond et la dernière image restent en
place : au retour, le bureau est déjà complet et l'animation repart à la même image en
0,5 à 0,8 s.

**Accueil → fiches des écrans** : cadence réelle (« ▶ 55 i/s ») ou raison de la pause
(« ⏸ en pause : plein écran ») et temps passé en pause. **Statistiques** : CPU et mémoire
de l'appli, décodeurs actifs, cadence maximale effective et durée de fonctionnement. Ces
statistiques sont écrites dans `donnees\etat.toml` toutes les 2 s, **seulement quand la
fenêtre est ouverte**.

### Export, packs, moments forts, sauvegarde

Clic droit sur une carte de la bibliothèque :
- **Exporter en vidéo…** : le fond **tel qu'il est affiché** (découpe, vitesse, cadrage,
  couleurs, flou, vignettage, fondu de boucle) en **MP4** (H.264 NVENC + AAC) ou **WebM**
  (VP9 + Opus), à la définition de la source, d'un écran ou d'une définition usuelle. Le
  son est gardé à vitesse × 1. Fichiers proposés dans `donnees\exports`. Mesuré : 3 s de
  1080p60 avec effets exportées en 7 s (MP4).
- **Exporter en pack .36wp…** : le média + ses réglages + son titre et ses tags dans un
  seul fichier, à partager. Un `.36wp` s'importe comme une vidéo (bouton *Importer* ou
  glisser-déposer) : le média est copié dans `donnees\packs`, ses réglages et tags
  reviennent avec lui.
- **Moments forts…** (vidéos) : l'appli repère les passages où le son s'emballe (tirs,
  explosions, cris) et où l'image change brusquement, et propose jusqu'à 6 extraits de
  10 s, classés par intensité. *Boucler dessus* ouvre l'éditeur avec cette boucle ;
  *Exporter l'extrait* ouvre l'export sur cette plage. Analyse rapide (son à 16 kHz,
  images clés seulement) : 1 min 30 de capture 3440×1440 en 5,6 s.

Les tâches longues tournent en arrière-plan : barre d'avancement et bouton *Annuler* en bas
de la fenêtre, puis *Afficher* pour ouvrir le dossier du fichier produit.

**Paramètres → Sauvegarde de la configuration** : *Sauvegarder…* crée une archive `.zip`
(configuration, bibliothèque avec titres, tags, favoris et réglages, presets, vignettes —
pas les vidéos) ; *Restaurer…* affiche son contenu, demande confirmation, **sauvegarde
d'abord l'état actuel** dans `donnees\sauvegardes\avant-restauration_….zip`, puis
restaure. Une sauvegarde d'une version plus ancienne se restaure telle quelle (les
réglages manquants prennent leur valeur par défaut, la bibliothèque applique ses
migrations) ; une sauvegarde d'une version plus récente est refusée.

### Compléments (étape 11)

- **Enregistrement — son** (onglet *Capture*) : choix de la **sortie enregistrée**
  (casque, haut-parleurs, HDMI… ou celle par défaut) et **micro** en plus, avec son
  périphérique et son volume (0 à 200 %). Les deux sont mixés dans la même piste ; un
  micro absent n'empêche pas l'enregistrement.
- **Encodage sans carte NVIDIA** : l'appli essaie NVENC (NVIDIA), puis AMF (AMD), puis
  OpenH264 (processeur, toute machine, H.264). `WP_ENCODEUR=nvenc|amf|logiciel` force
  un choix (tests). Mesuré en OpenH264 : 3440×1440, 0 image perdue.
- **Courbes RVB** (éditeur → *Couleurs*) : une courbe générale et une par composante,
  5 points à faire glisser ; appliquées après le gamma, identiques dans l'aperçu et sur
  le bureau (table de 256 valeurs).
- **Aperçu animé** (éditeur → *▶ Lecture*) : la boucle tourne dans l'aperçu avec tous les
  réglages, aux proportions de l'écran, avant d'appliquer.
- **Séquences d'images** (bibliothèque → *+ Séquence d'images…*, ou glisser un dossier) :
  les images d'un dossier (`rendu_1.png`, `rendu_2.png`… ordre naturel) deviennent une
  vidéo MP4 à 30 i/s dans `donnees\imports`, ajoutée à la bibliothèque.
- **Désynchroniser** (Accueil) : le fond commun est lu avec un décalage régulier sur
  chaque écran (un décodeur par écran) au lieu de la même image partout. Sans effet en
  panorama.
- **Icône** : *Bibliothèque…* et *Paramètres…* ouvrent la fenêtre sur l'onglet voulu ;
  **Pause (figer le fond)** fige tous les écrans (veille profonde ensuite, comme une
  pause automatique).
- **Statistiques** (Accueil) : utilisation de la carte graphique par l'appli (moteur le
  plus chargé, comme le Gestionnaire des tâches) et sa mémoire graphique.
- **Rognage** (éditeur → *Cadrage* → *Rognage*) : gauche, haut, droite, bas (0 à 45 %
  chacun), pour retirer des bandes noires, une interface de jeu ou un bord. Appliqué avant
  le cadrage (remplir, adapter, zoom), en direct sur le bureau, dans l'aperçu et à
  l'export.
- **Bande sonore** (bibliothèque) : une note ♪ dans le coin de la vignette signale les
  médias qui ont une piste audio (vérifiée une fois, en arrière-plan, pour les médias déjà
  importés).
- **Infos…** (clic droit sur un média) : nom, dossier, chemin complet, taille, type,
  dates de création et de modification ; conteneur, durée, débit, pistes vidéo (codec,
  définition, format, cadence, débit) et audio (codec, fréquence, canaux, débit) ; date
  d'ajout, favori, tags. Boutons *Copier le chemin* et *Afficher dans l'explorateur*.

### Capture HDR (étape 12)

Quand l'écran capturé est en mode **HDR** dans Windows (*Paramètres → Système → Écran →
Utiliser le HDR*), l'enregistrement et le replay passent automatiquement en **HDR10** :
HEVC **Main10** (10 bits), primaires **BT.2020**, courbe **PQ** (SMPTE ST 2084), avec les
métadonnées que lisent les lecteurs (VLC, lecteur Windows, YouTube…).

- Onglet *Capture* : case *HDR quand l'écran est en HDR* (cochée par défaut) et état de
  l'écran choisi (« ☀ écran en HDR (1499 nits) » / « écran en SDR »).
- Chaîne entièrement GPU : WGC livre l'image en scRGB 16 bits flottants ; deux passes de
  pixel shader (`wp-ffi/src/hdr.rs`) écrivent directement les plans Y et UV d'une texture
  P010 (BT.709 → BT.2020, PQ, YUV 4:2:0 10 bits, plage limitée) ; NVENC encode. Mesuré
  sur l'ultrawide (3440×1440, 1 499 nits) : **0 image perdue**.
- Le HDR exige un encodeur matériel HEVC (NVENC ou AMF) : pas de secours logiciel en HDR.
- **Lecture** : une vidéo HDR10 en fond d'écran, en vignette, dans l'aperçu ou à l'export
  est ramenée en SDR (PQ → nits, BT.2020 → BT.709, blanc à 203 nits, hautes lumières
  compressées en douceur), même calcul sur le GPU et le CPU. Les vidéos 10 bits passent
  par la RAM (le zéro copie est réservé au NV12 8 bits).

### Son du fond

- **Paramètres → Son du fond** : *Jouer le son des vidéos* (désactivé par défaut), volume
  général, *Baisser le fond quand une autre application joue du son* et le volume pendant
  la baisse (15 % par défaut). Aussi dans le menu de l'icône (*Son du fond*) et le bouton
  🔊/🔇 en bas de la fenêtre. Les curseurs agissent en direct.
- Par vidéo (éditeur) : volume propre et *Couper le son de cette vidéo*.
- Le son suit la boucle (début / fin) et reste calé sur l'image : la vidéo publie sa
  position à chaque image, le son se recale (avec un fondu très court) s'il s'en écarte de
  plus de 45 ms.
- **Ducking** : toutes les 100 ms, l'appli mesure le son des autres applications (jeu,
  navigateur, VLC…). Dès qu'une autre appli joue, le fond baisse en 0,25 s ; il remonte en
  ~1 s, 1,5 s après le dernier son. Les sons système (notifications) ne comptent pas.
- Vitesse ≠ × 1 : son coupé (il serait déformé). Vidéo sans piste audio : rien ne se passe.
- Casque branché ou sortie par défaut changée : le son bascule seul sur la nouvelle sortie.

### Capturer une zone

Onglet *Capture* → *Choisir une zone…* : un voile sombre couvre tous les écrans ; tracez
le rectangle à la souris (ses dimensions s'affichent), Échap ou clic droit pour annuler.
La zone est rognée à l'écran qui en contient la plus grande part.

### Replay et clip instantané (F9)

**Principe** : le replay est une « mémoire tampon » de l'écran. Une fois activé, l'appli
encode en continu l'écran choisi (NVENC) et garde les N dernières secondes **en mémoire**,
sans rien écrire sur le disque. Quand il se passe quelque chose d'intéressant (en jeu, par
exemple), **F9** enregistre ces dernières secondes dans un clip : on capture *après coup*.
**Tant que le replay est désactivé (réglage par défaut), F9 n'a rien à enregistrer** : il
émet seulement un son « refus » et une notification de rappel.

Activer : icône → **Replay actif (F9)**, ou onglet *Capture* → *Replay* → *Garder les
dernières secondes en mémoire* (30 s, 1, 2 ou 5 min). L'appli enregistre alors en continu **en mémoire** ; **F9** (ou le bouton
*Sauvegarder le replay*, ou le menu de l'icône) écrit les dernières secondes dans
`donnees\captures\Clip_AAAA-MM-JJ_HH-MM-SS.mp4`, en une fraction de seconde et sans
réencodage. Un son système et une notification Windows confirment la sauvegarde (en jeu
plein écran, Windows masque souvent les notifications : le son reste).

- Même source et mêmes réglages que l'onglet Capture (écran, fenêtre ou zone).
- Mémoire ≈ débit × durée, affichée sous le réglage (40 Mb/s × 1 min ≈ 310 Mo). Le
  replay est désactivé par défaut : il occupe NVENC et de la mémoire en permanence.
- Le clip commence sur une image clé : il peut durer jusqu'à 2 s de plus que demandé.
- Si la source disparaît (écran débranché, fenêtre fermée), le replay se relance seul
  toutes les 5 s.

### Raccourcis clavier globaux

Actifs partout, même en jeu. Modifiables dans *Paramètres → Raccourcis clavier* (✔/✖
indique si la saisie est valide ; vide = désactivé) :

| Action | Par défaut |
|---|---|
| Clip instantané (sauvegarder le replay) | `F9` |
| Démarrer / arrêter l'enregistrement | `Ctrl+Alt+R` |

Formats acceptés : `F9`, `Ctrl+Alt+R`, `Maj+F10`, `Win+Shift+5`… (français ou anglais).
Un raccourci déjà pris par une autre appli est signalé dans `logs\36wallpapers.log`.

### Notifications

Fin d'enregistrement, clip sauvegardé et erreurs s'affichent en notification Windows, au
nom de 36Wallpapers (déclaré dans `HKCU\Software\Classes\AppUserModelId`, sans droits
admin). Désactivables dans *Paramètres*.

### Options de ligne de commande

| Option | Rôle | Défaut |
|---|---|---|
| `--video chemin` | vidéo pour cette exécution, sans toucher à la configuration | celle de la config |
| `--fps N` | cadence maximale par écran | config (`60`) |
| `--backend dx12\|vulkan` | API graphique | `dx12` |
| `--inactif` | démarre sur le fond Windows | — |
| `--duree N` | quitte après N secondes (tests) | — |
| `--logs niveau` | `error`, `warn`, `info`, `debug`, `trace` | `info` |
| `--ui` | ouvre la fenêtre de bibliothèque au lieu du fond d'écran | — |
| `--ui --en-retrait` | ouvre la fenêtre derrière les autres, sans prendre la main (tests) | — |

### Fichiers

| Emplacement | Contenu |
|---|---|
| `donnees\config.toml` | configuration (vidéo, actif, fps, langue) — modifiable à la main, appli fermée |
| `donnees\config.toml.corrompu` | ancienne config illisible mise de côté (l'appli repart des valeurs par défaut) |
| `donnees\bibliotheque.sqlite` | bibliothèque (vidéos, favoris, tags, métadonnées) |
| `donnees\scenes\*.36scene` | fonds créés (archive : `scene.json`, image, zones, vignette) |
| `modeles\*.onnx` | modèles de détection (fournis avec les paquets) |
| `donnees\vignettes\<id>.png` | vignettes (régénérées si supprimées) |
| `logs\36wallpapers.log.AAAA-MM-JJ` | journaux du fond d'écran ; statistiques de cadence toutes les 30 s |
| `logs\36wallpapers-ui.log.AAAA-MM-JJ` | journaux de la fenêtre |

## Performances mesurées (30/11/2026, RTX 3080, Ryzen 7 5700X)

Pause intelligente (01/12/2026, ultrawide + télé, deux vidéos 3440×1440 ~55 i/s) :

| Situation | CPU de l'appli |
|---|---|
| Rien ne recouvre les écrans | 2,8 % |
| Télé cachée par une fenêtre agrandie (télé en pause) | 0,53 % |
| Télé en plein écran (télé en pause) | 0,10 % |
| Fenêtre fermée : reprise | 2,5 % |

| Scénario | CPU (PC entier) | RAM | Cadence |
|---|---|---|---|
| Dégradé, 2 écrans | 0,5 % | 114 Mo | 60 i/s |
| Vidéo H.264 1080p60, 2 écrans (3440×1440 + 2944×1840) | **1,9 %** | 205 Mo | 60 i/s |
| Vidéo 24 i/s sur 2 écrans dont la télé 4K (3440×1440 + 3840×2160) | 0,65 % | 202 Mo | 24 i/s |
| **Enregistrement 4K60 H.264** de la télé (3840×2160) + son | **0,27 %** | — | 0 image perdue, NVENC ~63 % |
| **Enregistrement 4K60 HEVC** de la télé + son | **0,35 %** | — | 0 image perdue, NVENC ~60 % |
| Replay 30 s actif (3440×1440, 40 Mb/s) + fond animé | — | 322 Mo | 0 image perdue ; **clip écrit en 59 ms** |
| Vidéo 1080p60 sur **3 écrans** (3440×1440 + 2944×1840 + télé 3840×2160), sans effet | 2,9 % | — | 60 i/s partout ; GPU 3D de 36Wallpapers : 3,6 % |
| Même chose avec flou 30 px + vignettage + contraste | 3,3 % | — | GPU 3D : **4,9 %** |
| Boucle 5–8 s, vitesse × 2, fondu 0,5 s | 3,3 % | — | aucun gel au retour au début (deux décodeurs) |
| Vidéo 1080p60 + **son** sur 2 écrans (3440×1440 + télé 4K), 01/12/2026 | 1,94 % → **2,06 %** avec le son | — | son calé : 0 recalage sur 4 tours de boucle 5–8 s ; ducking déclenché par un son à −36 dB |
| Enregistrement 2944×1840 H.264 de la tablette + son | 0,39 % | — | 0 image perdue |

Objectif de l'étape : < 3 % CPU en 1080p60. Le décodage est fait par le GPU (D3D11VA) ;
l'essentiel du CPU restant est la copie des images GPU → RAM → GPU, qui disparaîtra avec
le passage « zéro copie » prévu à l'étape 10.

## Structure

| Crate | Rôle |
|---|---|
| `crates/wp-core` | Sans dépendance Windows/GPU/FFmpeg : configuration, bibliothèque SQLite, textes FR/EN, images NV12, recadrage, effets (CPU), règles de pause, sauvegarde, packs `.36wp`, choix des moments forts. |
| `crates/wp-ffi` | Seul crate autorisé à utiliser `unsafe` librement : écrans (et leur nom EDID), Progman/WorkerW, messages Win32, communication fenêtre ↔ appli, capture, sortie son WASAPI et mesure du son des autres applis, corbeille. |
| `crates/wp-codec` | Décodage FFmpeg en boucle (D3D11VA, repli logiciel), décodage du son, analyse et vignettes, encodage, export MP4/WebM, moments forts ; `unsafe` limité au module `hw`. |
| `crates/wp-capture` | Enregistrement : capture WGC (GPU) + son système WASAPI → NVENC/AAC → MP4, horloge commune ; replay buffer de paquets encodés, zone. |
| `crates/wp-render` | Rendu wgpu (DX12/Vulkan) : conversion YUV → RVB, cadrage, couleurs, flou, vignettage et fondu de boucle sur le GPU. |
| `crates/wp-scene` | Scènes : catalogue des effets, shaders WGSL, zones, demandes écrites, contrôle des réponses d'IA, qualité automatique. Sans Windows ni GPU. |
| `crates/wp-vision` | Détection du décor et des personnages : six modèles ONNX sur le processeur, plus des règles de couleur. |
| `crates/wp-system` | Icône de notification (FR/EN), démarrage automatique, sélecteurs de fichiers. |
| `crates/wp-ui` | Fenêtre egui (processus séparé) : bibliothèque, vignettes, éditeur, capture, paramètres. |
| `crates/app` | Exécutable `36Wallpapers.exe` : sessions par écran, son du fond (synchro, ducking), reconstruction automatique, logs ; `--ui` lance la fenêtre. |

## Développement

| Script | Rôle |
|---|---|
| `installer.bat` / `installer.ps1` | FFmpeg et libclang dans `bin\` (compilation) |
| `installer-outils.ps1` | WiX 3.14.1 dans `bin\wix` (MSI), cargo-deny et cargo-audit dans `bin\outils` |
| `demarrer.bat` | compile en release et lance l'appli |
| `outils\tester-pause.ps1` | essai réel de la pause : fenêtres témoins, plein écran, mémoire, reprise |
| `outils\tester-bureau.ps1` | essai réel de l'ordre du bureau : icônes, fond animé, fond de Windows |
| `outils\tester-relance.ps1` | essai réel du second lancement, sur un bureau invisible (version debug) |
| `cargo run -p wp-vision --example detecter -- modeles sortie image.jpg` | dessine ce que la détection trouve |
| `cargo run -p wp-render --example film -- scene.36scene sortie.jpg 0 1.5 3` | rend une scène à plusieurs instants |
| `cargo run -p wp-system --example images -- "lac de montagne"` | essaie les cinq sources d'images (internet) |
| `verifier.ps1` | format, clippy **sans aucun avertissement**, tests (dont 8 tests par propriétés), `cargo doc` sans avertissement, `cargo audit`, `cargo deny` ; `-Complet` ajoute les tests réels (vidéos de test, NVENC, GPU — affiche deux notifications et met un fichier test à la corbeille) |
| `empaqueter.ps1` | `dist\36Wallpapers-<version>-portable.zip` ; `-Msi` ajoute `dist\36Wallpapers-<version>.msi` |
| `.github/workflows/ci.yml` | la même vérification sur GitHub Actions (Windows), plus le zip portable en artefact |

`deny.toml` fixe les licences acceptées (permissives, MPL), interdit les crates retirés
et les sources inconnues, et fait échouer la vérification en cas de faille connue
(base RustSec).

**Affichage zéro copie** (étape 10) : les images décodées par D3D11VA restent dans la carte
graphique. Le décodeur les copie (GPU → GPU) dans une réserve de 8 textures NV12
partagées ; le rendu wgpu (D3D12) les ouvre par leur handle NT et les affiche
directement. Plus de transfert GPU → RAM → GPU : sur la vidéo de test 1080p60 sur deux
écrans, **CPU 2,41 → 1,53 %**, **GPU 3D 11,8 → 5,8 %**. Si le GPU ou le pilote ne le
permettent pas, ou si une texture ne s'ouvre pas, l'appli repasse seule par la RAM
(journal : « retour à la copie par la RAM »). `--sans-zero-copie` force l'ancien chemin
(comparaisons).

```
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo test --workspace
cargo test --workspace -- --ignored --test-threads 1
```

Les tests réels (dernière ligne) se lancent **un par un** : ensemble, l'export vidéo ralentit ceux qui
mesurent la lecture en temps réel, et ils échouent à tort. Ils enregistrent l'écran et le micro quelques
secondes, puis effacent ces fichiers. L'un d'eux décode `donnees\test\test_1080p60.mp4` en temps réel. Pour (re)générer
cette vidéo de test :

```
bin\ffmpeg\bin\ffmpeg.exe -f lavfi -i "gradients=s=1920x1080:r=60:speed=0.02:n=4,drawgrid=w=160:h=160:t=2:c=white@0.25" -t 20 -c:v h264_nvenc -b:v 12M -pix_fmt yuv420p -colorspace bt709 donnees\test\test_1080p60.mp4
```

## Tests manuels

1. `demarrer.bat`, puis **Win+D** : fond animé sur les deux écrans, icônes visibles
   **par-dessus** et cliquables ; barre des tâches normale.
2. Clic droit → *Choisir une vidéo…* : la vidéo remplace le dégradé en ~1 s, en boucle,
   couleurs naturelles (ni délavées ni saturées), sans déformation sur les deux écrans.
3. Quitter puis relancer : la même vidéo revient (configuration enregistrée).
4. *Revenir au dégradé* : le dégradé revient ; l'entrée est grisée quand aucune vidéo n'est choisie.
5. *Lancer au démarrage de Windows* : apparaît dans Gestionnaire des tâches → Applications
   de démarrage ; décocher l'en retire.
6. Redémarrer Explorer : le fond revient seul en ~2 s.
7. Débrancher/rebrancher la tablette 36Screenlink : le fond s'adapte.
8. Clic gauche sur l'icône : fond Windows d'origine ; nouveau clic : fond animé.
9. Clic droit → *Ouvrir 36Wallpapers* : la fenêtre s'ouvre ; une seconde demande la ramène
   au premier plan au lieu d'en ouvrir une autre.
10. Importer plusieurs vidéos (bouton, puis glisser-déposer) : « Analyse… » puis vignette,
    durée, définition et cadence pour chacune ; un fichier non vidéo est ignoré.
11. *Appliquer* (ou double-clic) : le fond change en ~1 s, la carte affiche « ✔ En fond d'écran ».
12. Favori, tags (clic droit → *Modifier les tags…*), recherche, filtres et tris.
13. Paramètres → langue *English* : fenêtre **et** menu de l'icône passent en anglais.
14. Paramètres → cadence 30 : `logs\36wallpapers.log` affiche ~30 i/s (si la vidéo est ≥ 30 i/s).
16. Onglet *Capture* → *Démarrer* : chronomètre rouge, point rouge sur l'onglet, icône rouge ;
    *Arrêter* : le fichier apparaît dans « Enregistrements récents » puis dans la bibliothèque.
17. Même chose depuis le clic droit sur l'icône.
18. Source *Fenêtre* (un navigateur avec une vidéo) : seule la fenêtre est enregistrée, même
    partiellement recouverte ; le son système est présent et synchrone.
19. Fichier lisible dans le lecteur Windows et VLC ; `logs\36wallpapers.log` indique `perdues=0`.
20. *Choisir une zone…* : voile sur tous les écrans, rectangle et dimensions affichés ; Échap
    annule ; l'enregistrement ne contient que la zone.
21. Replay activé (30 s), attendre 40 s, **F9** (même dans un jeu) : notification « Clip
    sauvegardé », fichier `Clip_…mp4` de ~30-32 s contenant les 30 dernières secondes.
22. **Ctrl+Alt+R** : démarre l'enregistrement (icône rouge) ; de nouveau : l'arrête,
    notification « Enregistrement terminé ».
23. Paramètres → raccourci « Ctrl+Truc » : ✖ rouge, l'ancien raccourci reste actif ;
    « Maj+F10 » : ✔, actif immédiatement.
24. Désactiver le replay : l'entrée *Sauvegarder le replay* de l'icône se grise.
25. ✎ sur le fond actuel : bouger *Contraste*, *Teinte*, *Flou* → l'aperçu **et** le bureau
    changent aussitôt ; *Annuler* rétablit le fond d'origine.
26. *Début* à 5 s, *Fin* à 8 s : l'aperçu montre l'image à 5 s ; sur le bureau, la boucle
    5–8 s tourne sans gel au retour ; *Fondu de boucle* 1 s : plus de saut visible.
27. *Vitesse* × 0,5 puis × 2 : le bureau ralentit / accélère sans à-coup.
28. *Adapter* sur l'ultrawide : bandes noires sur les côtés ; *Zoom* × 2 et décalages : on se
    promène dans l'image sans jamais en sortir.
29. Preset *Cinéma* → *Appliquer le preset* ; nom « Test » → *Enregistrer comme preset* : il
    apparaît avec ★ ; *Supprimer ce preset* le retire.
30. *Enregistrer*, fermer, rouvrir ✎ : les réglages sont conservés ; *Appliquer* une autre
    vidéo puis revenir : ses propres réglages reviennent.
31. Éditeur → *Flou* 15 px → forme *Tilt-shift* : une bande nette au milieu, flou en haut et en
    bas ; bouger *Centre vertical*, *Zone nette*, *Angle*. Essayer *Radial*, *Zoom* (traînée
    vers le centre) et *Mouvement*. *Vignettage* → *Ovale*, *Rectangle*, couleur blanche.
32. Retirer une capture (clic droit → *Retirer de la bibliothèque*) : la case *Mettre aussi
    le fichier à la corbeille* est cochée ; *Retirer* : la carte disparaît **et ne revient
    pas** après quelques secondes ; le fichier est dans la corbeille.
33. En bas → **🖵 Écrans** → décocher la télé : elle reprend le fond Windows, l'ultrawide
    garde la vidéo ; *Tous les écrans* : retour partout. Débrancher puis rebrancher un écran
    choisi : il retrouve son fond.
34. Paramètres → *Jouer le son des vidéos* (ou 🔊 en bas, ou l'icône → *Son du fond*) sur une
    vidéo avec du son : le son suit l'image et la boucle ; *Volume général* agit en direct.
35. Lancer une musique (navigateur, VLC) : le fond baisse aussitôt, puis remonte ~1,5 s
    après l'arrêt de la musique.
36. Éditeur → *Couper le son de cette vidéo* ou *Vitesse* × 2 : silence ; retour × 1 : le son
    revient, calé.
37. Bibliothèque → volet *GIF* / *Images* : seuls ces médias restent ; importer un PNG et un
    GIF par glisser-déposer : vignette, format et définition s'affichent.
38. *Format* 21:9 + *Définition* 3440×1440 : seules tes captures de l'ultrawide restent ;
    *Adapté à l'écran* → télé : seules les 16:9 restent ; *Effacer les filtres*.
39. Clic droit sur une vidéo → *Appliquer sur* → la télé : seule la télé change ;
    l'Accueil montre un bord orange sur la télé. Une image sur l'autre écran : 2 fonds
    différents en même temps.
40. Accueil → *Revenir au fond commun* sur la télé ; *Ne plus utiliser cet écran* : fond
    Windows sur cet écran ; *Choisir dans la bibliothèque…* puis *Appliquer* : le fond
    ne va que sur cet écran.
41. Accueil → *Panorama* coché avec le même fond sur les deux écrans : l'image se continue
    d'un écran à l'autre.
42. F9 avec le replay désactivé : son « refus » + rappel. Icône → *Replay actif (F9)*, puis
    F9 : son « succès », clip dans la bibliothèque.

43. Paramètres → *Performances* : choisir *Économie* : la cadence maximale passe à 30 i/s
    (Accueil → Statistiques) ; décocher une règle : le profil devient *Personnalisé*.
44. Lancer un jeu ou une vidéo YouTube en plein écran sur un écran : l'Accueil affiche
    « ⏸ en pause : plein écran » pour cet écran, l'autre continue (en Économie : les deux
    en pause). Quitter le plein écran : la vidéo reprend là où elle était.
45. Agrandir une fenêtre sur un écran (profil Équilibré) : cet écran se met en pause ;
    la restaurer : il repart.
46. Win+L puis se reconnecter : le journal montre « fond en pause … Locked » puis
    « fond relancé ».

47. Agrandir une fenêtre sur chaque écran, attendre une minute, puis la déplacer : le fond
    est toujours là et repart aussitôt. Même chose avec deux fenêtres côte à côte.
    Paramètres → *libérer la mémoire après* 10 s, puis icône → *Pause* : après 10 s, le
    journal indique « veille profonde » (la mémoire GPU baisse) mais l'image reste
    affichée ; relancer : la vidéo reprend au même endroit.
    Essai automatique : `outils\tester-pause.ps1` (environ 1 min).
48. Clic droit sur une vidéo → *Exporter en vidéo…* → MP4, *Exporter…* : la barre
    d'avancement apparaît en bas ; à la fin, *Afficher* ouvre le dossier. Le fichier
    reproduit les réglages de l'éditeur.
49. Même chose en WebM 1280×720 ; *Annuler* pendant l'export : aucun fichier laissé.
50. *Exporter en pack .36wp…*, puis glisser le `.36wp` sur la fenêtre : une nouvelle carte
    apparaît avec les mêmes tags et réglages.
51. Clic droit sur une capture de jeu → *Moments forts…* : la liste des extraits apparaît ;
    *Boucler dessus* ouvre l'éditeur avec cette boucle.
52. Paramètres → *Sauvegarder…* puis *Restaurer…* la même archive : confirmation, puis
    « Configuration restaurée » ; `donnees\sauvegardes` contient la sauvegarde
    automatique d'avant restauration.

53. Bibliothèque → volet *Clips et captures* : tes enregistrements et clips F9, et eux
    seuls ; ils ne sont plus dans *Vidéos*.
54. `demarrer.bat`, puis vérifier dans le journal : « premier format d'image
    materiel=true zero_copie=true ». Gestionnaire des tâches : CPU de 36Wallpapers plus
    bas qu'avec `36Wallpapers.exe --sans-zero-copie`. Image identique (couleurs, netteté).
55. `verifier.ps1` : tout est vert.
56. `empaqueter.ps1 -Msi`, puis installer le `.msi` : raccourci *36Wallpapers* dans le
    menu Démarrer, l'appli démarre ; données dans `%LOCALAPPDATA%\36Wallpapers`.
    Désinstaller : le programme disparaît, les données restent.
57. Dézipper `36Wallpapers-<version>-portable.zip` ailleurs et lancer l'exe : tout est
    créé dans ce dossier (`donnees\`, `logs\`).

58. *Capture* → choisir le casque comme sortie, cocher *Micro*, enregistrer 5 s en
    parlant : le fichier contient le son du jeu **et** la voix.
59. Éditeur → *Couleurs* → *Courbes RVB* : tirer le point du milieu de la courbe
    générale vers le haut : l'aperçu et le bureau s'éclaircissent ; *Rouge* vers le bas :
    teinte froide ; *Réinitialiser*.
60. Éditeur → *▶ Lecture* : la boucle tourne dans l'aperçu ; changer *Vitesse* ou *Début* :
    l'aperçu suit.
61. Bibliothèque → *+ Séquence d'images…* → un dossier d'images numérotées : barre
    d'avancement, puis une nouvelle vidéo dans *Vidéos*.
62. Accueil → *Désynchroniser* (même fond sur les deux écrans) : les deux écrans ne montrent
    plus la même image au même instant.
63. Icône → *Pause (figer le fond)* : les deux écrans se figent ; décocher : ils repartent.
    *Paramètres…* : la fenêtre s'ouvre sur les Paramètres.
64. Accueil → *Statistiques* : ligne GPU (pourcentage et mémoire).

65. Éditeur → *Rognage* : *Gauche* 20 % → la partie gauche de la vidéo disparaît de
    l'aperçu et du bureau, le reste remplit l'écran ; *Réinitialiser*.
66. Bibliothèque : les médias avec du son ont une ♪ dans le coin de la vignette ; une image
    ou un GIF n'en a pas.
67. Clic droit → *Infos…* : les informations du fichier ; *Copier le chemin* puis coller
    dans le Bloc-notes.

68. HDR activé sur l'ultrawide : *Capture* indique « ☀ écran en HDR » ; enregistrer 5 s :
    le fichier est en HEVC 10 bits ; le lire dans le lecteur Windows sur l'écran HDR :
    hautes lumières éclatantes, couleurs justes.
69. Mettre cette capture en fond (de la télé SDR par exemple) : couleurs naturelles, pas
    d'aspect gris délavé ; vignette et aperçu de l'éditeur aussi.
70. Désactiver le HDR de Windows : *Capture* indique « écran en SDR » et l'enregistrement
    revient en H.264 8 bits.
71. Après une longue session de jeu (fond en veille profonde), revenir au bureau : le fond
    repart, et la fenêtre répond. Si un thread est resté bloqué dans le pilote, le journal
    l'indique (« thread … bloqué : abandonné ») au lieu de geler l'appli.

72. *Créer* → *Paysage d'exemple* : aperçu animé en moins de 3 s ; *Naturel* pose les effets.
73. *Créer* → une photo de paysage : ciel et eau trouvés et animés ; Ctrl+Z rend l'image nue.
74. *Zones* → *Peindre* : le trait suit la souris ; clic droit gomme ; molette change la taille.
75. *Appliquer au bureau*, puis bouger un curseur : le bureau suit.
76. Musique + ambiance *Concert* : la scène bat en mesure. Souris sur le bureau : regard et parallaxe.
77. *Paramètres → Création* : dossier des modèles, liste et licences.
78. *Créer* → une image en hauteur : l'aperçu a la forme de l'image, *Cadre* affiche *Image d'origine* ;
    *Voir sur l'écran* : image entière au milieu, côtés flous.
79. *Cadre* → *1920×1080* : *Cadrer* s'allume ; glisser l'image, tirer un coin, tourner la molette ;
    Ctrl+Z annule un geste à la fois.
80. Bibliothèque : *Appliquer*, *Modifier* et l'étoile d'une carte répondent au premier clic ; double-clic
    sur la vignette : appliquer ; clic droit n'importe où sur la carte : menu.
81. Changer le fond d'écran de Windows pendant que l'animation tourne : elle repasse devant en moins
    d'une seconde (journal : « ordre rétabli »).
82. Avec le bureau de RustyFiles : Accueil → *Laisser voir le fond animé* ; l'animation apparaît derrière
    ses icônes.
83. L'appli tourne, fenêtre fermée : la relancer depuis le menu Démarrer ouvre sa fenêtre. Recommencer
    fenêtre réduite, puis cachée par une autre : elle revient devant, sans s'ouvrir deux fois.

## Pièges rencontrés

- **Ajouter une ligne à un fichier TOML** : la première ligne commençant par `[` n'est pas toujours une
  section, ce peut être une liste dans une liste. Un réglage simple s'ajoute donc en tête de fichier, et
  on vérifie que le reste n'a pas changé avant d'écrire.
- **Images JPEG « Illisible » (jusqu'à la 1.1.0)** : FFmpeg lit un JPEG comme une vidéo de 0,04 s. Chercher
  l'image à 10 % de sa durée tombait après la fin. Sous une demi-seconde, on prend la première image.
- **Boutons d'une carte sans effet (jusqu'à la 1.1.0)** : `frame.show(…).response.interact(Sense::click())`
  enregistre la carte **après** ses boutons, donc au-dessus : egui donne le clic au dernier inscrit. Il
  faut `scope_builder(UiBuilder::new().sense(…))`, inscrit avant son contenu. Un essai clique partout sur
  une carte (`every_button_of_a_card_answers`).
- **Fond de Windows repassé devant (jusqu'à la 1.1.0)** : quand on change de fond Windows, Explorer recrée
  sa `WorkerW` et la pose devant nos surfaces. L'ordre est contrôlé à chaque ronde (0,5 s) et corrigé en
  déplaçant **nos** fenêtres, jamais celle d'Explorer.
- **RustyFiles** couvre tout le bureau avec sa propre fenêtre (fond et icônes). Passer au-dessus cacherait
  ses icônes ; la bonne voie est son option « Live wallpaper apps », qui guette une fenêtre visible sous
  Progman. Il ne l'active seul que pour Wallpaper Engine et Lively.

- **Réseaux de personnages dessinés sur des photos** : celui des cheveux et vêtements ne connaît que les
  dessins ; sur une photo ou un tableau, il colorie n'importe quoi. Pour ces images, on part de la
  silhouette et des couleurs (mèches, habit, peau). Les aplats du visage disent si c'est un dessin.
- **Flamme de bougie = blanc pur**, pas orange : une règle « couleur chaude » ne la voit pas. On cherche
  une goutte blanche, en pointe, entourée d'une lueur chaude.
- **Escaliers au bord des cheveux** : un mouvement qui s'arrête net au bord de la zone découpe l'image.
  `zone_soft` fond le bord avant de déplacer.
- **Paupières noires** : la peau au-dessus d'un œil dessiné, ce sont ses cils. Trop sombre, la teinte de
  la joue la remplace.
- **`tract` et les formes ambiguës** : ces modèles déclarent des tailles de sortie contradictoires ;
  `with_ignore_output_shapes(true).with_ignore_value_info(true)` règle le problème.
- **The Met a retiré `v1/search`** (octobre 2026) : `v1.1/search`, avec `offset` et `limit`. Chicago refuse
  les programmes sans l'en-tête `AIC-User-Agent`, qu'il documente.
- **`ui.vertical` dans `horizontal_wrapped`** ne passe jamais à la ligne : il faut annoncer la taille avec
  `allocate_ui_with_layout`.
- **Clics simulés deux fois au même endroit** : winit ignore une position identique. Déplacer le second.

- **Fond remplacé par le papier peint de Windows (jusqu'à la 1.0.1)** : après 30 s derrière
  une fenêtre agrandie (ou en pause manuelle), la veille profonde détruisait toute la
  session, **fenêtres comprises**. En écartant la fenêtre, on voyait le fond Windows fixe
  le temps de tout reconstruire (jusqu'à ~1,5 s). Les fenêtres sont maintenant gardées :
  une surface DXGI continue d'afficher sa dernière image sans aucun rendu.
- **wgpu ne rend pas la mémoire tout de suite** : lâcher une texture ne suffit pas, elle
  n'est détruite qu'au prochain envoi ou `poll`. En pause, plus rien n'est envoyé : il
  faut appeler `device.poll` soi-même.
- **`EVENT_OBJECT_LOCATIONCHANGE`** semble idéal pour suivre les fenêtres, mais il est émis
  à chaque mouvement de la souris. On suit des événements plus rares (premier plan,
  déplacement, réduction, bureau virtuel) complétés par un contrôle toutes les 0,1 s.

- **Gel après une session de jeu (1.0.0)** : à l'entrée en veille profonde, l'arrêt de
  la session attendait sans limite la fin de ses threads. Un thread resté bloqué dans un
  appel natif (pilote graphique, décodage matériel, son) gelait le thread principal : fond
  figé, fenêtre sans réponse, seul un arrêt forcé débloquait. Depuis la 1.0.1, chaque
  thread a 3 s pour s'arrêter (`wp_core::threads::join_within`) ; au-delà il est abandonné,
  sa fenêtre est cachée et le contexte GPU est recréé pour la session suivante.

- **HDR sans conversion = image grise** : une vidéo PQ affichée comme du SDR paraît terne
  et délavée. Chaque affichage (fond, vignette, aperçu, export) applique donc la
  conversion `pq_to_sdr`.
- **Plans d'une texture P010** : on peut dessiner directement dans le plan Y
  (`R16_UNORM`) et le plan UV (`R16G16_UNORM`) d'une texture P010 via des vues de rendu ;
  les codes 10 bits vont dans les bits de poids fort (× 64 / 65 535).
- **scRGB** : 1,0 = 80 nits, valeurs négatives possibles hors gamut BT.709 ; elles sont
  ramenées à 0 après passage en BT.2020.

- **Rognage et mode « adapter »** : après rognage, les coordonnées restent celles de la
  vidéo entière ; le shader doit donc noircir hors de la zone gardée (et non hors de
  [0, 1]), sinon les bords rognés réapparaissent dans les bandes.

- **Mélange son système + micro** : Windows n'envoie rien quand rien ne joue, et les deux
  périphériques peuvent avoir des débits et des canaux différents. Chaque source est
  ramenée au format de sortie (canaux, rééchantillonnage linéaire), ses silences sont
  comblés d'après l'horloge, puis les deux files sont additionnées image par image.
- **OpenH264 et HEVC** : la version LGPL de FFmpeg n'a pas d'encodeur HEVC logiciel ; le
  secours logiciel enregistre donc en H.264 même si HEVC est choisi.
- **`cargo deny` et dépendances internes** : les crates du workspace (chemins locaux sans
  version) étaient vues comme des « jokers » ; `allow-wildcard-paths` les autorise.

- **Zéro copie et versions de `windows`** : wgpu-hal utilise `windows` 0.58, le projet la
  0.61. Les types natifs ne se mélangent pas : l'import D3D12 (`wp-render/src/shared.rs`)
  emploie donc la 0.58, déclarée sous le nom `windows058` (déjà compilée pour wgpu).
- **Textures du décodeur non partageables** : FFmpeg alloue ses surfaces sans drapeau de
  partage ; on copie chaque image (GPU → GPU, la partie visible seulement, en tailles
  paires) dans une réserve de textures `SHARED_NTHANDLE`, puis on attend la fin de la
  copie avant de publier l'image.
- **PowerShell 5 et cargo** : `cargo` écrit sa progression sur stderr, ce que
  `$ErrorActionPreference = 'Stop'` transforme en erreur fatale ; les scripts relâchent
  cette règle le temps des commandes natives.
- **Données d'une appli installée** : dans `Program Files` ou `Programs`, on ne range pas
  les données à côté de l'exe. Sans `LISEZ-MOI.md` à côté de l'exe (le MSI le range dans
  `docs\`), elles vont dans `%LOCALAPPDATA%\36Wallpapers`.

- **Origine du temps d'une vidéo** : le lecteur prenait la première image décodée comme
  instant 0. Démarrer directement au milieu (reprise après veille, ou boucle découpée dès
  le lancement) décalait toute la chronologie. L'origine est maintenant le début du flux.
- **La pause ne libère pas la mémoire** : décodeurs, textures et surfaces restent prêts
  (c'est voulu, pour une reprise instantanée). Seule la veille profonde en rend une partie.
- **Paramètres plus hauts que la fenêtre** : l'onglet défile désormais.
- **`cat >> /dev/null` dans un script** attend l'entrée standard : une commande de test
  est restée bloquée 5 minutes.

- **Surimpressions plein écran** (NVIDIA, Discord, Steam) : ce sont des fenêtres
  transparentes qui couvrent tout l'écran sans rien cacher. Les fenêtres
  `WS_EX_TRANSPARENT`, `WS_EX_TOOLWINDOW` ou `WS_EX_NOACTIVATE` sont ignorées, ainsi que
  les fenêtres en couches qui ne sont pas au premier plan.
- **Reprise après une pause sans saut** : l'horloge de présentation recule de la durée de
  la pause. Sans cela, le décodeur « rattrapait » le retard en sautant des images.

- **« F9 ne fait rien »** : le replay était désactivé (réglage par défaut) ; F9 n'envoyait
  qu'une notification, souvent masquée par Windows en jeu plein écran. D'où le son
  système, l'explication dans l'onglet Capture et la case *Replay actif (F9)* de l'icône.
- **Image fixe décodée 25 fois par seconde** : FFmpeg présente un PNG comme une vidéo
  d'une image à 25 i/s ; en boucle, l'image était redécodée sans fin. Une passe d'une
  seule image est maintenant publiée une fois, et le rendu ne la redessine que si un
  réglage change.
- **Décodage matériel tenté sur des GIF/PNG** : réservé désormais aux codecs vidéo
  (H.264, HEVC, VP9, AV1, MPEG-2, VC-1).
- **Glyphes absents de la police** (✎, 🗂, 🔇 affichés comme des carrés) : remplacés par du
  texte ou des icônes présentes (📁, ♪).
- **PowerShell 5 lit les `.ps1` sans BOM en ANSI** : un titre de fenêtre avec « · » n'était
  plus trouvé ; chercher la fenêtre par processus plutôt que par titre.

- **Capture retirée de la bibliothèque qui revenait** : l'onglet *Capture* importe
  automatiquement les fichiers du dossier des captures, et ré-importait donc aussitôt une
  capture retirée. Les chemins retirés sont désormais mémorisés (table `removed`).
- **Numéros d'écran instables** : `\\.\DISPLAY49` hier, `DISPLAY52` demain (36Screenlink).
  Le choix des écrans utilise la clé « modèle:définition » (EDID), stable.
- **Son et image** : deux horloges (carte son, QPC) dérivent lentement ; plutôt que de
  rééchantillonner, le son se recale sur la position publiée par la vidéo quand l'écart
  dépasse 45 ms. Les boucles sont gérées des deux côtés (écart mesuré « modulo la boucle »,
  sinon chaque retour au début déclenchait un recalage).
- **Ducking muet** : un son de test à −48 dB (crête 0,004) passait sous le seuil (0,005) ;
  un vrai son d'appli le dépasse largement.

- **Windows 11 24H2+ / build 26300** : les icônes (`SHELLDLL_DefView`) et la `WorkerW`
  restent *enfants* de `Progman`. Il faut s'insérer dans Progman, sous les icônes, avec
  `WS_EX_LAYERED`. L'ancienne méthode (enfant d'une WorkerW de premier niveau) reste gérée.
- **`CreateWindowExW` renvoie NULL avec le code « opération réussie »** : sans manifeste
  déclarant Windows 8+ (`supportedOS`), Windows refuse les fenêtres enfants `WS_EX_LAYERED`.
  Le manifeste est intégré par `crates/app/build.rs`.
- **Plusieurs écrans** : placer la WorkerW « juste sous » chaque nouvelle surface la remontait
  au-dessus des surfaces précédentes, qui devenaient invisibles. On l'envoie tout en bas
  (`HWND_BOTTOM`).
- **DPI** : la tablette se déclare en 1472×920 pour une appli non « DPI-aware », mais fait
  réellement 2944×1840. Le manifeste active le DPI par écran v2 pour avoir les vrais pixels.
- **Ctrl+C n'agit que dans la console qui a lancé l'appli**, pas sur le bureau : d'où
  l'icône de notification. En release, l'exe n'a plus de console (`windows_subsystem`) ;
  les builds debug la gardent pour lire les logs.
- **`cargo build --release` → « Accès refusé (os error 5) »** : l'exe tourne encore et est
  verrouillé. Quitter via l'icône avant de recompiler.
- **Les `ffmpeg.exe` déjà présents sur le PC ne servent à rien ici** : ce sont des builds
  statiques sans DLL ni en-têtes. Il faut la variante *shared*. FFmpeg 7.1 n'étant plus
  publié par BtbN, on utilise la 9.1 (alignée sur `ffmpeg-next` 9.1).
- **libclang** : la roue PyPI range la DLL dans `libclang-18.1.1.data/platlib/clang/native/`,
  pas à la racine de l'archive.
- **DLL FFmpeg** : liées au chargement, elles doivent être à côté de l'exe. `crates/wp-codec/build.rs`
  les copie dans `target\<profil>` (et `deps\` pour les tests).
- **Couleurs délavées** si on écrit une vidéo (déjà en gamma) dans une surface sRGB : le
  rendu vidéo choisit une surface non sRGB, et linéarise dans le shader sinon.
- **Colorimétrie perdue au transfert GPU → RAM** (`av_hwframe_transfer_data` ne copie pas
  `color_space`/`color_range`) : elle est lue sur l'image décodée avant le transfert.
- **Fenêtre dans un processus séparé** : winit (sous eframe) n'accepte qu'une seule boucle
  d'événements par processus, impossible à recréer après fermeture, et elle voudrait
  posséder le thread principal déjà occupé par le fond d'écran. Lancer `--ui` à part
  résout les deux et libère la mémoire à la fermeture.
- **Cartes de la grille étalées en largeur** : un `Frame` dans une rangée `horizontal`
  hérite de sa disposition ; il faut un `ui.vertical` explicite à l'intérieur.
- **Caractères japonais en « □ »** : les polices d'egui ne couvrent pas le CJK. La fenêtre
  charge en secours Yu Gothic, Microsoft YaHei et Malgun Gothic depuis `C:\Windows\Fonts`.
- **egui prémultiplie l'alpha** au chargement des images (`from_rgba_unmultiplied`) : sans
  incidence pour les vignettes (opaques), mais à savoir pour les tests.
- **NVENC saturé en 4K60 avec le préréglage « p5 »** (75 % déjà en 2944×1840) : le
  préréglage est choisi selon le débit de pixels (p5 ≤ 150 Mpx/s, p4 ≤ 300, p2 au-delà).
- **Images perdues alors que l'encodeur suivait** : un plafond de cadence « intervalle
  minimal entre deux images » rejetait les images arrivées un peu en avance (gigue normale
  de 15 à 18 ms à 60 Hz). Remplacé par un régulateur à échéances (`FramePacer`).
- **Son désynchronisé après un silence** : WASAPI loopback ne fournit **aucun**
  échantillon quand rien ne joue ; le thread audio comble ces trous d'après l'horloge QPC.
- **Écrans virtuels 36Screenlink** : à leur branchement, la résolution annoncée change
  encore quelques secondes après le `WM_DISPLAYCHANGE` (la télé vue en 2944×1840 puis
  3840×2160). Le contrôle de santé compare donc aussi la disposition des écrans.
- **`RequestAccessAsync` (bordure jaune) non disponible** sans activer d'autres parties de
  l'API WinRT : on se contente de `SetIsBorderRequired(false)`, accepté sous Windows 11.
- **Replay : garder des paquets, pas des images.** 60 s de 4K60 brut pèsent ~120 Go ;
  encodés, ~300 Mo. Le replay garde les paquets NVENC/AAC et ne fait que les réécrire
  dans un MP4 à la sauvegarde (59 ms mesurées), sur un thread à part pour ne pas
  interrompre la capture.
- **Un clip doit commencer sur une image clé** : le replay garde la fenêtre demandée plus
  le GOP qui la précède (images clés toutes les 2 s), et le clip démarre sur cette image
  clé, horodatages ramenés à 0.
- **`global-hotkey` attend « KeyR »**, pas « R » : la saisie (« Ctrl+Alt+R », « Maj »,
  « Contrôle »…) est traduite avant d'être passée à la bibliothèque.
- **Notifications « de PowerShell »** : sans identifiant d'appli déclaré, Windows attribue
  les toasts d'une appli non empaquetée à PowerShell. On déclare `36Wallpapers.App` dans
  le registre utilisateur, avec nom et icône.
- **Zone sur plusieurs écrans** : WGC capture un écran à la fois ; la zone est rattachée à
  l'écran qui en contient la plus grande part, puis rognée à ses bords.
- **Gel au retour en début de boucle** (410 ms sur la vidéo de test) : reprendre à 5 s
  impose de redécoder depuis l'image clé précédente. Un second décodeur se place au début
  de boucle **pendant les temps morts** du premier (au lieu de dormir en attendant
  l'heure de l'image suivante) ; à la fin de la boucle, les deux échangent leurs rôles.
- **Lecture accélérée plafonnée à ~76 i/s** : rapatrier chaque image du GPU coûte cher.
  Au-delà de 75 i/s, rien de plus ne serait vu : les images en trop sont décodées (pour la
  chronologie) mais pas rapatriées.
- **Changer de vitesse en cours de lecture** faisait sauter l'horloge : l'horaire est
  calculé par segments de vitesse constante, enchaînés bout à bout.
- **Effets en double (GPU et CPU)** : le shader `video.wgsl` et `wp_core::effects::grade`
  (aperçu de l'éditeur) doivent rester identiques ; les tests vérifient le CPU, et naga
  valide le WGSL dès `cargo test` (sinon une erreur de shader n'apparaît qu'au lancement).
- **`textureSample` interdit dans une boucle à contrôle non uniforme** (flou) : le shader
  utilise `textureSampleLevel`.
- **GPU à 99 % pendant les tests** : c'était un jeu lancé en parallèle. `nvidia-smi` donne la
  charge totale ; la part de 36Wallpapers se lit avec les compteurs Windows
  `\GPU Engine(pid_<pid>_*engtype_3D)\Utilization Percentage`.
