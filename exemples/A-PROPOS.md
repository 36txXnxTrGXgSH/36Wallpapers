# Exemples

Médias de démonstration **dessinés par programme** avec FFmpeg (aucune photo, aucune
capture d'écran réelle), placés dans le domaine public. Ils servent à essayer 36Wallpapers
et ont servi aux captures de la page de présentation.

| Fichier | Format | Ce qu'il montre |
|---|---|---|
| `aurore-1080p.mp4` | 1920×1080, 16:9, 12 s | dégradé en spirale qui tourne lentement |
| `ocean-ultrawide-21x9.mp4` | 2560×1080, 21:9, 12 s | plasma bleu-vert, pour un écran ultrawide ou un panorama |
| `fractale-zoom.mp4` | 1920×1080, 16:9, 12 s | zoom dans l'ensemble de Mandelbrot |
| `nuances-portrait-9x16.mp4` | 1080×1920, 9:16, 12 s | dégradé radial, format mobile / écran vertical |
| `spectre-musical.mp4` | 1920×1080, 12 s, **avec son** | arpège synthétique et son spectre (essai du son calé sur l'image) |
| `jeu-de-la-vie.gif` | 480×270, GIF animé | automate cellulaire |
| `spirale-mandelbrot.png` | 2560×1440, image fixe | spirale de la vallée des hippocampes |

Pour les régénérer (après `installer.bat`) :

```powershell
powershell -ExecutionPolicy Bypass -File outils\generer-exemples.ps1
```

Avec `-Tests`, le script crée aussi les vidéos de test utilisées par `verifier.ps1 -Complet`
(`donnees\test\`).
