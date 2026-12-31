//! Bibliothèque des vidéos (`donnees\bibliotheque.sqlite`).
//!
//! SQLite plutôt que JSON : tags, recherche et mises à jour ponctuelles (favori, analyse
//! terminée) sans réécrire tout le fichier, et résistance aux coupures (journal WAL).
//! Le schéma est versionné par `PRAGMA user_version` (voir `MIGRATIONS`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::effects::WallpaperSettings;
use crate::media::{self, Aspect, MediaKind};

/// Erreurs de la bibliothèque.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("réglages illisibles : {0}")]
    Format(String),
    #[error("base de la bibliothèque : {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("création du dossier {path} impossible : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

type Result<T> = std::result::Result<T, LibraryError>;

/// Migrations successives ; l'indice + 1 est la version de schéma atteinte.
const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE videos (
        id        INTEGER PRIMARY KEY,
        path      TEXT NOT NULL,
        path_key  TEXT NOT NULL UNIQUE,   -- chemin en minuscules : Windows ignore la casse
        title     TEXT NOT NULL,
        added_at  INTEGER NOT NULL,       -- secondes depuis 1970
        status    INTEGER NOT NULL DEFAULT 0,
        duration  REAL,
        width     INTEGER,
        height    INTEGER,
        fps       REAL,
        codec     TEXT,
        favorite  INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE tags (
        video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
        tag      TEXT NOT NULL,
        PRIMARY KEY (video_id, tag)
    );",
    // v2 : réglages de l'éditeur (TOML) par vidéo.
    "ALTER TABLE videos ADD COLUMN settings TEXT;",
    // v3 : chemins retirés par l'utilisateur, que l'import automatique des captures ne
    // doit pas ré-ajouter.
    "CREATE TABLE removed (path_key TEXT PRIMARY KEY);",
    // v4 : piste audio présente (NULL : pas encore vérifié, pour les médias déjà importés).
    "ALTER TABLE videos ADD COLUMN has_audio INTEGER;",
];

/// État de l'analyse (métadonnées + vignette) d'une vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisStatus {
    Pending,
    Done,
    Failed,
}

impl AnalysisStatus {
    fn from_db(value: i64) -> Self {
        match value {
            1 => Self::Done,
            2 => Self::Failed,
            _ => Self::Pending,
        }
    }
    fn to_db(self) -> i64 {
        match self {
            Self::Pending => 0,
            Self::Done => 1,
            Self::Failed => 2,
        }
    }
}

/// Métadonnées extraites d'un fichier vidéo.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaMeta {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    /// Le fichier contient une piste audio.
    pub has_audio: bool,
}

/// Une vidéo de la bibliothèque.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoEntry {
    pub id: i64,
    pub path: PathBuf,
    pub title: String,
    pub added_at: i64,
    pub status: AnalysisStatus,
    pub meta: Option<MediaMeta>,
    pub favorite: bool,
    pub tags: Vec<String>,
    /// La présence d'une piste audio est connue (sinon à vérifier).
    pub audio_known: bool,
}

/// Accès à la bibliothèque. Une connexion par processus (interface).
#[derive(Debug)]
pub struct Library {
    conn: Connection,
}

impl Library {
    /// Ouvre (ou crée) la base et applique les migrations manquantes.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| LibraryError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// Base en mémoire (tests).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let version = usize::try_from(version).unwrap_or(0);
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            conn.execute_batch(&format!(
                "BEGIN; {sql} PRAGMA user_version = {}; COMMIT;",
                index + 1
            ))?;
            tracing::info!(version = index + 1, "bibliothèque migrée");
        }
        Ok(Self { conn })
    }

    /// Ajoute une vidéo. `None` si elle est déjà dans la bibliothèque.
    pub fn add(&self, path: &Path) -> Result<Option<i64>> {
        // Un import explicite annule un retrait précédent.
        self.conn
            .execute("DELETE FROM removed WHERE path_key = ?1", [path_key(path)])?;
        let title = path.file_stem().map_or_else(
            || path.display().to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO videos (path, path_key, title, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![path.to_string_lossy(), path_key(path), title, now()],
        )?;
        Ok((inserted == 1).then(|| self.conn.last_insert_rowid()))
    }

    /// Toutes les vidéos, avec leurs tags.
    pub fn list(&self) -> Result<Vec<VideoEntry>> {
        let mut tags: HashMap<i64, Vec<String>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT video_id, tag FROM tags ORDER BY tag")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, tag) = row?;
            tags.entry(id).or_default().push(tag);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, path, title, added_at, status, duration, width, height, fps, codec, favorite,
                    has_audio
             FROM videos",
        )?;
        let rows = stmt.query_map([], |r| {
            let duration: Option<f64> = r.get(5)?;
            let meta = match duration {
                Some(duration) => Some(MediaMeta {
                    duration,
                    width: r.get(6)?,
                    height: r.get(7)?,
                    fps: r.get(8)?,
                    codec: r.get(9)?,
                    has_audio: r.get::<_, Option<i64>>(11)?.is_some_and(|v| v != 0),
                }),
                None => None,
            };
            Ok(VideoEntry {
                id: r.get(0)?,
                path: PathBuf::from(r.get::<_, String>(1)?),
                title: r.get(2)?,
                added_at: r.get(3)?,
                status: AnalysisStatus::from_db(r.get(4)?),
                meta,
                favorite: r.get::<_, i64>(10)? != 0,
                tags: Vec::new(),
                audio_known: r.get::<_, Option<i64>>(11)?.is_some(),
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let mut entry = row?;
            entry.tags = tags.remove(&entry.id).unwrap_or_default();
            entries.push(entry);
        }
        Ok(entries)
    }

    /// Identifiant d'une vidéo par son chemin.
    pub fn find(&self, path: &Path) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM videos WHERE path_key = ?1",
                [path_key(path)],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Enregistre le résultat d'une analyse réussie.
    pub fn set_meta(&self, id: i64, meta: &MediaMeta) -> Result<()> {
        self.conn.execute(
            "UPDATE videos SET status = ?2, duration = ?3, width = ?4, height = ?5, fps = ?6, codec = ?7,
                    has_audio = ?8
             WHERE id = ?1",
            params![id, AnalysisStatus::Done.to_db(), meta.duration, meta.width, meta.height, meta.fps, meta.codec, meta.has_audio],
        )?;
        Ok(())
    }

    /// Enregistre la présence d'une piste audio (médias importés avant cette information).
    pub fn set_has_audio(&self, id: i64, has_audio: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE videos SET has_audio = ?2 WHERE id = ?1",
            params![id, has_audio],
        )?;
        Ok(())
    }

    /// Marque l'analyse comme échouée (fichier illisible).
    pub fn set_failed(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE videos SET status = ?2 WHERE id = ?1",
            params![id, AnalysisStatus::Failed.to_db()],
        )?;
        Ok(())
    }

    pub fn set_favorite(&self, id: i64, favorite: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE videos SET favorite = ?2 WHERE id = ?1",
            params![id, i64::from(favorite)],
        )?;
        Ok(())
    }

    /// Remplace les tags d'une vidéo.
    pub fn set_tags(&mut self, id: i64, tags: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM tags WHERE video_id = ?1", [id])?;
        for tag in tags {
            tx.execute(
                "INSERT OR IGNORE INTO tags (video_id, tag) VALUES (?1, ?2)",
                params![id, tag],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Réglages de l'éditeur enregistrés pour une vidéo (`None` : jamais modifiés).
    pub fn settings(&self, id: i64) -> Result<Option<WallpaperSettings>> {
        let text: Option<String> = self
            .conn
            .query_row("SELECT settings FROM videos WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        // Un réglage illisible (version future, édition à la main) est ignoré.
        Ok(text
            .and_then(|t| toml::from_str::<WallpaperSettings>(&t).ok())
            .map(WallpaperSettings::sanitized))
    }

    /// Enregistre les réglages de l'éditeur pour une vidéo.
    pub fn set_settings(&self, id: i64, settings: &WallpaperSettings) -> Result<()> {
        let text = toml::to_string(settings).map_err(|e| LibraryError::Format(e.to_string()))?;
        self.conn.execute(
            "UPDATE videos SET settings = ?2 WHERE id = ?1",
            params![id, text],
        )?;
        Ok(())
    }

    /// Retire une vidéo de la bibliothèque (le fichier n'est pas touché). Le chemin est
    /// mémorisé : l'import automatique des captures ne le ré-ajoutera pas.
    pub fn remove(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO removed (path_key) SELECT path_key FROM videos WHERE id = ?1",
            [id],
        )?;
        self.conn
            .execute("DELETE FROM videos WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Vrai si l'utilisateur a retiré ce chemin de la bibliothèque.
    pub fn was_removed(&self, path: &Path) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM removed WHERE path_key = ?1",
                [path_key(path)],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

/// `path` est dans `dir` (insensible à la casse, comme Windows).
fn is_inside(path: &Path, dir: &Path) -> bool {
    if dir.as_os_str().is_empty() {
        return false;
    }
    let dir = path_key(dir);
    let dir = dir.trim_end_matches(['\\', '/']);
    path_key(path)
        .strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Critère de tri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    /// Ordre alphabétique « naturel » (« vidéo 2 » avant « vidéo 10 »).
    #[default]
    Name,
    /// Plus récentes d'abord.
    Added,
    /// Plus courtes d'abord (durée inconnue en dernier).
    Duration,
}

/// Définitions présentes dans la bibliothèque, de la plus grande à la plus petite, avec
/// le nombre de médias de chacune.
pub fn all_resolutions(entries: &[VideoEntry]) -> Vec<((u32, u32), usize)> {
    let mut counts: HashMap<(u32, u32), usize> = HashMap::new();
    for size in entries.iter().filter_map(VideoEntry::size) {
        *counts.entry(size).or_default() += 1;
    }
    let mut list: Vec<_> = counts.into_iter().collect();
    list.sort_by(|a, b| {
        (u64::from(b.0.0) * u64::from(b.0.1))
            .cmp(&(u64::from(a.0.0) * u64::from(a.0.1)))
            .then(b.0.0.cmp(&a.0.0))
    });
    list
}

/// Nombre de médias de chaque format présent.
pub fn aspect_counts(entries: &[VideoEntry]) -> HashMap<Aspect, usize> {
    let mut counts = HashMap::new();
    for aspect in entries.iter().filter_map(VideoEntry::aspect) {
        *counts.entry(aspect).or_default() += 1;
    }
    counts
}

/// Recherche et filtres de l'affichage.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// Texte cherché dans le titre et les tags (insensible à la casse).
    pub text: String,
    pub favorites_only: bool,
    pub tag: Option<String>,
    pub sort: SortKey,
    /// Inverse l'ordre naturel du critère de tri.
    pub reverse: bool,
    /// Catégorie (volet de gauche).
    pub category: Category,
    /// Dossier des captures : ce qui s'y trouve est rangé dans « Clips ».
    pub captures_dir: PathBuf,
    /// Format d'image (21:9, 16:9…).
    pub aspect: Option<Aspect>,
    /// Définition exacte (largeur, hauteur).
    pub resolution: Option<(u32, u32)>,
    /// Définition d'un écran : seuls les médias de mêmes proportions restent.
    pub fits: Option<(u32, u32)>,
}

/// Catégorie du volet de gauche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Category {
    #[default]
    All,
    Videos,
    /// Enregistrements d'écran et clips de replay (dossier des captures).
    Clips,
    Gifs,
    Images,
    /// Scènes animées créées dans l'appli.
    Scenes,
}

impl VideoEntry {
    /// Catégorie : les vidéos du dossier des captures sont des clips.
    pub fn category(&self, captures_dir: &Path) -> Category {
        match self.kind() {
            MediaKind::Gif => Category::Gifs,
            MediaKind::Image => Category::Images,
            MediaKind::Scene => Category::Scenes,
            MediaKind::Video if is_inside(&self.path, captures_dir) => Category::Clips,
            MediaKind::Video => Category::Videos,
        }
    }

    /// Type de média (d'après l'extension).
    pub fn kind(&self) -> MediaKind {
        MediaKind::of(&self.path)
    }

    /// Définition, si l'analyse est faite.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.meta
            .as_ref()
            .filter(|m| m.width > 0 && m.height > 0)
            .map(|m| (m.width, m.height))
    }

    /// Format d'image, si l'analyse est faite.
    pub fn aspect(&self) -> Option<Aspect> {
        self.size().map(|(w, h)| Aspect::classify(w, h))
    }
}

/// Applique recherche, filtres et tri.
///
/// Les égalités sont départagées par l'ordre d'import (identifiant) : des vidéos importées
/// la même seconde restent ainsi triables par date d'ajout.
pub fn filter_and_sort<'a>(entries: &'a [VideoEntry], query: &Query) -> Vec<&'a VideoEntry> {
    let needle = query.text.trim().to_lowercase();
    let mut result: Vec<&VideoEntry> = entries
        .iter()
        .filter(|e| !query.favorites_only || e.favorite)
        .filter(|e| {
            query.category == Category::All || e.category(&query.captures_dir) == query.category
        })
        .filter(|e| query.aspect.is_none_or(|a| e.aspect() == Some(a)))
        .filter(|e| query.resolution.is_none_or(|r| e.size() == Some(r)))
        .filter(|e| {
            query
                .fits
                .is_none_or(|screen| e.size().is_some_and(|size| media::same_shape(size, screen)))
        })
        .filter(|e| {
            query
                .tag
                .as_ref()
                .is_none_or(|t| e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
        })
        .filter(|e| {
            needle.is_empty()
                || e.title.to_lowercase().contains(&needle)
                || e.tags.iter().any(|t| t.to_lowercase().contains(&needle))
        })
        .collect();
    result.sort_by(|a, b| {
        let ordering = match query.sort {
            SortKey::Name => natural_cmp(&a.title, &b.title).then(a.id.cmp(&b.id)),
            SortKey::Added => b.added_at.cmp(&a.added_at).then(b.id.cmp(&a.id)),
            SortKey::Duration => {
                let d = |e: &VideoEntry| e.meta.as_ref().map_or(f64::MAX, |m| m.duration);
                d(a).total_cmp(&d(b))
                    .then_with(|| natural_cmp(&a.title, &b.title))
                    .then(a.id.cmp(&b.id))
            }
        };
        if query.reverse {
            ordering.reverse()
        } else {
            ordering
        }
    });
    result
}

/// Comparaison « naturelle », insensible à la casse : les suites de chiffres sont
/// comparées comme des nombres (« clip 2 » < « clip 10 »).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let take_number = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (na, nb) = (take_number(&mut ia), take_number(&mut ib));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                // Même nombre de chiffres significatifs → comparaison lexicale = numérique.
                let ordering = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            (Some(ca), Some(cb)) => {
                if ca != cb {
                    return ca.cmp(&cb);
                }
                ia.next();
                ib.next();
            }
        }
    }
}

/// Tags distincts de la bibliothèque, triés.
pub fn all_tags(entries: &[VideoEntry]) -> Vec<String> {
    let mut tags: Vec<String> = entries
        .iter()
        .flat_map(|e| e.tags.iter().cloned())
        .collect();
    tags.sort_by_key(|t| t.to_lowercase());
    tags.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    tags
}

/// Découpe une saisie « nature, calme , nature » en tags propres et uniques.
pub fn parse_tags(input: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in input.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.to_owned());
        }
    }
    tags
}

/// Durée lisible : « 0:45 », « 12:03 », « 1:02:03 ».
pub fn format_duration(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // durées positives < 2^63 s
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(duration: f64) -> MediaMeta {
        MediaMeta {
            duration,
            width: 1920,
            height: 1080,
            fps: 60.0,
            codec: "H264".into(),
            has_audio: true,
        }
    }

    #[test]
    fn add_is_idempotent_and_case_insensitive() {
        let lib = Library::open_in_memory().unwrap();
        let id = lib.add(Path::new(r"D:\Vidéos\Océan.mp4")).unwrap();
        assert!(id.is_some());
        assert_eq!(lib.add(Path::new(r"d:\vidéos\océan.MP4")).unwrap(), None);
        let list = lib.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Océan");
        assert_eq!(list[0].status, AnalysisStatus::Pending);
    }

    #[test]
    fn meta_tags_favorite_remove() {
        let mut lib = Library::open_in_memory().unwrap();
        let id = lib.add(Path::new("a.mp4")).unwrap().unwrap();
        lib.set_meta(id, &meta(12.5)).unwrap();
        lib.set_favorite(id, true).unwrap();
        lib.set_tags(id, &parse_tags("nature, calme")).unwrap();
        let e = &lib.list().unwrap()[0];
        assert_eq!(e.status, AnalysisStatus::Done);
        assert_eq!(e.meta, Some(meta(12.5)));
        assert!(e.favorite);
        assert_eq!(e.tags, vec!["calme", "nature"]);
        lib.remove(id).unwrap();
        assert!(lib.list().unwrap().is_empty());
        // Retrait mémorisé, annulé par un import explicite.
        assert!(lib.was_removed(Path::new("A.MP4")).unwrap());
        lib.add(Path::new("a.mp4")).unwrap();
        assert!(!lib.was_removed(Path::new("a.mp4")).unwrap());
    }

    #[test]
    fn settings_roundtrip_per_video() {
        let lib = Library::open_in_memory().unwrap();
        let id = lib.add(Path::new("a.mp4")).unwrap().unwrap();
        assert_eq!(lib.settings(id).unwrap(), None);
        let s = WallpaperSettings {
            contrast: 1.4,
            trim_start: 2.5,
            ..Default::default()
        };
        lib.set_settings(id, &s).unwrap();
        assert_eq!(lib.settings(id).unwrap(), Some(s));
    }

    #[test]
    fn migrations_survive_reopen() {
        let dir = std::env::temp_dir().join(format!("36wp-lib-{}", std::process::id()));
        let path = dir.join("bibliotheque.sqlite");
        {
            let lib = Library::open(&path).unwrap();
            lib.add(Path::new("x.mp4")).unwrap();
        }
        let lib = Library::open(&path).unwrap();
        assert_eq!(lib.list().unwrap().len(), 1);
        drop(lib);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn entry(
        id: i64,
        title: &str,
        fav: bool,
        added: i64,
        dur: Option<f64>,
        tags: &[&str],
    ) -> VideoEntry {
        VideoEntry {
            id,
            path: PathBuf::from(format!("{title}.mp4")),
            title: title.into(),
            added_at: added,
            status: AnalysisStatus::Done,
            meta: dur.map(meta),
            favorite: fav,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            audio_known: true,
        }
    }

    #[test]
    fn same_second_imports_sort_by_import_order_and_reverse() {
        // Import groupé : même seconde, ordre alphabétique du sélecteur de fichiers.
        let entries = vec![
            entry(1, "clip 2", false, 100, Some(5.0), &[]),
            entry(2, "clip 10", false, 100, Some(9.0), &[]),
            entry(3, "Clip 1", false, 100, Some(7.0), &[]),
        ];
        let ids = |sort, reverse| {
            let q = Query {
                sort,
                reverse,
                ..Query::default()
            };
            filter_and_sort(&entries, &q)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(SortKey::Name, false), vec![3, 1, 2]); // naturel : 1 < 2 < 10
        assert_eq!(ids(SortKey::Name, true), vec![2, 1, 3]);
        assert_eq!(ids(SortKey::Added, false), vec![3, 2, 1]); // dernier importé d'abord
        assert_eq!(ids(SortKey::Added, true), vec![1, 2, 3]);
        assert_eq!(ids(SortKey::Duration, false), vec![1, 3, 2]);
        assert_eq!(ids(SortKey::Duration, true), vec![2, 3, 1]);
    }

    #[test]
    fn natural_comparison() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(natural_cmp("vidéo 2", "vidéo 10"), Less);
        assert_eq!(natural_cmp("a007", "a7"), Equal);
        assert_eq!(natural_cmp("B", "a"), Greater);
        assert_eq!(natural_cmp("x", "x1"), Less);
    }

    #[test]
    fn filter_and_sort_rules() {
        let entries = vec![
            entry(1, "Plage", false, 10, Some(30.0), &["nature"]),
            entry(2, "aurore", true, 5, Some(60.0), &[]),
            entry(3, "Ville", false, 20, None, &["Nuit"]),
        ];
        let ids = |q: &Query| {
            filter_and_sort(&entries, q)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        // Nom insensible à la casse ; un favori n'est pas remonté d'office.
        assert_eq!(ids(&Query::default()), vec![2, 1, 3]);
        assert_eq!(
            ids(&Query {
                sort: SortKey::Added,
                ..Query::default()
            }),
            vec![3, 1, 2]
        );
        // Durée inconnue en dernier.
        assert_eq!(
            ids(&Query {
                sort: SortKey::Duration,
                favorites_only: false,
                ..Query::default()
            }),
            vec![1, 2, 3]
        );
        assert_eq!(
            ids(&Query {
                text: "nuit".into(),
                ..Query::default()
            }),
            vec![3]
        );
        assert_eq!(
            ids(&Query {
                tag: Some("NATURE".into()),
                ..Query::default()
            }),
            vec![1]
        );
        assert_eq!(
            ids(&Query {
                favorites_only: true,
                ..Query::default()
            }),
            vec![2]
        );
    }

    #[test]
    fn tags_parsing_and_listing() {
        assert_eq!(
            parse_tags(" nature, calme , Nature,, "),
            vec!["nature", "calme"]
        );
        let entries = vec![
            entry(1, "a", false, 0, None, &["b", "A"]),
            entry(2, "b", false, 0, None, &["a"]),
        ];
        assert_eq!(all_tags(&entries), vec!["A", "b"]);
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(45.4), "0:45");
        assert_eq!(format_duration(723.0), "12:03");
        assert_eq!(format_duration(3723.0), "1:02:03");
    }

    #[test]
    fn kind_aspect_resolution_and_screen_filters_combine() {
        let media = |id: i64, name: &str, w: u32, h: u32| VideoEntry {
            id,
            path: PathBuf::from(name),
            title: name.to_owned(),
            added_at: 0,
            status: AnalysisStatus::Done,
            meta: Some(MediaMeta {
                duration: 10.0,
                width: w,
                height: h,
                fps: 30.0,
                codec: String::new(),
                has_audio: false,
            }),
            favorite: false,
            tags: Vec::new(),
            audio_known: true,
        };
        let entries = vec![
            media(1, "uw.mp4", 3440, 1440),
            media(2, "fhd.mp4", 1920, 1080),
            media(3, "4k.mp4", 3840, 2160),
            media(4, "phone.mp4", 1080, 1920),
            media(5, "fond.png", 1920, 1080),
            media(6, "anim.gif", 480, 270),
        ];
        let ids = |q: &Query| {
            filter_and_sort(&entries, q)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        let by_name = Query::default();
        assert_eq!(ids(&by_name).len(), 6);
        let q = Query {
            category: Category::Images,
            ..Query::default()
        };
        assert_eq!(ids(&q), vec![5]);
        // Clips : les vidéos du dossier des captures, et elles seules.
        let captures = Query {
            category: Category::Clips,
            captures_dir: PathBuf::from("."),
            ..Query::default()
        };
        assert!(ids(&captures).is_empty());
        let mut with_clip = entries.clone();
        with_clip.push(media(7, "C:/D/Captures/Clip_1.mp4", 3440, 1440));
        let q = Query {
            category: Category::Clips,
            captures_dir: PathBuf::from("c:/d/captures"),
            ..Query::default()
        };
        assert_eq!(
            filter_and_sort(&with_clip, &q)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
            vec![7]
        );
        let q = Query {
            category: Category::Videos,
            captures_dir: PathBuf::from("c:/d/captures"),
            ..Query::default()
        };
        assert!(!filter_and_sort(&with_clip, &q).iter().any(|e| e.id == 7));
        let q = Query {
            aspect: Some(Aspect::R16x9),
            ..Query::default()
        };
        assert_eq!(ids(&q), vec![3, 6, 2, 5]);
        // Format 16:9 + vidéo + 1920×1080 : cumul des filtres.
        let q = Query {
            aspect: Some(Aspect::R16x9),
            category: Category::Videos,
            resolution: Some((1920, 1080)),
            ..Query::default()
        };
        assert_eq!(ids(&q), vec![2]);
        // Adapté à la télé 4K : toutes les 16:9 ; à l'ultrawide : la seule 21:9.
        let q = Query {
            fits: Some((3840, 2160)),
            ..Query::default()
        };
        assert_eq!(ids(&q).len(), 4);
        let q = Query {
            fits: Some((3440, 1440)),
            ..Query::default()
        };
        assert_eq!(ids(&q), vec![1]);
        let q = Query {
            aspect: Some(Aspect::R9x16),
            ..Query::default()
        };
        assert_eq!(ids(&q), vec![4]);
        // Définitions : de la plus grande à la plus petite, avec leur nombre.
        let sizes = all_resolutions(&entries);
        assert_eq!(sizes[0], ((3840, 2160), 1));
        assert!(sizes.contains(&((1920, 1080), 2)));
    }
}
