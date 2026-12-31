//! Textes de l'onglet Créer, en français et en anglais côte à côte : une langue oubliée
//! ne compile pas.

use wp_scene::catalog::Label;

macro_rules! words {
    ($($name:ident: $fr:literal, $en:literal;)*) => {
        $(pub(super) const $name: Label = Label { fr: $fr, en: $en };)*
    };
}

words! {
    TITLE: "Créer un fond animé", "Create an animated wallpaper";
    INTRO: "Pars d'une image ou d'un monde 3D, puis ajoute des effets. Tout se calcule sur ce PC.",
        "Start from a picture or a 3D world, then add effects. Everything runs on this PC.";
    FROM_PICTURE: "Choisir une image…", "Choose a picture…";
    FROM_SAMPLE: "Paysage d'exemple", "Sample landscape";
    FROM_LIBRARY: "Images de la bibliothèque", "Pictures from the library";
    WORLDS: "Mondes 3D", "3D worlds";
    MY_SCENES: "Mes scènes", "My scenes";
    DROP: "Tu peux aussi déposer une image ici.", "You can also drop a picture here.";
    BACK: "◀ Retour", "◀ Back";
    SCENE_TITLE: "Titre", "Title";
    UNDO: "Annuler (Ctrl+Z)", "Undo (Ctrl+Z)";
    REDO: "Rétablir (Ctrl+Y)", "Redo (Ctrl+Y)";
    SAVED: "enregistré", "saved";
    SAVING: "enregistrement…", "saving…";
    COPY: "Enregistrer une copie", "Save a copy";
    APPLY: "Appliquer au bureau", "Apply to the desktop";
    LIVE: "● sur le bureau, en direct", "● on the desktop, live";
    TAB_EFFECTS: "Effets", "Effects";
    TAB_ZONES: "Zones", "Zones";
    TAB_SCENE: "Scène", "Scene";
    TAB_USER: "Mes réglages", "My settings";
    SEARCH: "Chercher un effet", "Search for an effect";
    ANIMATE: "Animer tout seul", "Animate by itself";
    ANIMATE_HELP: "Pose les effets qui vont avec les zones trouvées dans l'image.",
        "Adds the effects that match the zones found in the picture.";
    ANIMATE_NONE: "Aucune zone à animer : peins-en une, ou lance la détection.",
        "No zone to animate: paint one, or run the detection.";
    DETECT: "Trouver le décor et les personnages", "Find the scenery and characters";
    DETECT_HELP: "Cherche le ciel, l'eau, les arbres, le feu, les lumières, la lune, les visages… Le calcul se fait sur ce PC, sans connexion.",
        "Looks for sky, water, trees, fire, lights, moon, faces… Computed on this PC, offline.";
    DETECTING: "Je regarde l'image…", "Looking at the picture…";
    DETECT_FOUND: "Trouvé", "Found";
    DETECT_UNSURE: "à vérifier dans Zones", "to check in Zones";
    DETECT_NOTHING: "Rien de reconnu dans cette image. Tu peux peindre une zone toi-même.",
        "Nothing recognised in this picture. You can paint a zone yourself.";
    DETECT_FAILED: "Détection impossible", "Detection failed";
    MODELS_MISSING: "Les modèles de détection ne sont pas installés (Paramètres, Création).",
        "The detection models are not installed (Settings, Creation).";
    TAIL: "Queue (à vérifier)", "Tail (to check)";
    UNSURE: "pas sûr", "unsure";
    UNSURE_HELP: "La détection hésite : regarde la zone en couleur sur l'aperçu avant de l'animer.",
        "The detection hesitates: check the coloured zone on the preview before animating it.";
    ANIMATE_ZONE: "Animer", "Animate";
    MOODS: "Ambiances", "Moods";
    NO_LAYER: "Aucun effet pour l'instant. Choisis-en un à gauche, ou écris ce que tu veux sous l'aperçu.",
        "No effect yet. Pick one on the left, or write what you want below the preview.";
    OPACITY: "Présence", "Presence";
    SIGNAL_SHARE: "Part commandée", "Share driven";
    ZONE: "Zone", "Zone";
    ZONE_ALL: "Tout l'écran", "Whole screen";
    ZONE_NEW: "+ Nouvelle zone", "+ New zone";
    RESET: "Valeurs conseillées", "Recommended values";
    SURPRISE: "Surprends-moi", "Surprise me";
    DUPLICATE: "Dupliquer", "Duplicate";
    REMOVE: "Retirer", "Remove";
    MOVE_UP: "Monter", "Move up";
    MOVE_DOWN: "Descendre", "Move down";
    PIN: "Montrer dans « Mes réglages »", "Show in “My settings”";
    PIN_NONE: "Clique sur ☆ à côté d'un réglage pour le retrouver ici et dans la bibliothèque (clic droit, « Réglages rapides »).",
        "Click ☆ next to a setting to find it here and in the library (right click, “Quick settings”).";
    QUICK: "Réglages rapides…", "Quick settings…";
    ANIMATE_IMAGE: "Animer cette image…", "Animate this picture…";
    ZONES_HELP: "Une zone dit à l'effet où agir : le ciel, l'eau, un visage…",
        "A zone tells an effect where to act: the sky, the water, a face…";
    NEW_AREA: "+ Zone à peindre", "+ Area to paint";
    NEW_POINTS: "+ Points à placer", "+ Points to place";
    PAINT: "Peindre", "Paint";
    ERASE: "Gommer", "Erase";
    PLACE: "Placer", "Place";
    DONE: "Terminé", "Done";
    BRUSH: "Taille du pinceau", "Brush size";
    GROW: "Agrandir", "Grow";
    SHRINK: "Réduire", "Shrink";
    SOFTEN: "Adoucir", "Soften";
    INVERT: "Inverser", "Invert";
    CLEAR: "Vider", "Clear";
    POINT_SIZE: "Taille", "Size";
    POINT_RATIO: "Hauteur", "Height";
    POINTS_HELP: "Clique sur l'aperçu pour ajouter un point, glisse pour le déplacer, clic droit pour l'enlever.",
        "Click the preview to add a point, drag to move it, right click to remove it.";
    PAINT_HELP: "Peins sur l'aperçu. Molette : taille du pinceau. Clic droit : gomme.",
        "Paint on the preview. Wheel: brush size. Right click: eraser.";
    BACKGROUND: "Fond", "Background";
    BG_PICTURE: "Image", "Picture";
    BG_COLORS: "Dégradé", "Gradient";
    BG_WORLD: "Monde 3D", "3D world";
    CHANGE_PICTURE: "Changer d'image…", "Change picture…";
    ZOOM: "Zoom", "Zoom";
    FRAME: "Cadre", "Frame";
    FRAME_HELP: "Définition pour laquelle l'image est composée.", "Size the picture is composed for.";
    FRAME_OWN: "Image d'origine", "Original picture";
    FRAME_SCREEN: "Écran actuel", "Current screen";
    FRAME_NONE: "Suivre chaque écran", "Follow each screen";
    FRAME_TOOL: "Cadrer", "Reframe";
    FRAME_TOOL_HELP: "Déplacer l'image et changer sa taille dans le cadre.", "Move and resize the picture inside the frame.";
    FRAME_TOOL_HINT: "Glisse l'image pour la déplacer. Un coin ou la molette : l'agrandir ou la réduire.",
        "Drag the picture to move it. A corner or the wheel makes it bigger or smaller.";
    FRAME_FILL: "Remplir", "Fill";
    FRAME_WHOLE: "Image entière", "Whole picture";
    FRAME_NATURAL: "Taille réelle", "Actual size";
    FRAME_CENTER: "Centrer", "Centre";
    FRAME_ON_SCREEN: "Voir sur l'écran", "Show on screen";
    FRAME_ON_SCREEN_HELP: "Montre le résultat sur un écran de la forme du tien.", "Shows the result on a screen shaped like yours.";
    FRAME_OTHER_SHAPE: "Sur un écran d'une autre forme", "On a screen of another shape";
    FRAME_ALL: "Montrer tout le cadre", "Show the whole frame";
    FRAME_CROP: "Remplir l'écran", "Fill the screen";
    FRAME_AROUND: "Autour de l'image", "Around the picture";
    FRAME_BLUR: "Image floue", "Blurred picture";
    FRAME_COLOR: "Couleur", "Colour";
    FOCUS_X: "Cadrage horizontal", "Horizontal framing";
    FOCUS_Y: "Cadrage vertical", "Vertical framing";
    COLOR_TOP: "Haut", "Top";
    COLOR_BOTTOM: "Bas", "Bottom";
    CREDIT: "Origine de l'image", "Picture credit";
    CREDIT_AUTHOR: "Auteur", "Author";
    CREDIT_LICENSE: "Licence", "Licence";
    CREDIT_SOURCE: "Source", "Source";
    KEYS: "Touches qui font réagir la scène", "Keys the scene reacts to";
    KEYS_HELP: "Quatre au plus. Seules ces touches sont regardées, seulement quand le bureau est visible ; rien n'est enregistré.",
        "Four at most. Only these keys are watched, only while the desktop is visible; nothing is recorded.";
    KEY_ADD: "+ Touche", "+ Key";
    KEY_WAIT: "Appuie sur une touche…", "Press a key…";
    PLAY: "▶ Lecture", "▶ Play";
    PAUSE: "⏸ Pause", "⏸ Pause";
    COMPARE: "Sans effets", "Without effects";
    FAKE_MUSIC: "♪ Musique simulée", "♪ Simulated music";
    REQUEST_HINT: "Écris ce que tu veux : « pluie légère et lucioles vertes », « enlève la brume », « plus calme »…",
        "Write what you want: “light rain and green fireflies”, “remove the fog”, “calmer”…";
    REQUEST_GO: "Faire", "Do it";
    REQUEST_NOTHING: "Je n'ai pas reconnu d'effet. Essaie : pluie, neige, brume, étoiles, vagues, lucioles…",
        "No effect recognised. Try: rain, snow, fog, stars, waves, fireflies…";
    REQUEST_ADDED: "Fait", "Done";
    REQUEST_REMOVED: "retiré", "removed";
    REQUEST_ZONE: "à placer sur l'image", "to place on the picture";
    REQUEST_UNKNOWN: "non compris", "not understood";
    TOO_HEAVY: "Beaucoup d'effets : la qualité baissera toute seule sur un PC modeste.",
        "Many effects: quality will drop by itself on a modest PC.";
    SEARCH_TITLE: "Images libres", "Free pictures";
    SEARCH_ENABLE: "Activer la recherche", "Enable the search";
    SEARCH_HINT: "lac de montagne, chat, nuit étoilée…", "mountain lake, cat, starry night…";
    SEARCH_ALL: "Tous les sites", "All sites";
    SEARCH_GO: "Chercher", "Search";
    SEARCH_MORE: "Plus d'images", "More pictures";
    SEARCH_NOTHING: "Aucune image trouvée. Essaie avec moins de mots.", "No picture found. Try fewer words.";
    AI: "Assistant IA", "AI assistant";
    AI_HELP: "Écris ta demande au-dessus. L'IA reçoit la liste des effets et des zones, jamais ton image ni tes fichiers.",
        "Write your request above. The AI gets the list of effects and zones, never your picture or files.";
    AI_CUSTOM: "Autoriser un effet écrit par l'IA", "Allow an effect written by the AI";
    AI_CUSTOM_HELP: "Un effet ne peut que calculer une couleur : ni fichier, ni réseau, ni accès au PC. Il est contrôlé puis essayé à l'écart avant de s'afficher.",
        "An effect can only compute a colour: no file, no network, no access to the PC. It is checked, then tried apart before being shown.";
    AI_HERE: "Sur ce PC", "On this PC";
    AI_FIRST: "Premier modèle", "First model";
    AI_MODELS: "Voir les modèles", "List models";
    AI_ASK: "Demander", "Ask";
    AI_STOP: "Arrêter", "Stop";
    AI_OTHER: "Avec une autre IA (ChatGPT, Gemini, Claude…) : copie la demande, colle-la chez elle, puis colle sa réponse ici.",
        "With another AI (ChatGPT, Gemini, Claude…): copy the request, paste it there, then paste its answer here.";
    AI_COPY: "Copier la demande", "Copy the request";
    AI_COPIED: "copiée", "copied";
    AI_PASTE: "Réponse de l'IA", "AI answer";
    AI_APPLY: "Appliquer la réponse", "Apply the answer";
    AI_REFUSED: "Réponse refusée", "Answer refused";
    AI_DROPPED: "écarté", "left out";
    AI_TRIAL: "J'essaie l'effet à l'écart…", "Trying the effect apart…";
    AI_ABSENT: "L'assistant de ce PC ne répond pas", "The assistant on this PC does not answer";
    AI_NO_MODEL: "Aucun modèle installé dans cet assistant.", "No model installed in this assistant.";
    SET_TITLE: "Création", "Creation";
    SET_AUTO: "Chercher le décor et les personnages dès qu'une image est ouverte",
        "Look for scenery and characters as soon as a picture is opened";
    SET_MODELS_OK: "✔ Modèles de détection installés", "✔ Detection models installed";
    SET_MODELS_NONE: "Modèles de détection absents", "Detection models missing";
    SET_MODELS_DIR: "Dossier des modèles…", "Models folder…";
    SET_MODELS_LIST: "Modèles et licences", "Models and licences";
    SET_SEARCH: "Recherche d'images libres sur internet", "Free picture search on the internet";
    SET_SEARCH_HELP: "Coupée : 36Wallpapers n'ouvre aucune connexion. Activée : seuls les mots tapés partent vers le site choisi, quand tu cliques sur Chercher.",
        "Off: 36Wallpapers opens no connection. On: only the words you type are sent to the chosen site, when you click Search.";
    SET_ASSISTANT: "Assistant sur ce PC (Ollama ou LM Studio)", "Assistant on this PC (Ollama or LM Studio)";
    SET_ASSISTANT_HELP: "Seules les adresses de ce PC sont acceptées.", "Only addresses of this PC are accepted.";
    OPEN_FAILED: "Ce fichier ne peut pas être ouvert", "This file cannot be opened";
    PREVIEW_FAILED: "Aperçu impossible", "Preview unavailable";
}
