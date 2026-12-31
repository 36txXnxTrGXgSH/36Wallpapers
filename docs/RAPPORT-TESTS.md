# Rapport de tests

Poste d'essai : Windows 11, Ryzen 7 5700X, RTX 3080, un écran 3440×1440. Essais du 31/12/2026.

## Version 1.1.3 — Bouton *Laisser voir le fond animé* sans effet

Chez l'utilisateur, le bouton a répondu « réglages de RustyFiles illisibles ». Quand l'option manquait dans le fichier,
l'appli l'ajoutait avant la première ligne commençant par `[`, qui était le milieu d'une liste. Le contrôle final l'a
vu et a tout laissé en l'état : le fichier n'a pas été abîmé, mais rien n'était réglé. L'option s'écrit maintenant en
première ligne. Défaut reproduit sur une copie du vrai fichier, puis ajouté aux tests automatiques.

| Suite, refaite avant publication | Résultat |
|---|---|
| Tests automatiques des 10 modules | 259 réussis, 0 échec |
| Tests réels : vidéo (9), carte graphique (3) | 12 réussis |
| `outils\tester-relance.ps1` | 7 vérifications sur 7 |
| Format, clippy, documentation, licences, failles connues | propres |

`tester-pause.ps1` et `tester-bureau.ps1` demandent de fermer l'appli : pas relancés, leur code n'a pas changé depuis la
1.1.1. **Non vérifié** : le clic sur le bouton corrigé, l'option étant déjà active sur ce poste.

## Version 1.1.2 — Relancer l'appli ouvre sa fenêtre

Avant, un second lancement s'arrêtait sans rien montrer. Il demande maintenant à l'appli en marche d'ouvrir sa
fenêtre, et l'ouvre lui-même si elle ne répond pas.

| `outils\tester-relance.ps1`, bureau invisible | Résultat |
|---|---|
| Deux lancements coup sur coup, appli pas encore démarrée | fenêtre ouverte en 1,5 s, une seule appli |
| Fenêtre réduite | rouverte en 0,1 s, sans doublon |
| Fenêtre fermée | ouverte de nouveau en 0,3 s |
| Appli bloquée | fenêtre ouverte quand même, en 4,4 s |
| Journaux | sans erreur inattendue |

Tests automatiques : 258 réussis, 0 échec. Le passage devant les autres fenêtres, qu'un bureau invisible ne montre pas,
est **confirmé par l'utilisateur** sur la version installée (31/12/2026).

## Version 1.1.1 — Quatre défauts signalés après l'installation de la 1.1.0

| Défaut | Cause | Correction |
|---|---|---|
| Fond animé absent, fond Windows à la place | RustyFiles dessine son propre bureau, opaque, par-dessus celui de Windows | avis sur l'Accueil, et bouton qui active son option « Live wallpaper apps » |
| Même effet sans RustyFiles | Explorer recrée sa fenêtre de fond devant la nôtre quand le fond Windows change | ordre contrôlé toutes les 0,5 s et rétabli |
| *Appliquer* et *Modifier* sans effet | la carte captait tous les clics gauches, au-dessus de ses boutons | la carte écoute sous ses boutons |
| Définition de l'écran imposée à la création | l'aperçu et le rendu prenaient toujours la forme de l'écran | cadre à la définition de l'image, choix d'une autre, outil *Cadrer* |

Trouvés pendant les essais, et corrigés aussi :

| Défaut | Correction |
|---|---|
| Image JPEG marquée « Illisible », donc impossible à modifier | première image prise comme vignette |
| Carte d'une scène restée sur l'ancien cadre tant qu'on ne faisait pas *Retour* | carte refaite dès qu'on quitte l'onglet |

| Suite | Résultat |
|---|---|
| Tests automatiques des 10 modules | 258 réussis, 0 échec |
| Tests réels : vidéo (9), carte graphique (3) | 12 réussis |
| `outils\tester-bureau.ps1` : le fond de Windows repasse devant | 3 fois sur 3, ordre rétabli en 75 à 110 ms |
| `outils\tester-pause.ps1` | 17 vérifications sur 17 |
| Clics et glissers dans la vraie fenêtre, copie portable | cadre d'origine, 1920×1080, écran ; déplacer, coin ; *Voir sur l'écran* ; *Appliquer* ; *Modifier* |
| Clippy, licences, failles connues | propres |

Un essai de lecture en temps réel a échoué pendant que d'autres compilations occupaient le processeur ; relancé seul, il
réussit 4 fois sur 4.

**Vérifié chez l'utilisateur** (31/12/2026, version installée) : une fois l'option de RustyFiles active, l'animation
s'affiche derrière ses icônes. Le bouton, lui, avait échoué (voir 1.1.3).
Non lancés : micro, capture HDR, notification et corbeille, dont le code n'a pas changé.

## Étapes 14 à 21 — Création de fonds animés (version 1.1.0)

### Essai complet avec le paquet portable

Le zip est décompressé dans un dossier jetable, l'appli et sa fenêtre sont lancées, le bureau est relu par Windows.

| Vérification | Résultat |
|---|---|
| Paquet : programme, 6 modèles, licences ; aucun chemin personnel dans l'exe | réussi |
| Installateur MSI : contenu extrait et vérifié (pas installé) | réussi |
| *Créer* → *Appliquer au bureau* : la scène s'affiche et bouge | réussi, prête en 80 ms |
| Scène modifiée pendant l'affichage : reprise sans redémarrer | réussi |
| La lueur suit la souris | réussi |
| Une touche choisie fait une onde, qui s'éteint | réussi |
| Le spectre suit un son très faible, puis retombe | réussi |
| Qualité automatique : baisse puis remonte seule | réussi (0,8 puis 1,0) |
| Journal | aucune erreur ni avertissement |

### Pause avec une scène et avec une vidéo : `outils\tester-pause.ps1`

| Vérification | Scène | Vidéo |
|---|---|---|
| Points contrôlés | 19 sur 19 | 17 sur 17 |
| Fond caché par deux fenêtres → pause | 354 ms | 161 ms |
| Image pendant la pause | identique | identique |
| Fenêtre écartée → image redessinée (5 essais) | 64 à 108 ms | 59 à 81 ms |
| Retour après plein écran (3 cycles) | 399 à 440 ms | 416 à 573 ms |
| Calcul en pause | 0,0 % d'un cœur | 0,4 % d'un cœur |

### Détection et personnages

| Vérification | Résultat |
|---|---|
| Paysage calculé : ciel et eau retrouvés à plus de 70 % | réussi |
| Image unie : rien d'inventé | échec, puis corrigé |
| 20 photos et tableaux libres de droits, regardés un par un | bons sur portraits, bougie, lune, ciel, arbres ; limites plus bas |
| Clignement, regard, cheveux, respiration à plusieurs instants | naturels après correction |
| Durée par image | 2 à 6 s sur le processeur |

### Effet écrit par une IA

| Vérification | Résultat |
|---|---|
| Lecture de fichier, liaisons, textures, boucles sans fin, noms détournés, code dans un commentaire | refusés |
| Réponse hostile (programme, chemin, adresse, touches) | ignorée, scène intacte |
| Effet qui clignote 8 fois par seconde | refusé par l'essai caché |
| Effet correct | accepté et affiché |
| Fenêtre *Assistant IA*, avec un faux assistant local | réussi |

### Images libres

« lac de montagne » sur les cinq sites : 20, 15, 20, 22 et 5 résultats, vignettes et images ouvertes avec auteur et
licence. L'option est coupée d'origine. Une adresse ou une redirection hors liste et une réponse trop grosse sont refusées
(tests, dont un avec un serveur local).

### Tests automatiques

| Suite | Résultat |
|---|---|
| Tests automatiques des 10 modules | 237 réussis, 0 échec |
| Tests réels : vidéos, export, capture d'écran, carte graphique, modèles | 14 réussis, 0 échec, en les lançant un par un |
| Format, clippy sans avertissement, documentation, failles connues, licences | propres |

Non lancés cette fois : micro, capture HDR, notification et corbeille. Ce code n'a pas changé.

### Coût par image

| Scène | RTX 3080, 3440×1440 | Sans carte graphique, 480×270 |
|---|---|---|
| Image avec un effet simple | 0,4 ms | 13 ms |
| Animation *Naturel* complète | 2,7 ms | 26 ms |
| Monde 3D le plus léger (tunnel) | 1,2 ms | 18 ms |
| Monde 3D le plus lourd (vallée) | 9,0 ms | 68 ms |

480×270 est la finesse la plus basse choisie d'elle-même par la qualité automatique sur un écran 1080p, à 24 i/s.
Conclusion : **sans aucune puce graphique**, une image animée tient tout juste et occupe le processeur ; les mondes 3D
lourds saccadent. Une puce intégrée est bien plus rapide que ce rendu logiciel, mais aucune n'a été essayée ici.

### Échecs rencontrés et corrigés

| Échec | Correction |
|---|---|
| Une image unie était prise pour un ciel | rien n'est cherché sans contraste |
| Cheveux et vêtements faux sur photos et tableaux | tri par silhouette et couleurs, au lieu du modèle de dessins |
| Bougie de près non vue | recherche des flammes blanches et pointues |
| Paupières noires, œil à moitié fermé | teinte de la joue, fermeture complète |
| Bord des cheveux en escalier | mouvement fondu au bord de la zone |
| Vignettes de recherche sur une seule ligne | taille annoncée d'avance |
| The Met (adresse retirée) et Chicago (accès refusé) | adresse et en-tête documentés par les musées |
| 3 failles connues et 5 bibliothèques retirées dans les dépendances | mises à jour ; les failles touchaient un composant de Linux, absent de la version Windows |
| Deux tests de lecture en temps réel échouaient, lancés en même temps qu'un export | cause vérifiée (3 fois sur 3 réussis seuls) ; manuel corrigé |
| La mise à jour des polices cassait la compilation | les deux bibliothèques liées mises à jour ensemble |

### Limites connues

- Mèches très dispersées ou écharpe au vent : le tri entre cheveux et vêtement peut se tromper. Gomme et pinceau
  corrigent.
- Foules et tableaux très sombres : rien, ou des zones « pas sûr » à confirmer.
- Le fond vide autour d'une œuvre de musée est parfois pris pour un ciel.

### Non testé

- **Windows 10**, et un vrai PC sans carte graphique dédiée : seulement simulé par le rendu logiciel de Windows.
- **Une vraie IA** : aucun modèle n'est installé dans Ollama ici. L'échange a été essayé avec un faux assistant ; la lecture
  des réponses collées est vérifiée par des tests automatiques.
- **Clic réel sur le bureau** (effet *Ronds dans l'eau*) : une fenêtre couvrait tout l'écran. L'effet est rendu et la
  détection du clic est écrite, mais l'ensemble n'a pas été vu.
- Pinceau avec une vraie souris, panorama d'une scène sur plusieurs écrans, vraie longue partie de jeu.

## Étape 13 — Pause sans disparition du fond (31/12/2026)

**Le défaut.** Après 30 s derrière une fenêtre agrandie, la veille profonde détruisait toute la session, fenêtres
comprises. En écartant la fenêtre, on voyait le papier peint fixe de Windows le temps de tout reconstruire. Même effet
avec la pause manuelle de l'icône.

**Le correctif.** Les fenêtres du fond et leur dernière image sont toujours gardées. Derrière des fenêtres, tout reste
prêt. Pendant un jeu ou une session verrouillée, seuls les décodeurs sont libérés. La détection mesure la surface du
bureau encore visible, donc aussi deux fenêtres côte à côte.

### Essai réel : `outils\tester-pause.ps1`

Un écran 3440×1440, vidéo 1080p, fenêtres témoins placées au fond, image du bureau relue par Windows (`PrintWindow`).

| Vérification | Avant (1.0.1) | Maintenant |
|---|---|---|
| Fond derrière des fenêtres pendant 7 s (veille réglée à 3 s) | détruit | image identique (écart 0,000) |
| Fenêtre écartée → première image redessinée, 5 essais | — | 2, 11, 80, 94 et 111 ms |
| Deux fenêtres côte à côte | non détectées | pause en 459 ms |
| Calcul pendant la pause | — | 0,2 % d'un cœur |
| Plein écran : décodeurs libérés, image gardée (3 cycles) | fenêtres détruites | 3 sur 3 |
| Mémoire graphique en plein écran prolongé | — | 220 → 121 Mo |
| Retour au bureau après plein écran (3 cycles) | fond Windows visible | image déjà là, animation après 547 à 814 ms |
| Journal | — | aucune erreur ni avertissement |

La colonne « Avant » vient du code et des journaux de la 1.0.1 ; le script n'a pas été lancé sur cette version.

### Tests automatiques

| Suite | Résultat |
|---|---|
| Tests unitaires (dont 7 nouveaux : surface visible, règles de libération) | 129 réussis, 0 échec |
| Tests réels de `wp-codec` et `wp-render` (vidéos, carte graphique) | 9 réussis, 0 échec |
| `clippy -D warnings`, format, documentation | propres |

Échec rencontré : le test des coins arrondis utilisait un faux écran de 1000×500, où un liseré d'un pixel dépasse le
seuil de 0,5 %. Remplacé par la zone de travail d'un écran 1080p ; le seuil n'a pas changé.

### Non testé

- Une vraie longue partie de jeu, et le plein écran exclusif : simulés par une fenêtre plein écran.
- Plusieurs écrans : un seul était branché.
- Une fenêtre agrandie qui reste une minute puis bouge : la règle est la même, l'essai utilisait deux moitiés d'écran.
- Windows 10.
