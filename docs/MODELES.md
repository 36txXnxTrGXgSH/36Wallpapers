# Modèles de détection

Six petits réseaux de neurones au format ONNX, 69 Mo en tout. Ils servent **une seule fois**, quand une image est
ouverte dans l'onglet *Créer*, pour trouver ce qui peut bouger. Le fond d'écran, lui, n'en utilise aucun.

- Calcul sur le processeur par [tract](https://github.com/sonos/tract) (Rust, MIT ou Apache 2.0) : ni carte graphique,
  ni DLL, ni connexion. Compter 2 à 6 secondes par image sur un Ryzen 7 5700X.
- Aucun ne génère d'image. Aucun ne reconnaît une personne : ils placent des points et des contours.
- Sans eux, tout le reste marche ; il faut alors peindre les zones soi-même.

| Fichier | Modèle | Usage | Taille | Licence |
|---|---|---|---|---|
| `decor.onnx` | [EfficientViT-Seg B1](https://github.com/mit-han-lab/efficientvit) (ADE20K) | ciel, eau, végétation, bâtiments, lampes, personnes, animaux | 19,3 Mo | Apache 2.0 |
| `visage.onnx` | [MediaPipe Face Landmarker](https://github.com/google-ai-edge/mediapipe) | yeux, paupières et contour d'un vrai visage | 2,5 Mo | Apache 2.0 |
| `visage-dessine.onnx` | [anime-face-detector](https://github.com/hysts/anime-face-detector) (HRNetV2) | yeux et contour d'un visage dessiné | 19,3 Mo | MIT, © 2021 hysts |
| `personnage-dessine.onnx` | [Anime-Face-Segmentation](https://github.com/siyeong0/Anime-Face-Segmentation) (UNet) | cheveux et vêtements d'un personnage dessiné | 3,1 Mo | MIT, © 2025 siyeong |
| `corps.onnx` | [RTMPose-s](https://github.com/open-mmlab/mmpose) (Body7) | tête, épaules et hanches | 11,0 Mo | Apache 2.0 |
| `animal.onnx` | [RTMPose-m](https://github.com/open-mmlab/mmpose) (AP-10K) | cou, épaules, hanches et queue d'un animal | 13,7 Mo | Apache 2.0 |

Lune, soleil, flammes, bougies, lampes et fenêtres allumées sont trouvées **sans modèle**, par la couleur et la lumière.

**Réserve.** EfficientViT a appris sur ADE20K, un jeu d'images réservé à la recherche non commerciale. Ses poids sont
publiés sous Apache 2.0 et 36Wallpapers est gratuit ; à revoir avant toute vente.

## Où les mettre

L'application les cherche dans le dossier choisi dans *Paramètres → Création*, sinon dans `modeles\` à côté de
l'exécutable (ou à la racine du projet pour un développeur). Les paquets les contiennent déjà, avec leurs licences.

Empreintes SHA-256 :

```
90456b26f93a432069adca75ad9fe6870e9459ac59eb915fafeca8f84e2f6683  decor.onnx
f189e678198239e6f94f42db9dc29d0de6a8a663cffbf988fa65364a2c0800ec  visage.onnx
fbf056b4389975de8f0b5c00a62c7a6390f7499ea240bb6ff237c094fc740b36  visage-dessine.onnx
de5bd8f7d80fa4c5aad811fbc0225b8f3f29451f32829fba14aea1921039dd9f  personnage-dessine.onnx
41e3e1290234568f2ae4d063840871e07d6e4fe30f845c7367f2a2560372ea2b  corps.onnx
944d4422496c37512af4f6e8cb0fc1f243d6fbcaad43ba7a27627a9763f08218  animal.onnx
```
