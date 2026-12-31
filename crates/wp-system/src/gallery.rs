//! Recherche d'images libres, avec leur auteur, leur licence et leur page d'origine.
//!
//! Appelé seulement par la fenêtre, quand l'option est activée **et** que l'utilisateur
//! clique sur « Chercher ». Seuls les mots tapés partent, vers les sites choisis.

use std::fmt::Write as _;
use std::time::Duration;

use serde_json::Value;
use wp_ffi::http::{self, HttpError, Request};
use wp_scene::scene::Credit;

/// Réponse d'une recherche : quelques centaines de Ko.
const ANSWER_LIMIT: usize = 8 << 20;
const THUMB_LIMIT: usize = 4 << 20;
const PICTURE_LIMIT: usize = 80 << 20;
/// Largeurs que Wikimedia sert directement.
const COMMONS_THUMB: u32 = 500;
const COMMONS_FULL: u32 = 3840;
/// En dessous, l'image serait floue sur un écran.
const MIN_WIDTH: u32 = 1200;

/// The Met : une requête par œuvre, donc peu à la fois.
const MET_CARDS: u32 = 10;

const CC0: &str = "CC0 (domaine public)";

#[derive(Debug, thiserror::Error)]
pub enum GalleryError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error("réponse illisible")]
    Answer(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Commons,
    WordPress,
    Chicago,
    Cleveland,
    Met,
}

/// Une image trouvée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub source: Source,
    pub title: String,
    pub author: String,
    pub license: String,
    /// Page de l'image, chez sa source.
    pub page: String,
    pub thumb: String,
    pub full: String,
    pub width: u32,
    pub height: u32,
}

impl Found {
    /// Origine gardée dans la scène.
    pub fn credit(&self) -> Credit {
        Credit {
            title: self.title.clone(),
            author: self.author.clone(),
            license: self.license.clone(),
            source: self.page.clone(),
        }
    }

    pub fn load_thumb(&self) -> Result<Vec<u8>, GalleryError> {
        self.source.get(&self.thumb, THUMB_LIMIT, 20)
    }

    pub fn load_picture(&self) -> Result<Vec<u8>, GalleryError> {
        self.source.get(&self.full, PICTURE_LIMIT, 120)
    }
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::Commons,
        Self::WordPress,
        Self::Chicago,
        Self::Cleveland,
        Self::Met,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Commons => "Wikimedia Commons",
            Self::WordPress => "WordPress Photos",
            Self::Chicago => "Art Institute of Chicago",
            Self::Cleveland => "Cleveland Museum of Art",
            Self::Met => "The Met",
        }
    }

    /// Seuls domaines contactés pour cette source, images comprises.
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            Self::Commons => &["wikimedia.org"],
            Self::WordPress => &["wordpress.org", "w.org"],
            Self::Chicago => &["artic.edu"],
            Self::Cleveland => &["clevelandart.org"],
            Self::Met => &["metmuseum.org"],
        }
    }

    fn get(self, url: &str, limit: usize, seconds: u64) -> Result<Vec<u8>, GalleryError> {
        Ok(http::fetch(&Request {
            url,
            json: None,
            agent_header: (self == Self::Chicago).then_some("AIC-User-Agent"),
            hosts: self.hosts(),
            limit,
            patience: Duration::from_secs(seconds),
        })?)
    }

    fn json(self, url: &str) -> Result<Value, GalleryError> {
        Ok(serde_json::from_slice(&self.get(url, ANSWER_LIMIT, 25)?)?)
    }

    /// Une page de résultats (la première est 0).
    pub fn search(self, words: &str, page: u32) -> Result<Vec<Found>, GalleryError> {
        let words = english(words);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let answer = self.json(&self.address(&words, page))?;
        let found = match self {
            Self::Met => self.met(&answer),
            _ => self.read(&answer),
        };
        tracing::info!(
            source = self.name(),
            trouve = found.len(),
            "recherche d'images"
        );
        Ok(found)
    }

    fn address(self, words: &str, page: u32) -> String {
        match self {
            Self::Commons => with_query(
                "https://commons.wikimedia.org/w/api.php",
                &[
                    ("action", "query"),
                    ("format", "json"),
                    ("formatversion", "2"),
                    ("generator", "search"),
                    ("gsrnamespace", "6"),
                    (
                        "gsrsearch",
                        &format!("{words} filemime:image/jpeg filew:>1900"),
                    ),
                    ("gsrlimit", "20"),
                    ("gsroffset", &(page * 20).to_string()),
                    ("prop", "imageinfo"),
                    ("iiprop", "url|size|mime|extmetadata"),
                    ("iiurlwidth", &COMMONS_THUMB.to_string()),
                    ("iiextmetadatafilter", "LicenseShortName|Artist"),
                ],
            ),
            Self::WordPress => with_query(
                "https://wordpress.org/photos/wp-json/wp/v2/photos",
                &[
                    ("search", words),
                    ("orderby", "relevance"),
                    ("per_page", "20"),
                    ("page", &(page + 1).to_string()),
                    ("_embed", "wp:featuredmedia,author"),
                ],
            ),
            Self::Chicago => with_query(
                "https://api.artic.edu/api/v1/artworks/search",
                &[
                    ("q", words),
                    ("query[term][is_public_domain]", "true"),
                    ("page", &(page + 1).to_string()),
                    ("limit", "40"),
                    (
                        "fields",
                        "id,title,artist_title,image_id,thumbnail,is_public_domain,artwork_type_title",
                    ),
                ],
            ),
            Self::Cleveland => with_query(
                "https://openaccess-api.clevelandart.org/api/artworks/",
                &[
                    ("q", words),
                    ("cc0", "1"),
                    ("has_image", "1"),
                    ("type", "Painting"),
                    ("limit", "20"),
                    ("skip", &(page * 20).to_string()),
                    (
                        "fields",
                        "id,title,creators,images,url,share_license_status",
                    ),
                ],
            ),
            // Département 11 : peintures européennes.
            Self::Met => with_query(
                "https://collectionapi.metmuseum.org/public/collection/v1.1/search",
                &[
                    ("departmentId", "11"),
                    ("hasImages", "true"),
                    ("q", words),
                    ("offset", &(page * MET_CARDS).to_string()),
                    ("limit", &MET_CARDS.to_string()),
                ],
            ),
        }
    }

    /// Résultats d'une réponse ; ce qui est incomplet ou pas libre est écarté.
    fn read(self, answer: &Value) -> Vec<Found> {
        let list = match self {
            Self::Commons => &answer["query"]["pages"],
            Self::Chicago | Self::Cleveland => &answer["data"],
            Self::WordPress | Self::Met => answer,
        };
        let mut items: Vec<&Value> = list.as_array().into_iter().flatten().collect();
        if self == Self::Commons {
            items.sort_by_key(|v| v["index"].as_u64().unwrap_or(u64::MAX));
        }
        items
            .into_iter()
            .filter_map(|v| self.one(v))
            .filter(|f| f.width >= MIN_WIDTH && !f.thumb.is_empty() && !f.full.is_empty())
            .collect()
    }

    fn one(self, v: &Value) -> Option<Found> {
        match self {
            Self::Commons => {
                let info = &v["imageinfo"][0];
                let name = text(&v["title"]);
                let name = name.split_once(':').map_or(name.as_str(), |(_, n)| n);
                let name = name.rsplit_once('.').map_or(name, |(n, _)| n);
                let meta = |key: &str| plain(info["extmetadata"][key]["value"].as_str()?).into();
                let license: Option<String> = meta("LicenseShortName");
                let width = number(&info["width"])?;
                let thumb = text(&info["thumburl"]);
                let small = format!("/{COMMONS_THUMB}px-");
                let full = if width > COMMONS_FULL && thumb.contains(&small) {
                    thumb.replace(&small, &format!("/{COMMONS_FULL}px-"))
                } else {
                    text(&info["url"])
                };
                Some(Found {
                    source: self,
                    title: name.replace('_', " "),
                    author: meta("Artist").unwrap_or_default(),
                    // Sans licence écrite, on ne propose pas l'image.
                    license: license.filter(|l| !l.is_empty())?,
                    page: text(&info["descriptionurl"]),
                    thumb,
                    full,
                    width,
                    height: number(&info["height"])?,
                })
            }
            Self::WordPress => {
                let photo = &v["_embedded"]["wp:featuredmedia"][0];
                let size = &photo["media_details"];
                let small = ["medium_large", "medium"]
                    .iter()
                    .map(|s| text(&size["sizes"][s]["source_url"]))
                    .find(|u| !u.is_empty())?;
                Some(Found {
                    source: self,
                    title: plain(v["title"]["rendered"].as_str()?),
                    author: plain(&text(&v["_embedded"]["author"][0]["name"])),
                    license: CC0.into(),
                    page: text(&v["link"]),
                    thumb: small,
                    full: text(&photo["source_url"]),
                    width: number(&size["width"])?,
                    height: number(&size["height"])?,
                })
            }
            Self::Chicago => {
                let image = v["image_id"].as_str().filter(|id| is_token(id))?;
                let free = v["is_public_domain"].as_bool()?;
                if !free || v["artwork_type_title"].as_str() != Some("Painting") {
                    return None;
                }
                let (w, h) = (
                    number(&v["thumbnail"]["width"])?,
                    number(&v["thumbnail"]["height"])?,
                );
                // Le musée ne sert rien de plus large.
                let width = w.min(1686);
                let at = |width: u32| {
                    format!("https://www.artic.edu/iiif/2/{image}/full/{width},/0/default.jpg")
                };
                Some(Found {
                    source: self,
                    title: plain(v["title"].as_str()?),
                    author: plain(&text(&v["artist_title"])),
                    license: CC0.into(),
                    page: format!("https://www.artic.edu/artworks/{}", v["id"].as_u64()?),
                    thumb: at(600),
                    full: at(width),
                    width,
                    height: width * h / w.max(1),
                })
            }
            Self::Cleveland => {
                if v["share_license_status"].as_str() != Some("CC0") {
                    return None;
                }
                let big = &v["images"]["print"];
                let author = text(&v["creators"][0]["description"]);
                let author = author.split(" (").next().unwrap_or_default();
                Some(Found {
                    source: self,
                    title: plain(v["title"].as_str()?),
                    author: plain(author),
                    license: CC0.into(),
                    page: text(&v["url"]),
                    thumb: text(&v["images"]["web"]["url"]),
                    full: text(&big["url"]),
                    width: number(&big["width"])?,
                    height: number(&big["height"])?,
                })
            }
            Self::Met => {
                if v["isPublicDomain"].as_bool() != Some(true) {
                    return None;
                }
                Some(Found {
                    source: self,
                    title: plain(v["title"].as_str()?),
                    author: plain(&text(&v["artistDisplayName"])),
                    license: CC0.into(),
                    page: text(&v["objectURL"]),
                    thumb: text(&v["primaryImageSmall"]),
                    full: text(&v["primaryImage"]),
                    // Taille non annoncée : les originaux du musée dépassent 3000 px.
                    width: 3000,
                    height: 0,
                })
            }
        }
    }

    /// The Met donne des numéros, puis une fiche par œuvre.
    fn met(self, answer: &Value) -> Vec<Found> {
        let ids: Vec<u64> = answer["objectIDs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .take(MET_CARDS as usize)
            .collect();
        let cards: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                self.json(&format!(
                    "https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}"
                ))
                .ok()
            })
            .collect();
        self.read(&Value::Array(cards))
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// Nombre, écrit comme un nombre ou comme un texte (Cleveland).
fn number(v: &Value) -> Option<u32> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .and_then(|n| u32::try_from(n).ok())
}

/// Identifiant sans caractère qui changerait une adresse.
fn is_token(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Texte sans balises ni entités HTML, sur une ligne.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    for (code, c) in [
        ("&quot;", "\""),
        ("&#039;", "'"),
        ("&#8217;", "’"),
        ("&#8211;", "–"),
        ("&#8230;", "…"),
        ("&hellip;", "…"),
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        out = out.replace(code, c);
    }
    let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(200).collect()
}

fn with_query(base: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = base.to_owned();
    for (i, (key, value)) in pairs.iter().enumerate() {
        out.push(if i == 0 { '?' } else { '&' });
        encode(&mut out, key);
        out.push('=');
        encode(&mut out, value);
    }
    out
}

fn encode(out: &mut String, value: &str) {
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

/// Les cinq sites sont décrits en anglais : les mots français courants sont traduits ici,
/// sur ce PC. Un mot inconnu part tel quel.
fn english(words: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for word in words
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .take(12)
    {
        let word: String = word.to_lowercase().chars().take(40).collect();
        if STOP.contains(&word.as_str()) {
            continue;
        }
        let find = |w: &str| WORDS.iter().find(|(fr, _)| *fr == w).map(|(_, en)| *en);
        let singular = word.strip_suffix(['s', 'x']).unwrap_or(&word);
        let found = find(&word).or_else(|| find(singular));
        out.push(found.map_or(word.clone(), str::to_owned));
    }
    out.join(" ")
}

const STOP: &[&str] = &[
    "de", "du", "des", "la", "le", "les", "un", "une", "au", "aux", "en", "et", "avec", "sur",
    "dans", "d", "l", "à",
];

const WORDS: &[(&str, &str)] = &[
    ("lac", "lake"),
    ("montagne", "mountain"),
    ("mer", "sea"),
    ("océan", "ocean"),
    ("plage", "beach"),
    ("rivière", "river"),
    ("fleuve", "river"),
    ("cascade", "waterfall"),
    ("chute", "waterfall"),
    ("forêt", "forest"),
    ("arbre", "tree"),
    ("fleur", "flower"),
    ("ciel", "sky"),
    ("nuage", "clouds"),
    ("nuit", "night"),
    ("étoile", "stars"),
    ("étoilé", "starry"),
    ("étoilée", "starry"),
    ("lune", "moon"),
    ("soleil", "sun"),
    ("coucher", "sunset"),
    ("lever", "sunrise"),
    ("aube", "dawn"),
    ("orage", "thunderstorm"),
    ("éclair", "lightning"),
    ("pluie", "rain"),
    ("neige", "snow"),
    ("brume", "mist"),
    ("brouillard", "fog"),
    ("hiver", "winter"),
    ("automne", "autumn"),
    ("printemps", "spring"),
    ("été", "summer"),
    ("feu", "fire"),
    ("cheminée", "fireplace"),
    ("bougie", "candle"),
    ("lampe", "lamp"),
    ("lanterne", "lantern"),
    ("ville", "city"),
    ("rue", "street"),
    ("village", "village"),
    ("maison", "house"),
    ("château", "castle"),
    ("pont", "bridge"),
    ("phare", "lighthouse"),
    ("bateau", "boat"),
    ("port", "harbour"),
    ("île", "island"),
    ("désert", "desert"),
    ("vallée", "valley"),
    ("champ", "field"),
    ("jardin", "garden"),
    ("chat", "cat"),
    ("chien", "dog"),
    ("cheval", "horse"),
    ("chevaux", "horses"),
    ("oiseau", "bird"),
    ("chouette", "owl"),
    ("renard", "fox"),
    ("loup", "wolf"),
    ("ours", "bear"),
    ("cerf", "deer"),
    ("papillon", "butterfly"),
    ("poisson", "fish"),
    ("femme", "woman"),
    ("fille", "girl"),
    ("homme", "man"),
    ("enfant", "child"),
    ("paysage", "landscape"),
    ("aurore", "aurora"),
    ("boréale", "borealis"),
    ("volcan", "volcano"),
    ("espace", "space"),
    ("galaxie", "galaxy"),
    ("planète", "planet"),
    ("rouge", "red"),
    ("bleu", "blue"),
    ("vert", "green"),
    ("doré", "golden"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn french_words_are_translated_here() {
        assert_eq!(english("Lac de montagne, la nuit"), "lake mountain night");
        assert_eq!(english("nuages & étoiles"), "clouds stars");
        assert_eq!(english("neon tokyo"), "neon tokyo");
        assert_eq!(english("  "), "");
    }

    #[test]
    fn every_address_stays_on_its_site_and_is_encoded() {
        for source in Source::ALL {
            let url = source.address("a&b=c é#", 2);
            let host = url[8..].split('/').next().unwrap();
            assert!(url.starts_with("https://"));
            assert!(
                source
                    .hosts()
                    .iter()
                    .any(|h| host == *h || host.ends_with(&format!(".{h}"))),
                "{url}"
            );
            assert!(url.contains("a%26b%3Dc%20%C3%A9%23"), "{url}");
        }
    }

    #[test]
    fn commons_answers_keep_author_and_licence() {
        let page = |license: Value, width: u32| {
            json!({"index": 1, "title": "File:Un_lac.jpg", "imageinfo": [{
                "width": width, "height": 3000, "mime": "image/jpeg",
                "url": "https://upload.wikimedia.org/a/Un_lac.jpg",
                "thumburl": "https://upload.wikimedia.org/thumb/a/500px-Un_lac.jpg",
                "descriptionurl": "https://commons.wikimedia.org/wiki/File:Un_lac.jpg",
                "extmetadata": {"LicenseShortName": license,
                    "Artist": {"value": "<a href=\"x\">Une &amp; Autre</a>"}}}]})
        };
        let ok = json!({"value": "CC BY-SA 4.0"});
        let answer = json!({"query": {"pages": [
            page(ok.clone(), 6000), page(Value::Null, 6000), page(ok.clone(), 800), page(ok, 2000)]}});
        let found = Source::Commons.read(&answer);
        assert_eq!(found.len(), 2, "sans licence ou trop petite : écartée");
        assert_eq!(found[0].title, "Un lac");
        assert_eq!(found[0].author, "Une & Autre");
        assert_eq!(found[0].credit().license, "CC BY-SA 4.0");
        assert!(found[0].full.contains("/3840px-"));
        assert!(found[1].full.ends_with("/a/Un_lac.jpg"));
    }

    #[test]
    fn museums_only_give_public_domain_works() {
        let met = |free: bool| {
            json!({"isPublicDomain": free, "title": "T", "artistDisplayName": "A",
                "objectURL": "https://www.metmuseum.org/1", "primaryImage": "https://images.metmuseum.org/b.jpg",
                "primaryImageSmall": "https://images.metmuseum.org/s.jpg"})
        };
        assert_eq!(Source::Met.read(&json!([met(true), met(false)])).len(), 1);
        let chicago = |id: &str, free: bool| {
            json!({"id": 3, "title": "T", "image_id": id, "is_public_domain": free,
                "artwork_type_title": "Painting", "thumbnail": {"width": 4000, "height": 2000}})
        };
        let list = json!({"data": [chicago("ab-12", true), chicago("ab-12", false), chicago("../x", true)]});
        let found = Source::Chicago.read(&list);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].width, found[0].height), (1686, 843));
        let cleveland = json!({"data": [{"share_license_status": "Copyrighted", "title": "T"}]});
        assert!(Source::Cleveland.read(&cleveland).is_empty());
    }

    #[test]
    fn odd_answers_give_nothing() {
        for source in Source::ALL {
            for answer in [
                json!(null),
                json!([]),
                json!({"data": 3}),
                json!([{"a": 1}]),
            ] {
                assert!(source.read(&answer).is_empty());
            }
        }
    }
}
