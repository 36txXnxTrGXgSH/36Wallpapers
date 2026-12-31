# Créer des fonds animés — choix faits et suite

> Étapes 13 à 21, réalisées le 31/12/2026 à la suite de la roadmap d'[ANALYSE.md](ANALYSE.md).
> Effets : [CONNECTEURS.md](CONNECTEURS.md) · modèles : [MODELES.md](MODELES.md) · essais : [RAPPORT-TESTS.md](RAPPORT-TESTS.md).

## 1. Ce qui vient d'AnimatedWall

Dépôt [Cateye-dev/AnimatedWall](https://github.com/Cateye-dev/AnimatedWall), licence MIT, version 1.2.5. Analysé par
lecture du code ; le programme n'a pas été lancé. Notice dans [NOTICE.md](../NOTICE.md).

| Chez eux | Chez nous |
|---|---|
| shader WebGL2 qui déforme la vraie image, dans un navigateur embarqué | même principe réécrit en WGSL, natif, sans navigateur |
| scène = liste d'effets en JSON, des **données** | repris : c'est la clé de la sécurité |
| détection : petits modèles et règles de couleur | mêmes familles de modèles, règles réécrites en Rust, calcul par `tract` |
| demandes écrites : mots-clés et modèle russe de 35 Mo | mots-clés français et anglais, sans modèle |
| recherche d'images : Wikimedia, WordPress, trois musées | mêmes cinq sources, coupée d'origine |
| code HTML écrit par l'IA, enfermé par CSP, iframe et `lock.js` | voir ci-dessous |

## 2. Écarts avec la demande de départ

- **Export vers Wallpaper Engine, Lively et le Workshop : retiré** à la demande de l'utilisateur. 36Wallpapers affiche
  lui-même les scènes.
- **Pas de bac à sable HTML.** Il n'y a ni page web ni navigateur, donc rien à enfermer par CSP ou iframe. Une IA peut
  écrire un effet, mais seulement **une fonction WGSL qui calcule une couleur**. Ce langage n'a ni fichier, ni réseau, ni
  accès au système : l'isolement vient du langage, pas d'une liste d'interdits. S'y ajoutent le contrôle du texte (mots
  interdits, boucles bornées, taille), la compilation par `naga` et un essai caché avant tout affichage.
- **Assistants en ligne : copier-coller.** Piloter les sites de ChatGPT, Gemini ou Claude est contraire à leurs
  conditions et met en jeu le compte de l'utilisateur. Ollama et LM Studio sont interrogés directement, sur ce PC.
- **Personnages : petits mouvements.** Sur une image fixe, un bras bouge de quelques degrés, il ne salue pas. Un grand
  geste découvre une partie de l'image qui n'existe pas : il faut la dessiner, donc un modèle génératif.

## 3. Ce qui touche au réseau

| Fonction | D'origine | Ce qui part |
|---|---|---|
| Recherche d'images libres | **coupée** | les mots tapés, au clic sur *Chercher*, vers les sites choisis |
| Assistant sur ce PC | rien tant qu'on ne clique pas | rien ne sort du PC ; toute autre adresse est refusée |
| Autre IA par copier-coller | — | rien : c'est l'utilisateur qui colle |

Le processus qui affiche le fond ne se connecte jamais.

## 4. Phase 2 : IA générative

Toujours locale, facultative et hors du paquet principal. Chaque modèle aura sa fiche (nom, licence, taille, usage)
avant téléchargement.

| Ordre | Capacité | Piste | À vérifier d'abord |
|---|---|---|---|
| 1 | Carte de profondeur, pour une vraie parallaxe | Depth Anything V2 Small, ONNX, Apache 2.0, ≈ 100 Mo | temps de calcul avec `tract` sur processeur |
| 2 | Compléter l'image derrière un objet détaché | modèle d'effacement type LaMa | permet les grands gestes ; qualité des bords |
| 3 | Créer ou retoucher l'image de départ | ComfyUI, appelé en local | carte graphique libre |
| 4 | Vidéo courte en boucle à partir d'une image | modèle image → vidéo léger | 10 Go de mémoire graphique au plus, licence |

Avant la phase 2, deux améliorations sans IA générative en valent la peine : apprendre un meilleur découpage des cheveux
sur les vraies photos, et plusieurs personnages triés séparément.
