//! Catalogue des connecteurs : chaque effet branché dans l'appli, avec ses réglages.
//!
//! **Une seule déclaration** par effet : l'interface (curseurs, couleurs, listes), le format
//! de fichier, l'assemblage des shaders, les demandes écrites et la page
//! `docs/CONNECTEURS.md` en découlent. Un test refuse un effet sans shader, sans aide ou
//! absent de la documentation.

use wp_core::i18n::Language;

/// Texte dans les deux langues de l'appli.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label {
    pub fr: &'static str,
    pub en: &'static str,
}

impl Label {
    pub fn get(self, language: Language) -> &'static str {
        match language {
            Language::Fr => self.fr,
            Language::En => self.en,
        }
    }
}

const fn l(fr: &'static str, en: &'static str) -> Label {
    Label { fr, en }
}

/// Famille d'effets (rubriques de l'onglet Créer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Ce qui anime l'image elle-même : eau, nuages, flammes…
    Decor,
    /// Ce qui tombe, vole ou flotte devant l'image.
    Particles,
    Sky,
    Character,
    Sound,
    Interaction,
    Finish,
    /// Décors 3D calculés, sans image.
    World,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::Decor,
        Self::Particles,
        Self::Sky,
        Self::Character,
        Self::Sound,
        Self::Interaction,
        Self::Finish,
        Self::World,
    ];

    pub fn label(self) -> Label {
        match self {
            Self::Decor => l("Décor", "Scenery"),
            Self::Particles => l("Particules", "Particles"),
            Self::Sky => l("Ciel", "Sky"),
            Self::Character => l("Personnage", "Character"),
            Self::Sound => l("Musique", "Music"),
            Self::Interaction => l("Souris et clavier", "Mouse and keyboard"),
            Self::Finish => l("Finition", "Finishing"),
            Self::World => l("Mondes 3D", "3D worlds"),
        }
    }
}

/// Ce que représente une zone de l'image. Sert à relier la détection aux effets.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Sky,
    Water,
    Foliage,
    Fire,
    Windows,
    Person,
    Hair,
    Clothes,
    Animal,
    Candle,
    Lamp,
    Moon,
    Eyes,
    Face,
    Chest,
    Chimney,
    /// Zone dessinée à la main, sans sens particulier.
    Custom,
}

impl Subject {
    pub const ALL: [Self; 17] = [
        Self::Sky,
        Self::Water,
        Self::Foliage,
        Self::Fire,
        Self::Windows,
        Self::Person,
        Self::Hair,
        Self::Clothes,
        Self::Animal,
        Self::Candle,
        Self::Lamp,
        Self::Moon,
        Self::Eyes,
        Self::Face,
        Self::Chest,
        Self::Chimney,
        Self::Custom,
    ];

    pub fn label(self) -> Label {
        match self {
            Self::Sky => l("Ciel", "Sky"),
            Self::Water => l("Eau", "Water"),
            Self::Foliage => l("Végétation", "Foliage"),
            Self::Fire => l("Feu", "Fire"),
            Self::Windows => l("Fenêtres", "Windows"),
            Self::Person => l("Personnage", "Character"),
            Self::Hair => l("Cheveux", "Hair"),
            Self::Clothes => l("Vêtements", "Clothes"),
            Self::Animal => l("Animal", "Animal"),
            Self::Candle => l("Bougies", "Candles"),
            Self::Lamp => l("Lampes", "Lamps"),
            Self::Moon => l("Lune ou soleil", "Moon or sun"),
            Self::Eyes => l("Yeux", "Eyes"),
            Self::Face => l("Visage", "Face"),
            Self::Chest => l("Poitrine", "Chest"),
            Self::Chimney => l("Cheminée", "Chimney"),
            Self::Custom => l("Zone libre", "Free area"),
        }
    }

    /// Vrai pour ce qui se repère par des points (yeux, lampes), faux pour une surface.
    pub fn is_points(self) -> bool {
        matches!(
            self,
            Self::Candle
                | Self::Lamp
                | Self::Moon
                | Self::Eyes
                | Self::Face
                | Self::Chest
                | Self::Chimney
        )
    }
}

/// Où un effet s'applique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Tout l'écran, sans zone.
    Screen,
    /// Une surface (peinte ou détectée) ; tout l'écran si aucune n'est choisie.
    /// La liste donne les sujets qui conviennent, du meilleur au moins bon.
    Area(&'static [Subject]),
    /// Un ou plusieurs points (lampe, œil…).
    Points(&'static [Subject]),
}

impl Target {
    pub fn subjects(self) -> &'static [Subject] {
        match self {
            Self::Screen => &[],
            Self::Area(s) | Self::Points(s) => s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Slider {
        min: f32,
        max: f32,
        default: f32,
    },
    Color([f32; 3]),
    Choice {
        options: &'static [Label],
        default: usize,
    },
}

/// Un réglage d'effet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Param {
    /// Identifiant dans les fichiers. `speed` est à part : il règle l'horloge de l'effet,
    /// pour qu'un changement de vitesse ne fasse rien sauter.
    pub id: &'static str,
    pub name: Label,
    pub kind: Kind,
}

/// Réglage qui commande l'horloge de l'effet au lieu du shader.
pub const SPEED: &str = "speed";

/// Un connecteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    /// Identifiant dans les fichiers, et préfixe des fonctions du shader.
    pub id: &'static str,
    pub name: Label,
    pub help: Label,
    pub group: Group,
    pub target: Target,
    /// Déforme l'image (`<id>_warp`).
    pub warp: bool,
    /// Change la couleur (`<id>_color`).
    pub color: bool,
    pub params: &'static [Param],
    /// Mots des demandes écrites, sans accents, séparés par des espaces.
    pub words: &'static str,
}

impl Effect {
    pub fn param(&self, id: &str) -> Option<&'static Param> {
        self.params.iter().find(|p| p.id == id)
    }

    pub fn is_world(&self) -> bool {
        self.group == Group::World
    }

    /// L'effet a besoin d'écouter le son du PC.
    pub fn needs_sound(&self) -> bool {
        self.group == Group::Sound || self.param("music").is_some()
    }

    /// L'effet suit la souris.
    pub fn needs_mouse(&self) -> bool {
        self.is_world()
            || matches!(
                self.id,
                "parallax" | "relief" | "ripple" | "trail" | "torch" | "gaze" | "head"
            )
    }

    /// Marge d'image nécessaire sur les bords pour que le mouvement ne les montre pas.
    pub fn margin(&self) -> f32 {
        match self.id {
            "parallax" => 0.020,
            "relief" => 0.016,
            "camera" => 0.034,
            "hover" | "pulse" => 0.004,
            _ => 0.0,
        }
    }
}

const fn slider(
    id: &'static str,
    fr: &'static str,
    en: &'static str,
    min: f32,
    max: f32,
    default: f32,
) -> Param {
    Param {
        id,
        name: l(fr, en),
        kind: Kind::Slider { min, max, default },
    }
}

const fn color(id: &'static str, fr: &'static str, en: &'static str, rgb: u32) -> Param {
    #[allow(clippy::cast_precision_loss, clippy::cast_lossless)]
    let c = [
        ((rgb >> 16) & 255) as f32 / 255.0,
        ((rgb >> 8) & 255) as f32 / 255.0,
        (rgb & 255) as f32 / 255.0,
    ];
    Param {
        id,
        name: l(fr, en),
        kind: Kind::Color(c),
    }
}

const fn choice(
    id: &'static str,
    fr: &'static str,
    en: &'static str,
    options: &'static [Label],
) -> Param {
    Param {
        id,
        name: l(fr, en),
        kind: Kind::Choice {
            options,
            default: 0,
        },
    }
}

const fn strength(max: f32, default: f32) -> Param {
    slider("strength", "Force", "Strength", 0.0, max, default)
}
const fn amount(default: f32) -> Param {
    slider("amount", "Quantité", "Amount", 0.0, 1.0, default)
}
const fn size(default: f32) -> Param {
    slider("size", "Taille", "Size", 0.4, 2.5, default)
}
const fn speed() -> Param {
    slider(SPEED, "Vitesse", "Speed", 0.1, 3.0, 1.0)
}
const fn wind(default: f32) -> Param {
    slider("wind", "Vent", "Wind", -1.0, 1.0, default)
}
const fn music(default: f32) -> Param {
    slider(
        "music",
        "Suit la musique",
        "Follows music",
        0.0,
        1.0,
        default,
    )
}
const fn tint(rgb: u32) -> Param {
    color("tint", "Couleur", "Color", rgb)
}

const ANY: &[Subject] = &[Subject::Custom];
const SKY: &[Subject] = &[Subject::Sky, Subject::Custom];

macro_rules! effect {
    ($id:literal, $group:ident, $target:expr, $how:ident, $fr:literal / $en:literal,
     $help_fr:literal / $help_en:literal, $words:literal, [$($p:expr),* $(,)?]) => {
        Effect {
            id: $id,
            name: l($fr, $en),
            help: l($help_fr, $help_en),
            group: Group::$group,
            target: $target,
            warp: how::$how.0,
            color: how::$how.1,
            params: &[$($p),*],
            words: $words,
        }
    };
}

/// (déforme, colore)
#[allow(non_upper_case_globals)]
mod how {
    pub const warp: (bool, bool) = (true, false);
    pub const color: (bool, bool) = (false, true);
    pub const both: (bool, bool) = (true, true);
    pub const world: (bool, bool) = (false, false);
}

use Target::{Area, Points, Screen};

/// Tous les connecteurs, dans l'ordre d'affichage.
pub static EFFECTS: &[Effect] = &[
    // --- Décor ---------------------------------------------------------------------------
    effect!(
        "water",
        Decor,
        Area(&[Subject::Water, Subject::Custom]),
        both,
        "Eau vivante" / "Living water",
        "Vagues et reflets sur l'eau de l'image ; la rive ne bouge pas."
            / "Waves and glints on the water of the picture; the shore stays still.",
        "eau vague vagues mer ocean lac riviere fleuve onde cascade water waves sea lake river",
        [
            strength(2.0, 1.0),
            slider("scale", "Finesse", "Fineness", 0.4, 2.5, 1.0),
            speed()
        ]
    ),
    effect!(
        "clouds",
        Decor,
        Area(&[Subject::Sky, Subject::Custom]),
        color,
        "Nuages qui dérivent" / "Drifting clouds",
        "Les nuages peints avancent dans le ciel et passent derrière les montagnes."
            / "The painted clouds move across the sky and pass behind the mountains.",
        "nuage nuages nuageux derive cloud clouds cloudy",
        [
            strength(2.0, 1.0),
            speed(),
            slider("direction", "Direction", "Direction", -1.0, 1.0, 1.0)
        ]
    ),
    effect!(
        "fire",
        Decor,
        Area(&[Subject::Fire, Subject::Custom]),
        both,
        "Feu" / "Fire",
        "Les flammes de l'image dansent, éclairent autour et lâchent des étincelles."
            / "The flames of the picture dance, light the surroundings and throw sparks.",
        "feu flamme flammes brasier foyer camp fire flame flames campfire",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "candle",
        Decor,
        Points(&[Subject::Candle, Subject::Custom]),
        color,
        "Bougies" / "Candles",
        "Lueur qui vacille autour de chaque bougie." / "Flickering glow around each candle.",
        "bougie bougies chandelle cierge lanterne candle candles lantern",
        [strength(2.0, 1.0), speed(), tint(0xFF_A6_4D)]
    ),
    effect!(
        "lamp",
        Decor,
        Points(&[Subject::Lamp, Subject::Custom]),
        color,
        "Lampes" / "Lamps",
        "Halo doux autour de chaque lampe, avec un faux contact si on veut."
            / "Soft halo around each lamp, with a faulty flicker if wanted.",
        "lampe lampes lampadaire neon neons ampoule lumieres lamp lamps streetlight",
        [
            strength(2.0, 1.0),
            slider("flicker", "Faux contact", "Flicker", 0.0, 1.0, 0.15),
            tint(0xFF_D9_A0)
        ]
    ),
    effect!(
        "moon",
        Decor,
        Points(&[Subject::Moon, Subject::Custom]),
        color,
        "Halo de lune" / "Moon halo",
        "Halo qui respire autour de la lune ou du soleil."
            / "Breathing halo around the moon or the sun.",
        "lune pleine halo soleil moon moonlight sun",
        [strength(2.0, 1.0), tint(0xCF_DD_FF)]
    ),
    effect!(
        "windows",
        Decor,
        Area(&[Subject::Windows, Subject::Custom]),
        color,
        "Fenêtres allumées" / "Lit windows",
        "Les lumières d'une ville changent, chacune à son rythme."
            / "City lights change, each at its own pace.",
        "fenetre fenetres immeuble immeubles window windows building buildings",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "smoke",
        Decor,
        Points(&[Subject::Chimney, Subject::Custom]),
        color,
        "Fumée" / "Smoke",
        "Fumée ou vapeur qui monte d'une cheminée ou d'une tasse."
            / "Smoke or steam rising from a chimney or a cup.",
        "fumee vapeur cheminee tasse cafe smoke steam chimney",
        [
            strength(2.0, 1.0),
            slider("height", "Hauteur", "Height", 0.3, 2.5, 1.0),
            tint(0xD8_D8_DE)
        ]
    ),
    effect!(
        "foliage",
        Decor,
        Area(&[Subject::Foliage, Subject::Custom]),
        warp,
        "Vent dans les feuilles" / "Wind in the leaves",
        "Arbres et herbes ondulent sous des rafales." / "Trees and grass sway in gusts.",
        "arbre arbres herbe herbes foret vegetation plante plantes feuillage tree trees grass forest foliage plant",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "rays",
        Decor,
        Points(&[Subject::Moon, Subject::Lamp, Subject::Custom]),
        color,
        "Rayons de lumière" / "Light rays",
        "Rayons qui partent d'un point et bougent lentement."
            / "Rays that start from a point and move slowly.",
        "rayon rayons ray rays godrays",
        [
            strength(2.0, 0.8),
            slider("spread", "Finesse", "Fineness", 0.4, 3.0, 1.0),
            tint(0xFF_EB_C2)
        ]
    ),
    effect!(
        "beacon",
        Decor,
        Points(&[Subject::Lamp, Subject::Custom]),
        color,
        "Phare" / "Lighthouse",
        "Faisceau qui tourne depuis un phare." / "Beam turning from a lighthouse.",
        "phare lighthouse beacon",
        [strength(2.0, 1.0), speed(), tint(0xFF_F0_CC)]
    ),
    // --- Particules ----------------------------------------------------------------------
    effect!(
        "rain",
        Particles,
        Area(ANY),
        color,
        "Pluie" / "Rain",
        "Pluie sur plusieurs plans, avec le vent." / "Rain on several planes, with wind.",
        "pluie pluvieux pluvieuse averse pleut rain rainy raining",
        [
            amount(0.55),
            speed(),
            wind(0.15),
            slider("length", "Longueur", "Length", 0.4, 2.0, 1.0)
        ]
    ),
    effect!(
        "glass_rain",
        Particles,
        Area(ANY),
        both,
        "Gouttes sur la vitre" / "Drops on the glass",
        "Gouttes qui glissent sur une vitre embuée." / "Drops sliding down a fogged glass.",
        "vitre gouttes goutte buee glass drops droplets",
        [
            amount(0.6),
            size(1.0),
            speed(),
            slider("fogged", "Buée", "Fog", 0.0, 1.0, 0.6)
        ]
    ),
    effect!(
        "snow",
        Particles,
        Area(ANY),
        color,
        "Neige" / "Snow",
        "Flocons sur six plans, flous de près." / "Snowflakes on six planes, blurred up close.",
        "neige neigeux neiger flocon flocons hiver snow snowy snowing winter",
        [amount(0.6), size(1.0), speed(), wind(0.15)]
    ),
    effect!(
        "fog",
        Particles,
        Area(ANY),
        color,
        "Brume" / "Fog",
        "Nappes de brume qui glissent, plus denses en bas."
            / "Drifting sheets of fog, denser at the bottom.",
        "brume brouillard brumeux fog foggy mist misty haze",
        [
            strength(1.5, 0.7),
            slider("height", "Hauteur", "Height", 0.1, 1.0, 0.6),
            speed(),
            tint(0xC9_D3_DF)
        ]
    ),
    effect!(
        "fireflies",
        Particles,
        Area(ANY),
        color,
        "Lucioles" / "Fireflies",
        "Petites lumières qui flottent et clignotent doucement."
            / "Small lights floating and blinking softly.",
        "luciole lucioles firefly fireflies",
        [amount(0.5), size(1.0), speed(), tint(0xE6_FF_73)]
    ),
    effect!(
        "dust",
        Particles,
        Area(ANY),
        color,
        "Poussière lumineuse" / "Glowing dust",
        "Grains de lumière qui flottent dans l'air." / "Grains of light floating in the air.",
        "poussiere poussieres grains particules particule dust particles magie magique magic",
        [amount(0.5), size(1.0), speed(), tint(0xFF_EC_C4)]
    ),
    effect!(
        "petals",
        Particles,
        Area(ANY),
        color,
        "Pétales" / "Petals",
        "Pétales de cerisier qui tourbillonnent." / "Swirling cherry petals.",
        "petale petales cerisier sakura printemps petal petals blossom spring",
        [
            amount(0.5),
            size(1.0),
            speed(),
            wind(0.35),
            tint(0xFF_C2_D6)
        ]
    ),
    effect!(
        "leaves",
        Particles,
        Area(ANY),
        color,
        "Feuilles d'automne" / "Autumn leaves",
        "Feuilles mortes emportées par le vent." / "Dead leaves carried by the wind.",
        "feuille feuilles automne leaf leaves autumn",
        [
            amount(0.5),
            size(1.0),
            speed(),
            wind(0.45),
            tint(0xE0_85_2B)
        ]
    ),
    effect!(
        "feathers",
        Particles,
        Area(ANY),
        color,
        "Plumes" / "Feathers",
        "Plumes qui descendent en se balançant." / "Feathers rocking down.",
        "plume plumes ange feather feathers angel",
        [amount(0.4), size(1.0), speed(), tint(0xF7_F7_FF)]
    ),
    effect!(
        "bubbles",
        Particles,
        Area(&[Subject::Water, Subject::Custom]),
        color,
        "Bulles" / "Bubbles",
        "Bulles de savon irisées qui montent." / "Iridescent soap bubbles rising.",
        "bulle bulles savon bubble bubbles soap",
        [amount(0.4), size(1.0), speed()]
    ),
    effect!(
        "sparks",
        Particles,
        Area(ANY),
        color,
        "Étincelles" / "Sparks",
        "Braises qui montent et s'éteignent." / "Embers rising and dying out.",
        "etincelle etincelles braise braises escarbille spark sparks ember embers",
        [amount(0.5), size(1.0), speed(), tint(0xFF_7A_26)]
    ),
    effect!(
        "butterflies",
        Particles,
        Area(ANY),
        color,
        "Papillons" / "Butterflies",
        "Papillons qui volettent, une dizaine au plus." / "Fluttering butterflies, ten at most.",
        "papillon papillons butterfly butterflies",
        [amount(0.4), size(1.0), speed(), tint(0x59_A6_F2)]
    ),
    effect!(
        "confetti",
        Particles,
        Area(ANY),
        color,
        "Confettis" / "Confetti",
        "Confettis de toutes les couleurs." / "Confetti of every color.",
        "confetti confettis fete anniversaire party birthday",
        [amount(0.5), size(1.0), speed()]
    ),
    effect!(
        "hearts",
        Particles,
        Area(ANY),
        color,
        "Cœurs" / "Hearts",
        "Cœurs qui montent en battant." / "Beating hearts rising.",
        "coeur coeurs amour romantique heart hearts love romantic",
        [amount(0.4), size(1.0), speed(), tint(0xFF_4D_73)]
    ),
    effect!(
        "birds",
        Particles,
        Area(SKY),
        color,
        "Oiseaux" / "Birds",
        "Trois petits vols d'oiseaux au loin." / "Three small flocks in the distance.",
        "oiseau oiseaux mouette mouettes corbeau bird birds seagull",
        [amount(0.5), size(1.0), speed(), tint(0x1A_1C_24)]
    ),
    // --- Ciel ----------------------------------------------------------------------------
    effect!(
        "stars",
        Sky,
        Area(SKY),
        color,
        "Étoiles" / "Stars",
        "Les étoiles peintes scintillent, d'autres s'ajoutent."
            / "Painted stars twinkle and others are added.",
        "etoile etoiles etoile scintille star stars starry twinkle",
        [strength(2.0, 1.0), amount(0.5), tint(0xE6_EE_FF)]
    ),
    effect!(
        "meteors",
        Sky,
        Area(SKY),
        color,
        "Étoiles filantes" / "Shooting stars",
        "Une étoile filante de temps en temps, ou une pluie."
            / "A shooting star now and then, or a shower.",
        "filante filantes meteore meteores comete meteor meteors shooting comet",
        [amount(0.4), speed(), tint(0xB8_D6_FF)]
    ),
    effect!(
        "aurora",
        Sky,
        Area(SKY),
        color,
        "Aurore boréale" / "Aurora",
        "Rideaux de lumière qui ondulent." / "Waving curtains of light.",
        "aurore aurores boreale polaire aurora borealis northern",
        [
            strength(2.0, 1.0),
            speed(),
            slider("height", "Hauteur", "Height", 0.4, 2.0, 1.0),
            color("low", "Bas du rideau", "Bottom color", 0x33_F2_8C),
            color("high", "Haut du rideau", "Top color", 0x8C_4D_F2)
        ]
    ),
    effect!(
        "rainbow",
        Sky,
        Area(SKY),
        color,
        "Arc-en-ciel" / "Rainbow",
        "Arc double qui apparaît et s'estompe." / "Double arc fading in and out.",
        "arc arcenciel rainbow",
        [
            strength(2.0, 1.0),
            slider("size", "Taille", "Size", 0.5, 1.8, 1.0),
            slider("position", "Position", "Position", 0.0, 1.0, 0.5)
        ]
    ),
    effect!(
        "lightning",
        Sky,
        Area(SKY),
        color,
        "Éclairs" / "Lightning",
        "Éclairs espacés d'au moins une seconde et demie, jamais de clignotement rapide."
            / "Flashes at least a second and a half apart, never fast blinking.",
        "eclair eclairs orage orageux foudre tonnerre tempete lightning storm stormy thunder",
        [
            strength(2.0, 1.0),
            slider("rate", "Fréquence", "Rate", 0.05, 1.0, 0.35),
            tint(0xC7_D1_FF)
        ]
    ),
    // --- Personnage ----------------------------------------------------------------------
    effect!(
        "breath",
        Character,
        Points(&[Subject::Chest, Subject::Animal, Subject::Custom]),
        warp,
        "Respiration" / "Breathing",
        "La poitrine se soulève. Marche aussi sur un animal couché."
            / "The chest rises. Also works on a resting animal.",
        "respire respiration respirer poitrine breath breathe breathing",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "blink",
        Character,
        Points(&[Subject::Eyes]),
        color,
        "Clignement des yeux" / "Blinking",
        "Les paupières se ferment par moments, parfois deux fois de suite."
            / "The eyelids close now and then, sometimes twice.",
        "cligne clignement cligner paupiere paupieres yeux blink blinking eyelids",
        [
            strength(1.0, 1.0),
            slider("rate", "Fréquence", "Rate", 0.3, 2.5, 1.0)
        ]
    ),
    effect!(
        "gaze",
        Character,
        Points(&[Subject::Eyes]),
        warp,
        "Regard" / "Gaze",
        "Les yeux suivent le curseur ; sans souris, ils se promènent."
            / "The eyes follow the cursor; without a mouse they wander.",
        "regard regarde suit curseur gaze look looking eyes",
        [strength(2.0, 1.0)]
    ),
    effect!(
        "head",
        Character,
        Points(&[Subject::Face, Subject::Custom]),
        warp,
        "Mouvement de tête" / "Head movement",
        "La tête se balance à peine et se tourne vers le curseur."
            / "The head sways slightly and turns to the cursor.",
        "tete visage head face",
        [
            strength(2.0, 1.0),
            slider("follow", "Suit le curseur", "Follows cursor", 0.0, 1.0, 0.5),
            speed()
        ]
    ),
    effect!(
        "hair",
        Character,
        Area(&[Subject::Hair, Subject::Custom]),
        warp,
        "Cheveux au vent" / "Hair in the wind",
        "Les mèches ondulent." / "The locks sway.",
        "cheveu cheveux chevelure crin fourrure hair fur",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "cloth",
        Character,
        Area(&[Subject::Clothes, Subject::Custom]),
        warp,
        "Vêtements au vent" / "Clothes in the wind",
        "Les plis d'une robe, d'une cape ou d'un drapeau bougent."
            / "The folds of a dress, a cape or a flag move.",
        "vetement vetements robe cape drapeau tissu rideau cloth clothes dress flag",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "limb",
        Character,
        Points(&[Subject::Custom]),
        warp,
        "Queue, bras ou oreille" / "Tail, arm or ear",
        "Se balance autour du point posé sur l'articulation."
            / "Swings around the point placed on the joint.",
        "queue bras oreille oreilles aile tail arm ear wing",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "hover",
        Character,
        Area(&[Subject::Person, Subject::Animal, Subject::Custom]),
        warp,
        "Lévitation" / "Hovering",
        "Le sujet entier flotte doucement." / "The whole subject floats gently.",
        "flotte flotter levitation levite hover float floating levitate",
        [strength(2.0, 1.0), speed()]
    ),
    // --- Musique -------------------------------------------------------------------------
    effect!(
        "spectrum",
        Sound,
        Screen,
        color,
        "Barres du spectre" / "Spectrum bars",
        "Les barres suivent la musique que joue le PC."
            / "The bars follow the music the PC is playing.",
        "spectre barres barre egaliseur equaliseur musique spectrum bars equalizer music",
        [
            strength(1.0, 0.9),
            slider("height", "Hauteur", "Height", 0.1, 1.5, 0.6),
            slider(
                "count",
                "Nombre de barres",
                "Number of bars",
                12.0,
                128.0,
                64.0
            ),
            choice(
                "place",
                "Place",
                "Position",
                &[
                    l("En bas", "Bottom"),
                    l("En haut", "Top"),
                    l("Au milieu", "Middle")
                ]
            ),
            color("low", "Couleur du bas", "Bottom color", 0x33_99_FF),
            color("high", "Couleur du haut", "Top color", 0xFF_4D_BF)
        ]
    ),
    effect!(
        "ring",
        Sound,
        Points(&[Subject::Moon, Subject::Custom]),
        color,
        "Cercle du spectre" / "Spectrum ring",
        "Le spectre fait le tour d'un point : lune, logo, tête."
            / "The spectrum goes round a point: moon, logo, head.",
        "cercle anneau circle ring",
        [
            strength(1.0, 0.9),
            color("low", "Couleur du centre", "Inner color", 0x66_D9_FF),
            color("high", "Couleur du bord", "Outer color", 0xD9_66_FF)
        ]
    ),
    effect!(
        "wave",
        Sound,
        Screen,
        color,
        "Ondes sonores" / "Sound waves",
        "Trois lignes lumineuses qui ondulent avec le son."
            / "Three glowing lines waving with the sound.",
        "ligne lignes sonore sonores oscilloscope soundwave",
        [
            strength(2.0, 1.0),
            slider("height", "Hauteur", "Height", 0.2, 2.0, 1.0),
            slider("position", "Position", "Position", 0.0, 1.0, 0.7),
            speed(),
            tint(0x66_E0_FF)
        ]
    ),
    effect!(
        "pulse",
        Sound,
        Screen,
        warp,
        "Image qui bat" / "Beating picture",
        "L'image se rapproche à chaque battement." / "The picture moves closer on each beat.",
        "bat battement battements rythme pulse beat beating",
        [strength(2.0, 1.0)]
    ),
    effect!(
        "glow",
        Sound,
        Screen,
        color,
        "Bords lumineux" / "Glowing edges",
        "Les côtés s'allument avec les graves, le bas avec les aigus."
            / "The sides light up with the bass, the bottom with the treble.",
        "bords ambilight edges",
        [
            strength(2.0, 0.8),
            color("low", "Graves", "Bass", 0xFF_40_80),
            color("high", "Aigus", "Treble", 0x40_BF_FF)
        ]
    ),
    effect!(
        "shockwave",
        Sound,
        Points(&[Subject::Custom]),
        warp,
        "Onde de choc" / "Shockwave",
        "Une onde part du point à chaque battement." / "A wave leaves the point on each beat.",
        "choc shockwave",
        [strength(2.0, 1.0)]
    ),
    // --- Souris et clavier ---------------------------------------------------------------
    effect!(
        "parallax",
        Interaction,
        Screen,
        warp,
        "Glissement avec la souris" / "Mouse shift",
        "Toute l'image glisse légèrement avec le curseur."
            / "The whole picture shifts slightly with the cursor.",
        "parallaxe glisse parallax",
        [strength(2.0, 1.0)]
    ),
    effect!(
        "relief",
        Interaction,
        Area(&[Subject::Person, Subject::Animal, Subject::Custom]),
        warp,
        "Relief 3D" / "3D relief",
        "Le premier plan bouge plus que le fond : l'image prend du relief."
            / "The foreground moves more than the background: the picture gains depth.",
        "relief profondeur 3d depth",
        [
            strength(2.0, 1.0),
            slider("sway", "Bouge seul", "Moves by itself", 0.0, 2.0, 0.6),
            speed()
        ]
    ),
    effect!(
        "camera",
        Interaction,
        Screen,
        warp,
        "Mouvement de caméra" / "Camera movement",
        "Zoom lent, panoramique ou flottement." / "Slow zoom, pan or drift.",
        "camera zoom panoramique travelling pan",
        [
            strength(2.0, 1.0),
            choice(
                "kind",
                "Mouvement",
                "Movement",
                &[
                    l("Zoom lent", "Slow zoom"),
                    l("Panoramique", "Pan"),
                    l("Flottement", "Drift")
                ]
            ),
            speed()
        ]
    ),
    effect!(
        "ripple",
        Interaction,
        Screen,
        warp,
        "Ronds dans l'eau au clic" / "Water ripples on click",
        "Un clic sur le bureau fait une onde." / "A click on the desktop makes a ripple.",
        "clic clics rond ronds click ripple ripples",
        [strength(2.0, 1.0), size(1.0)]
    ),
    effect!(
        "trail",
        Interaction,
        Screen,
        color,
        "Lumière du curseur" / "Cursor light",
        "Une lueur et des poussières suivent la souris." / "A glow and dust follow the mouse.",
        "souris trainee mouse trail cursor",
        [strength(2.0, 1.0), size(1.0), tint(0x99_D9_FF)]
    ),
    effect!(
        "torch",
        Interaction,
        Screen,
        color,
        "Lampe torche" / "Flashlight",
        "Tout est sombre sauf autour du curseur." / "All is dark except around the cursor.",
        "torche sombre flashlight torch",
        [strength(1.0, 0.8), size(1.0)]
    ),
    effect!(
        "keywave",
        Interaction,
        Screen,
        color,
        "Ondes des touches" / "Key waves",
        "Une onde de lumière par frappe, pour les quatre touches choisies dans la scène. Rien n'est enregistré."
            / "A light wave per keystroke, for the four keys chosen in the scene. Nothing is recorded.",
        "touche touches clavier key keys keyboard",
        [strength(2.0, 1.0), size(1.0), tint(0x80_BF_FF)]
    ),
    // --- Finition ------------------------------------------------------------------------
    effect!(
        "heat",
        Finish,
        Area(&[Subject::Fire, Subject::Custom]),
        warp,
        "Air chaud" / "Heat haze",
        "L'air tremble comme au-dessus d'une route en été."
            / "The air shimmers as above a summer road.",
        "chaleur chaud canicule heat hot",
        [strength(2.0, 1.0), speed()]
    ),
    effect!(
        "bloom",
        Finish,
        Screen,
        color,
        "Halo des lumières" / "Bloom",
        "Les parties claires débordent un peu." / "Bright parts spill over a little.",
        "bloom eclat",
        [
            strength(2.0, 0.7),
            slider("threshold", "Seuil", "Threshold", 0.2, 0.95, 0.6)
        ]
    ),
    effect!(
        "colors",
        Finish,
        Screen,
        color,
        "Couleurs" / "Colors",
        "Luminosité, contraste, saturation et chaleur."
            / "Brightness, contrast, saturation and warmth.",
        "couleur couleurs contraste saturation color colors contrast",
        [
            slider("light", "Luminosité", "Brightness", 0.4, 1.6, 1.0),
            slider("contrast", "Contraste", "Contrast", 0.5, 1.6, 1.05),
            slider("saturation", "Saturation", "Saturation", 0.0, 2.0, 1.1),
            slider("warmth", "Chaleur", "Warmth", -1.0, 1.0, 0.0)
        ]
    ),
    effect!(
        "daylight",
        Finish,
        Screen,
        color,
        "Heure du jour" / "Time of day",
        "L'image suit l'heure du PC : nuit bleutée, lever et coucher dorés."
            / "The picture follows the PC clock: blue night, golden sunrise and sunset.",
        "heure journee jour nuit coucher lever daylight night sunset sunrise",
        [strength(1.0, 0.8)]
    ),
    effect!(
        "vignette",
        Finish,
        Screen,
        color,
        "Vignette" / "Vignette",
        "Assombrit les bords." / "Darkens the edges.",
        "vignette vignettage",
        [
            strength(1.0, 0.5),
            slider("size", "Taille", "Size", 0.5, 1.8, 1.0)
        ]
    ),
    effect!(
        "grain",
        Finish,
        Screen,
        color,
        "Grain de film" / "Film grain",
        "Grain discret qui change plusieurs fois par seconde."
            / "Subtle grain changing several times a second.",
        "grain pellicule film",
        [strength(2.0, 0.7)]
    ),
    effect!(
        "screen",
        Finish,
        Screen,
        color,
        "Vieil écran" / "Old screen",
        "Lignes et couleurs d'un écran à tube." / "Lines and colors of a tube screen.",
        "retro vhs cathodique crt",
        [strength(1.0, 0.7)]
    ),
    // --- Mondes 3D -----------------------------------------------------------------------
    effect!(
        "nebula",
        World,
        Screen,
        world,
        "Encre fluide" / "Fluid ink",
        "Volutes de couleur qui se mélangent sans fin." / "Endless blending swirls of color.",
        "encre fluide abstrait volute nebuleuse ink fluid abstract nebula",
        [
            slider("scale", "Finesse", "Fineness", 0.4, 2.5, 1.0),
            music(0.5),
            speed(),
            color("a", "Couleur 1", "Color 1", 0x0A_14_3D),
            color("b", "Couleur 2", "Color 2", 0x1F_8C_BF),
            color("d", "Couleur 3", "Color 3", 0xF2_66_8C)
        ]
    ),
    effect!(
        "space",
        World,
        Screen,
        world,
        "Voyage spatial" / "Space travel",
        "On avance parmi les étoiles, plus vite sur les battements."
            / "Moving among the stars, faster on the beats.",
        "espace galaxie univers cosmos space galaxy universe",
        [
            amount(0.6),
            music(0.5),
            speed(),
            tint(0xBF_D9_FF),
            color("cloud", "Nébuleuse", "Nebula", 0x59_26_8C)
        ]
    ),
    effect!(
        "valley",
        World,
        Screen,
        world,
        "Vallée néon" / "Neon valley",
        "Relief 3D en grille sous un soleil rayé ; les montagnes suivent le spectre."
            / "3D wireframe hills under a striped sun; the mountains follow the spectrum.",
        "vallee synthwave montagne montagnes grille valley mountains grid outrun",
        [
            slider("height", "Relief", "Relief", 0.2, 2.0, 1.0),
            music(0.5),
            speed(),
            color("line", "Lignes", "Lines", 0xFF_33_BF),
            color("sky", "Ciel", "Sky", 0x33_14_66),
            color("sun", "Soleil", "Sun", 0xFF_BF_40)
        ]
    ),
    effect!(
        "ocean",
        World,
        Screen,
        world,
        "Océan" / "Ocean",
        "Mer en 3D sous la lune, avec ses reflets." / "3D sea under the moon, with its glints.",
        "ocean large ocean seascape",
        [
            slider("waves", "Vagues", "Waves", 0.2, 2.0, 1.0),
            music(0.3),
            speed(),
            color("water", "Eau", "Water", 0x0D_40_59),
            color("sky", "Ciel", "Sky", 0x2E_4A_7A),
            color("light", "Astre", "Moon or sun", 0xFF_F0_D1)
        ]
    ),
    effect!(
        "tunnel",
        World,
        Screen,
        world,
        "Tunnel" / "Tunnel",
        "Couloir de panneaux lumineux qui réagissent au son."
            / "Corridor of glowing panels reacting to sound.",
        "tunnel couloir vortex",
        [
            slider("twist", "Torsion", "Twist", -2.0, 2.0, 0.8),
            music(0.6),
            speed(),
            color("a", "Couleur 1", "Color 1", 0x33_CC_FF),
            color("b", "Couleur 2", "Color 2", 0xBF_40_FF)
        ]
    ),
    effect!(
        "city",
        World,
        Screen,
        world,
        "Ville la nuit" / "Night city",
        "Immeubles sur quatre plans ; des fenêtres s'allument, d'autres suivent la musique."
            / "Buildings on four planes; windows light up, some follow the music.",
        "ville gratte-ciel metropole city skyline skyscraper",
        [
            slider("amount", "Fenêtres allumées", "Lit windows", 0.0, 1.0, 0.6),
            music(0.4),
            speed(),
            color("sky", "Ciel", "Sky", 0x1A_21_4D),
            color("glow", "Horizon", "Horizon", 0xE6_66_73),
            color("windows", "Fenêtres", "Windows", 0xFF_D1_85)
        ]
    ),
];

/// Le connecteur `id`.
pub fn effect(id: &str) -> Option<&'static Effect> {
    EFFECTS.iter().find(|e| e.id == id)
}

/// Page de documentation des connecteurs (`docs/CONNECTEURS.md`), produite d'ici.
pub fn documentation() -> String {
    use std::fmt::Write as _;
    let mut out = String::from(
        "# Connecteurs de création\n\n\
         > Page produite par `wp-scene` à partir du catalogue. Ne pas la modifier à la main :\n\
         > `cargo run -p wp-scene --example documentation`.\n\n\
         Un connecteur est un effet branché dans l'onglet *Créer*. Chacun a une case pour l'allumer, une \
         opacité, un lien facultatif avec la musique ou la souris, et les réglages ci-dessous. Tous sont calculés \
         par 36Wallpapers sur la carte graphique, sans modèle d'IA ni programme extérieur.\n",
    );
    for group in Group::ALL {
        let _ = write!(
            out,
            "\n## {}\n\n| Effet | Identifiant | Où | Réglages |\n|---|---|---|---|\n",
            group.label().fr
        );
        for e in EFFECTS.iter().filter(|e| e.group == group) {
            let place = match e.target {
                Target::Screen => "tout l'écran".to_owned(),
                Target::Area(s) => format!("zone ({})", subjects(s)),
                Target::Points(s) => format!("points ({})", subjects(s)),
            };
            let params: Vec<String> = e
                .params
                .iter()
                .map(|p| match p.kind {
                    Kind::Slider { min, max, default } => {
                        format!("{} `{}` {min} à {max} ({default})", p.name.fr, p.id)
                    }
                    Kind::Color(c) => {
                        format!("{} `{}` ({})", p.name.fr, p.id, crate::scene::hex(c))
                    }
                    Kind::Choice { options, .. } => format!(
                        "{} `{}` : {}",
                        p.name.fr,
                        p.id,
                        options.iter().map(|o| o.fr).collect::<Vec<_>>().join(", ")
                    ),
                })
                .collect();
            let _ = writeln!(
                out,
                "| **{}** — {} | `{}` | {place} | {} |",
                e.name.fr,
                e.help.fr,
                e.id,
                params.join("<br>")
            );
        }
    }
    out
}

fn subjects(list: &[Subject]) -> String {
    list.iter()
        .map(|s| s.label().fr.to_lowercase())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn identifiers_are_unique_and_complete() {
        let mut seen = HashSet::new();
        for e in EFFECTS {
            assert!(seen.insert(e.id), "{} en double", e.id);
            assert!(
                !e.help.fr.is_empty() && !e.help.en.is_empty(),
                "{} sans aide",
                e.id
            );
            assert!(!e.words.is_empty(), "{} sans mot-clé", e.id);
            assert!(!e.params.is_empty(), "{} sans réglage", e.id);
            assert_eq!(e.is_world(), !e.warp && !e.color, "{}", e.id);
            let ids: HashSet<_> = e.params.iter().map(|p| p.id).collect();
            assert_eq!(ids.len(), e.params.len(), "{} : réglage en double", e.id);
        }
    }

    #[test]
    fn defaults_are_inside_bounds() {
        for e in EFFECTS {
            for p in e.params {
                match p.kind {
                    Kind::Slider { min, max, default } => {
                        assert!(
                            min < max && (min..=max).contains(&default),
                            "{}.{}",
                            e.id,
                            p.id
                        );
                    }
                    Kind::Choice { options, default } => assert!(default < options.len()),
                    Kind::Color(_) => {}
                }
            }
        }
    }

    #[test]
    fn documentation_is_up_to_date() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/CONNECTEURS.md");
        let on_disk = std::fs::read_to_string(path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            on_disk == documentation(),
            "docs/CONNECTEURS.md n'est plus à jour : cargo run -p wp-scene --example documentation"
        );
    }
}
