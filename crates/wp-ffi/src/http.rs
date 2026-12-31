//! Requêtes HTTP par WinHTTP, le client intégré à Windows : aucune bibliothèque réseau
//! n'entre dans l'application.
//!
//! Ce module ne décide pas **quand** se connecter : seule la fenêtre l'appelle, pour la
//! recherche d'images (coupée d'origine) et pour un assistant installé sur ce PC. Le
//! processus qui affiche le fond ne s'en sert jamais.
//!
//! Garde-fous : `https` partout, `http` seulement vers ce PC ; serveurs choisis dans une
//! liste donnée par l'appelant, vérifiée à chaque redirection ; ni cookie, ni identifiant
//! Windows ; taille et durée bornées.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_DECOMPRESSION_FLAG_DEFLATE, WINHTTP_DECOMPRESSION_FLAG_GZIP,
    WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DECOMPRESSION,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION,
    WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// Nom donné aux serveurs : le programme, rien sur la personne ni sur le PC.
const AGENT: PCWSTR = w!("36Wallpapers (desktop wallpaper app)");
const AGENT_TEXT: &str = "36Wallpapers (desktop wallpaper app)";
const MAX_REDIRECTS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("adresse refusée : {0}")]
    Refused(String),
    #[error("réponse {0} du serveur")]
    Status(u32),
    #[error("réponse trop volumineuse")]
    TooBig,
    #[error("le serveur met trop de temps à répondre")]
    TooSlow,
    #[error("connexion impossible ({context} : {source})")]
    Network {
        context: &'static str,
        #[source]
        source: windows::core::Error,
    },
}

/// Une requête. Avec un corps, c'est un envoi JSON.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub url: &'a str,
    pub json: Option<&'a str>,
    /// En-tête supplémentaire où le programme se présente (certains musées le demandent).
    pub agent_header: Option<&'a str>,
    /// Serveurs acceptés, sous-domaines compris (« wikimedia.org »). Ce PC se note
    /// « localhost ».
    pub hosts: &'a [&'a str],
    /// Taille maximale de la réponse (octets).
    pub limit: usize,
    /// Durée maximale, réponse comprise.
    pub patience: Duration,
}

/// Adresse découpée et vérifiée.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Address {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn is_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

impl Address {
    fn parse(url: &str, hosts: &[&str]) -> Result<Self, HttpError> {
        let refused = || HttpError::Refused(url.chars().take(200).collect());
        if url.len() > 4000 || url.chars().any(|c| c.is_control() || c == ' ' || c == '\\') {
            return Err(refused());
        }
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(refused());
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (place, path) = rest.split_at(end);
        let path = path.split('#').next().unwrap_or_default();
        // « https://site-connu@autre-site » : jamais.
        if place.contains('@') {
            return Err(refused());
        }
        let (host, port) = match place.rsplit_once(':') {
            Some((host, port)) if !port.ends_with(']') => {
                (host, port.parse().map_err(|_| refused())?)
            }
            _ => (place, if secure { 443 } else { 80 }),
        };
        let host = host.to_ascii_lowercase();
        let local = is_local(&host);
        let known = hosts.iter().any(|h| {
            (local && *h == "localhost")
                || host == *h
                || host
                    .strip_suffix(h)
                    .is_some_and(|start| start.ends_with('.') && !local)
        });
        let port_ok = local || port == INTERNET_DEFAULT_HTTPS_PORT;
        if host.is_empty() || !known || (!secure && !local) || !port_ok {
            return Err(refused());
        }
        Ok(Self {
            secure,
            host,
            port,
            path: if path.starts_with('/') {
                path.to_owned()
            } else {
                format!("/{path}")
            },
        })
    }

    /// Adresse d'une redirection, relative ou complète.
    fn follow(&self, to: &str, hosts: &[&str]) -> Result<Self, HttpError> {
        if to.starts_with("//") {
            Self::parse(&format!("https:{to}"), hosts)
        } else if to.starts_with('/') {
            Ok(Self {
                path: to.to_owned(),
                ..self.clone()
            })
        } else {
            Self::parse(to, hosts)
        }
    }
}

/// Poignée WinHTTP, fermée à la fin.
#[derive(Debug)]
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, context: &'static str) -> Result<Self, HttpError> {
        if raw.is_null() {
            Err(failed(context))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: poignée valide, créée par WinHTTP et fermée une seule fois.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn failed(context: &'static str) -> HttpError {
    // SAFETY: lit seulement l'erreur du fil courant.
    let code = unsafe { GetLastError() };
    // 12002 : délai dépassé.
    if code.0 == 12002 {
        return HttpError::TooSlow;
    }
    HttpError::Network {
        context,
        source: code.to_hresult().into(),
    }
}

/// Lit une adresse et rend la réponse.
pub fn fetch(request: &Request<'_>) -> Result<Vec<u8>, HttpError> {
    let end = Instant::now() + request.patience;
    let mut address = Address::parse(request.url, request.hosts)?;
    for _ in 0..=MAX_REDIRECTS {
        match exchange(&address, request, end)? {
            Answer::Body(bytes) => return Ok(bytes),
            Answer::Moved(to) => address = address.follow(&to, request.hosts)?,
        }
    }
    Err(HttpError::Refused("trop de redirections".into()))
}

enum Answer {
    Body(Vec<u8>),
    Moved(String),
}

#[allow(clippy::too_many_lines)]
fn exchange(address: &Address, request: &Request<'_>, end: Instant) -> Result<Answer, HttpError> {
    let left = |end: Instant| {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err(HttpError::TooSlow)
        } else {
            Ok(i32::try_from(left.as_millis()).unwrap_or(i32::MAX))
        }
    };
    let access = if is_local(&address.host) {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };
    // SAFETY: chaînes constantes terminées par zéro ; le résultat nul est vérifié.
    let session = Handle::new(
        unsafe { WinHttpOpen(AGENT, access, PCWSTR::null(), PCWSTR::null(), 0) },
        "ouverture",
    )?;
    let wait = left(end)?;
    // SAFETY: poignée valide ; simples durées.
    unsafe { WinHttpSetTimeouts(session.0, wait.min(8000), wait.min(8000), wait, wait) }
        .map_err(|_| failed("délais"))?;
    let flags = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
    // SAFETY: option attendue sous forme d'un entier de 32 bits ; sans elle, la réponse
    // arrive simplement non compressée.
    let _ = unsafe {
        WinHttpSetOption(
            Some(session.0),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&flags.to_ne_bytes()),
        )
    };

    let host = HSTRING::from(address.host.trim_matches(['[', ']']));
    // SAFETY: session valide, nom terminé par zéro et vivant pendant l'appel.
    let connection = Handle::new(
        unsafe { WinHttpConnect(session.0, &host, address.port, 0) },
        "serveur",
    )?;
    let verb = if request.json.is_some() {
        w!("POST")
    } else {
        w!("GET")
    };
    let path = HSTRING::from(address.path.as_str());
    let secure = if address.secure {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: connexion valide ; chaînes vivantes pendant l'appel ; pointeurs nuls admis.
    let query = Handle::new(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb,
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                secure,
            )
        },
        "requête",
    )?;
    let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_REDIRECTS;
    // SAFETY: option attendue sous forme d'un entier de 32 bits.
    unsafe {
        WinHttpSetOption(
            Some(query.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&off.to_ne_bytes()),
        )
    }
    .map_err(|_| failed("réglages"))?;
    let body = request.json.map(str::as_bytes);
    let mut headers = String::new();
    if body.is_some() {
        headers.push_str("Content-Type: application/json\r\n");
    }
    if let Some(name) = request.agent_header {
        headers.push_str(&format!("{name}: {AGENT_TEXT}\r\n"));
    }
    if !headers.is_empty() {
        let header: Vec<u16> = headers.encode_utf16().collect();
        // SAFETY: requête valide ; la longueur accompagne la tranche.
        unsafe { WinHttpAddRequestHeaders(query.0, &header, WINHTTP_ADDREQ_FLAG_ADD) }
            .map_err(|_| failed("en-tête"))?;
    }
    let size = body.map_or(0, |b| u32::try_from(b.len()).unwrap_or(0));
    // SAFETY: le corps vit jusqu'à la fin de l'échange (il vient de l'appelant) et sa
    // taille est exacte.
    unsafe {
        WinHttpSendRequest(
            query.0,
            None,
            body.map(|b| b.as_ptr().cast()),
            size,
            size,
            0,
        )
    }
    .map_err(|_| failed("envoi"))?;
    // SAFETY: requête envoyée ; le second paramètre est réservé et nul.
    unsafe { WinHttpReceiveResponse(query.0, std::ptr::null_mut()) }
        .map_err(|_| failed("réponse"))?;

    let mut status = 0u32;
    let mut length = 4u32;
    // SAFETY: tampon de 4 octets, taille donnée ; nombre demandé explicitement.
    unsafe {
        WinHttpQueryHeaders(
            query.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut length,
            std::ptr::null_mut(),
        )
    }
    .map_err(|_| failed("état"))?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(Answer::Moved(location(&query)?));
    }
    if !(200..300).contains(&status) {
        return Err(HttpError::Status(status));
    }

    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        left(end)?;
        let mut read = 0u32;
        // SAFETY: tampon local, taille exacte ; `read` ne dépasse pas cette taille.
        unsafe {
            WinHttpReadData(
                query.0,
                chunk.as_mut_ptr().cast(),
                u32::try_from(chunk.len()).unwrap_or(0),
                &raw mut read,
            )
        }
        .map_err(|_| failed("lecture"))?;
        if read == 0 {
            return Ok(Answer::Body(out));
        }
        out.extend_from_slice(&chunk[..(read as usize).min(chunk.len())]);
        if out.len() > request.limit {
            return Err(HttpError::TooBig);
        }
    }
}

fn location(query: &Handle) -> Result<String, HttpError> {
    let mut text = vec![0u16; 4096];
    let mut bytes = u32::try_from(text.len() * 2).unwrap_or(0);
    // SAFETY: tampon local dont la taille en octets est donnée ; WinHTTP y écrit une chaîne
    // terminée par zéro ou échoue.
    unsafe {
        WinHttpQueryHeaders(
            query.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(PWSTR(text.as_mut_ptr()).0.cast()),
            &raw mut bytes,
            std::ptr::null_mut(),
        )
    }
    .map_err(|_| failed("redirection"))?;
    text.truncate(bytes as usize / 2);
    Ok(String::from_utf16_lossy(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const HOSTS: &[&str] = &["wikimedia.org", "localhost"];

    #[test]
    fn only_known_and_safe_addresses_pass() {
        let ok = |url| Address::parse(url, HOSTS).is_ok();
        assert!(ok("https://commons.wikimedia.org/w/api.php?a=b"));
        assert!(ok("http://127.0.0.1:11434/api/tags"));
        for url in [
            "http://commons.wikimedia.org/",
            "https://wikimedia.org.exemple.net/",
            "https://fauxwikimedia.org/",
            "https://commons.wikimedia.org@exemple.net/",
            "https://commons.wikimedia.org:8443/",
            "ftp://wikimedia.org/",
            "file:///C:/Windows/win.ini",
            "https:///rien",
            "https://192.168.1.1/",
            "https://wikimedia.org/a b",
            "https://wikimedia.org/a\r\nHost: x",
        ] {
            assert!(!ok(url), "{url}");
        }
        // Ce PC n'est accepté que si l'appelant l'a prévu.
        assert!(Address::parse("http://localhost:80/", &["wikimedia.org"]).is_err());
    }

    #[test]
    fn a_redirection_is_checked_like_an_address() {
        let from = Address::parse("https://commons.wikimedia.org/a", HOSTS).unwrap();
        assert_eq!(from.follow("/b", HOSTS).unwrap().path, "/b");
        assert!(from.follow("https://upload.wikimedia.org/c", HOSTS).is_ok());
        assert!(from.follow("//exemple.net/d", HOSTS).is_err());
        assert!(from.follow("http://upload.wikimedia.org/c", HOSTS).is_err());
    }

    /// Petit serveur sur ce PC : une réponse par connexion.
    fn server(answers: Vec<Vec<u8>>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_millis(300)))
                    .unwrap();
                let mut text = Vec::new();
                let mut buffer = [0u8; 4096];
                while let Ok(n) = stream.read(&mut buffer) {
                    text.extend_from_slice(&buffer[..n]);
                    // Un envoi arrive en deux fois : en-têtes, puis corps.
                    let sends = text.starts_with(b"POST");
                    if n == 0
                        || (!sends && text.ends_with(b"\r\n\r\n"))
                        || (sends && text.ends_with(b"}"))
                    {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&text).into_owned());
                let _ = stream.write_all(&answer);
            }
            seen
        });
        (port, thread)
    }

    fn ask(port: u16, json: Option<&str>, limit: usize) -> Result<Vec<u8>, HttpError> {
        fetch(&Request {
            url: &format!("http://127.0.0.1:{port}/debut?q=1"),
            json,
            agent_header: None,
            hosts: &["localhost"],
            limit,
            patience: Duration::from_secs(5),
        })
    }

    #[test]
    fn it_reads_follows_and_refuses_on_a_real_socket() {
        let body = |text: &str| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            )
            .into_bytes()
        };
        let moved = |to: &str| {
            format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .into_bytes()
        };
        let (port, thread) = server(vec![moved("/suite"), body("bonjour")]);
        assert_eq!(ask(port, None, 100).unwrap(), b"bonjour");
        let seen = thread.join().unwrap();
        assert!(
            seen[0].starts_with("GET /debut?q=1 HTTP/1.1"),
            "{}",
            seen[0]
        );
        assert!(seen[1].starts_with("GET /suite "));
        // Rien sur la personne ni sur le PC.
        assert!(seen[0].contains("User-Agent: 36Wallpapers (desktop wallpaper app)"));
        assert!(!seen[0].to_lowercase().contains("cookie"));

        let (port, thread) = server(vec![body("ok")]);
        assert_eq!(ask(port, Some("{\"a\":1}"), 100).unwrap(), b"ok");
        let seen = thread.join().unwrap();
        assert!(
            seen[0].starts_with("POST ") && seen[0].ends_with("{\"a\":1}"),
            "{}",
            seen[0]
        );

        let (port, thread) = server(vec![moved("https://exemple.net/")]);
        assert!(matches!(ask(port, None, 100), Err(HttpError::Refused(_))));
        thread.join().unwrap();

        let (port, thread) = server(vec![body(&"x".repeat(5000))]);
        assert!(matches!(ask(port, None, 1000), Err(HttpError::TooBig)));
        thread.join().unwrap();

        let (port, thread) = server(vec![
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        ]);
        assert!(matches!(ask(port, None, 100), Err(HttpError::Status(404))));
        thread.join().unwrap();
    }
}
