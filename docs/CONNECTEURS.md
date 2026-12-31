# Connecteurs de création

> Page produite par `wp-scene` à partir du catalogue. Ne pas la modifier à la main :
> `cargo run -p wp-scene --example documentation`.

Un connecteur est un effet branché dans l'onglet *Créer*. Chacun a une case pour l'allumer, une opacité, un lien facultatif avec la musique ou la souris, et les réglages ci-dessous. Tous sont calculés par 36Wallpapers sur la carte graphique, sans modèle d'IA ni programme extérieur.

## Décor

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Eau vivante** — Vagues et reflets sur l'eau de l'image ; la rive ne bouge pas. | `water` | zone (eau, zone libre) | Force `strength` 0 à 2 (1)<br>Finesse `scale` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Nuages qui dérivent** — Les nuages peints avancent dans le ciel et passent derrière les montagnes. | `clouds` | zone (ciel, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Direction `direction` -1 à 1 (1) |
| **Feu** — Les flammes de l'image dansent, éclairent autour et lâchent des étincelles. | `fire` | zone (feu, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Bougies** — Lueur qui vacille autour de chaque bougie. | `candle` | points (bougies, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#ffa64d) |
| **Lampes** — Halo doux autour de chaque lampe, avec un faux contact si on veut. | `lamp` | points (lampes, zone libre) | Force `strength` 0 à 2 (1)<br>Faux contact `flicker` 0 à 1 (0.15)<br>Couleur `tint` (#ffd9a0) |
| **Halo de lune** — Halo qui respire autour de la lune ou du soleil. | `moon` | points (lune ou soleil, zone libre) | Force `strength` 0 à 2 (1)<br>Couleur `tint` (#cfddff) |
| **Fenêtres allumées** — Les lumières d'une ville changent, chacune à son rythme. | `windows` | zone (fenêtres, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Fumée** — Fumée ou vapeur qui monte d'une cheminée ou d'une tasse. | `smoke` | points (cheminée, zone libre) | Force `strength` 0 à 2 (1)<br>Hauteur `height` 0.3 à 2.5 (1)<br>Couleur `tint` (#d8d8de) |
| **Vent dans les feuilles** — Arbres et herbes ondulent sous des rafales. | `foliage` | zone (végétation, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Rayons de lumière** — Rayons qui partent d'un point et bougent lentement. | `rays` | points (lune ou soleil, lampes, zone libre) | Force `strength` 0 à 2 (0.8)<br>Finesse `spread` 0.4 à 3 (1)<br>Couleur `tint` (#ffebc2) |
| **Phare** — Faisceau qui tourne depuis un phare. | `beacon` | points (lampes, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#fff0cc) |

## Particules

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Pluie** — Pluie sur plusieurs plans, avec le vent. | `rain` | zone (zone libre) | Quantité `amount` 0 à 1 (0.55)<br>Vitesse `speed` 0.1 à 3 (1)<br>Vent `wind` -1 à 1 (0.15)<br>Longueur `length` 0.4 à 2 (1) |
| **Gouttes sur la vitre** — Gouttes qui glissent sur une vitre embuée. | `glass_rain` | zone (zone libre) | Quantité `amount` 0 à 1 (0.6)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Buée `fogged` 0 à 1 (0.6) |
| **Neige** — Flocons sur six plans, flous de près. | `snow` | zone (zone libre) | Quantité `amount` 0 à 1 (0.6)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Vent `wind` -1 à 1 (0.15) |
| **Brume** — Nappes de brume qui glissent, plus denses en bas. | `fog` | zone (zone libre) | Force `strength` 0 à 1.5 (0.7)<br>Hauteur `height` 0.1 à 1 (0.6)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#c9d3df) |
| **Lucioles** — Petites lumières qui flottent et clignotent doucement. | `fireflies` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#e6ff73) |
| **Poussière lumineuse** — Grains de lumière qui flottent dans l'air. | `dust` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#ffecc4) |
| **Pétales** — Pétales de cerisier qui tourbillonnent. | `petals` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Vent `wind` -1 à 1 (0.35)<br>Couleur `tint` (#ffc2d6) |
| **Feuilles d'automne** — Feuilles mortes emportées par le vent. | `leaves` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Vent `wind` -1 à 1 (0.45)<br>Couleur `tint` (#e0852b) |
| **Plumes** — Plumes qui descendent en se balançant. | `feathers` | zone (zone libre) | Quantité `amount` 0 à 1 (0.4)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#f7f7ff) |
| **Bulles** — Bulles de savon irisées qui montent. | `bubbles` | zone (eau, zone libre) | Quantité `amount` 0 à 1 (0.4)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Étincelles** — Braises qui montent et s'éteignent. | `sparks` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#ff7a26) |
| **Papillons** — Papillons qui volettent, une dizaine au plus. | `butterflies` | zone (zone libre) | Quantité `amount` 0 à 1 (0.4)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#59a6f2) |
| **Confettis** — Confettis de toutes les couleurs. | `confetti` | zone (zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Cœurs** — Cœurs qui montent en battant. | `hearts` | zone (zone libre) | Quantité `amount` 0 à 1 (0.4)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#ff4d73) |
| **Oiseaux** — Trois petits vols d'oiseaux au loin. | `birds` | zone (ciel, zone libre) | Quantité `amount` 0 à 1 (0.5)<br>Taille `size` 0.4 à 2.5 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#1a1c24) |

## Ciel

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Étoiles** — Les étoiles peintes scintillent, d'autres s'ajoutent. | `stars` | zone (ciel, zone libre) | Force `strength` 0 à 2 (1)<br>Quantité `amount` 0 à 1 (0.5)<br>Couleur `tint` (#e6eeff) |
| **Étoiles filantes** — Une étoile filante de temps en temps, ou une pluie. | `meteors` | zone (ciel, zone libre) | Quantité `amount` 0 à 1 (0.4)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#b8d6ff) |
| **Aurore boréale** — Rideaux de lumière qui ondulent. | `aurora` | zone (ciel, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1)<br>Hauteur `height` 0.4 à 2 (1)<br>Bas du rideau `low` (#33f28c)<br>Haut du rideau `high` (#8c4df2) |
| **Arc-en-ciel** — Arc double qui apparaît et s'estompe. | `rainbow` | zone (ciel, zone libre) | Force `strength` 0 à 2 (1)<br>Taille `size` 0.5 à 1.8 (1)<br>Position `position` 0 à 1 (0.5) |
| **Éclairs** — Éclairs espacés d'au moins une seconde et demie, jamais de clignotement rapide. | `lightning` | zone (ciel, zone libre) | Force `strength` 0 à 2 (1)<br>Fréquence `rate` 0.05 à 1 (0.35)<br>Couleur `tint` (#c7d1ff) |

## Personnage

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Respiration** — La poitrine se soulève. Marche aussi sur un animal couché. | `breath` | points (poitrine, animal, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Clignement des yeux** — Les paupières se ferment par moments, parfois deux fois de suite. | `blink` | points (yeux) | Force `strength` 0 à 1 (1)<br>Fréquence `rate` 0.3 à 2.5 (1) |
| **Regard** — Les yeux suivent le curseur ; sans souris, ils se promènent. | `gaze` | points (yeux) | Force `strength` 0 à 2 (1) |
| **Mouvement de tête** — La tête se balance à peine et se tourne vers le curseur. | `head` | points (visage, zone libre) | Force `strength` 0 à 2 (1)<br>Suit le curseur `follow` 0 à 1 (0.5)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Cheveux au vent** — Les mèches ondulent. | `hair` | zone (cheveux, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Vêtements au vent** — Les plis d'une robe, d'une cape ou d'un drapeau bougent. | `cloth` | zone (vêtements, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Queue, bras ou oreille** — Se balance autour du point posé sur l'articulation. | `limb` | points (zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Lévitation** — Le sujet entier flotte doucement. | `hover` | zone (personnage, animal, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |

## Musique

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Barres du spectre** — Les barres suivent la musique que joue le PC. | `spectrum` | tout l'écran | Force `strength` 0 à 1 (0.9)<br>Hauteur `height` 0.1 à 1.5 (0.6)<br>Nombre de barres `count` 12 à 128 (64)<br>Place `place` : En bas, En haut, Au milieu<br>Couleur du bas `low` (#3399ff)<br>Couleur du haut `high` (#ff4dbf) |
| **Cercle du spectre** — Le spectre fait le tour d'un point : lune, logo, tête. | `ring` | points (lune ou soleil, zone libre) | Force `strength` 0 à 1 (0.9)<br>Couleur du centre `low` (#66d9ff)<br>Couleur du bord `high` (#d966ff) |
| **Ondes sonores** — Trois lignes lumineuses qui ondulent avec le son. | `wave` | tout l'écran | Force `strength` 0 à 2 (1)<br>Hauteur `height` 0.2 à 2 (1)<br>Position `position` 0 à 1 (0.7)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#66e0ff) |
| **Image qui bat** — L'image se rapproche à chaque battement. | `pulse` | tout l'écran | Force `strength` 0 à 2 (1) |
| **Bords lumineux** — Les côtés s'allument avec les graves, le bas avec les aigus. | `glow` | tout l'écran | Force `strength` 0 à 2 (0.8)<br>Graves `low` (#ff4080)<br>Aigus `high` (#40bfff) |
| **Onde de choc** — Une onde part du point à chaque battement. | `shockwave` | points (zone libre) | Force `strength` 0 à 2 (1) |

## Souris et clavier

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Glissement avec la souris** — Toute l'image glisse légèrement avec le curseur. | `parallax` | tout l'écran | Force `strength` 0 à 2 (1) |
| **Relief 3D** — Le premier plan bouge plus que le fond : l'image prend du relief. | `relief` | zone (personnage, animal, zone libre) | Force `strength` 0 à 2 (1)<br>Bouge seul `sway` 0 à 2 (0.6)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Mouvement de caméra** — Zoom lent, panoramique ou flottement. | `camera` | tout l'écran | Force `strength` 0 à 2 (1)<br>Mouvement `kind` : Zoom lent, Panoramique, Flottement<br>Vitesse `speed` 0.1 à 3 (1) |
| **Ronds dans l'eau au clic** — Un clic sur le bureau fait une onde. | `ripple` | tout l'écran | Force `strength` 0 à 2 (1)<br>Taille `size` 0.4 à 2.5 (1) |
| **Lumière du curseur** — Une lueur et des poussières suivent la souris. | `trail` | tout l'écran | Force `strength` 0 à 2 (1)<br>Taille `size` 0.4 à 2.5 (1)<br>Couleur `tint` (#99d9ff) |
| **Lampe torche** — Tout est sombre sauf autour du curseur. | `torch` | tout l'écran | Force `strength` 0 à 1 (0.8)<br>Taille `size` 0.4 à 2.5 (1) |
| **Ondes des touches** — Une onde de lumière par frappe, pour les quatre touches choisies dans la scène. Rien n'est enregistré. | `keywave` | tout l'écran | Force `strength` 0 à 2 (1)<br>Taille `size` 0.4 à 2.5 (1)<br>Couleur `tint` (#80bfff) |

## Finition

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Air chaud** — L'air tremble comme au-dessus d'une route en été. | `heat` | zone (feu, zone libre) | Force `strength` 0 à 2 (1)<br>Vitesse `speed` 0.1 à 3 (1) |
| **Halo des lumières** — Les parties claires débordent un peu. | `bloom` | tout l'écran | Force `strength` 0 à 2 (0.7)<br>Seuil `threshold` 0.2 à 0.95 (0.6) |
| **Couleurs** — Luminosité, contraste, saturation et chaleur. | `colors` | tout l'écran | Luminosité `light` 0.4 à 1.6 (1)<br>Contraste `contrast` 0.5 à 1.6 (1.05)<br>Saturation `saturation` 0 à 2 (1.1)<br>Chaleur `warmth` -1 à 1 (0) |
| **Heure du jour** — L'image suit l'heure du PC : nuit bleutée, lever et coucher dorés. | `daylight` | tout l'écran | Force `strength` 0 à 1 (0.8) |
| **Vignette** — Assombrit les bords. | `vignette` | tout l'écran | Force `strength` 0 à 1 (0.5)<br>Taille `size` 0.5 à 1.8 (1) |
| **Grain de film** — Grain discret qui change plusieurs fois par seconde. | `grain` | tout l'écran | Force `strength` 0 à 2 (0.7) |
| **Vieil écran** — Lignes et couleurs d'un écran à tube. | `screen` | tout l'écran | Force `strength` 0 à 1 (0.7) |

## Mondes 3D

| Effet | Identifiant | Où | Réglages |
|---|---|---|---|
| **Encre fluide** — Volutes de couleur qui se mélangent sans fin. | `nebula` | tout l'écran | Finesse `scale` 0.4 à 2.5 (1)<br>Suit la musique `music` 0 à 1 (0.5)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur 1 `a` (#0a143d)<br>Couleur 2 `b` (#1f8cbf)<br>Couleur 3 `d` (#f2668c) |
| **Voyage spatial** — On avance parmi les étoiles, plus vite sur les battements. | `space` | tout l'écran | Quantité `amount` 0 à 1 (0.6)<br>Suit la musique `music` 0 à 1 (0.5)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur `tint` (#bfd9ff)<br>Nébuleuse `cloud` (#59268c) |
| **Vallée néon** — Relief 3D en grille sous un soleil rayé ; les montagnes suivent le spectre. | `valley` | tout l'écran | Relief `height` 0.2 à 2 (1)<br>Suit la musique `music` 0 à 1 (0.5)<br>Vitesse `speed` 0.1 à 3 (1)<br>Lignes `line` (#ff33bf)<br>Ciel `sky` (#331466)<br>Soleil `sun` (#ffbf40) |
| **Océan** — Mer en 3D sous la lune, avec ses reflets. | `ocean` | tout l'écran | Vagues `waves` 0.2 à 2 (1)<br>Suit la musique `music` 0 à 1 (0.3)<br>Vitesse `speed` 0.1 à 3 (1)<br>Eau `water` (#0d4059)<br>Ciel `sky` (#2e4a7a)<br>Astre `light` (#fff0d1) |
| **Tunnel** — Couloir de panneaux lumineux qui réagissent au son. | `tunnel` | tout l'écran | Torsion `twist` -2 à 2 (0.8)<br>Suit la musique `music` 0 à 1 (0.6)<br>Vitesse `speed` 0.1 à 3 (1)<br>Couleur 1 `a` (#33ccff)<br>Couleur 2 `b` (#bf40ff) |
| **Ville la nuit** — Immeubles sur quatre plans ; des fenêtres s'allument, d'autres suivent la musique. | `city` | tout l'écran | Fenêtres allumées `amount` 0 à 1 (0.6)<br>Suit la musique `music` 0 à 1 (0.4)<br>Vitesse `speed` 0.1 à 3 (1)<br>Ciel `sky` (#1a214d)<br>Horizon `glow` (#e66673)<br>Fenêtres `windows` (#ffd185) |
