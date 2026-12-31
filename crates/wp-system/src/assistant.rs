//! Assistant installé sur ce PC (Ollama, LM Studio) : tous deux parlent le même langage
//! HTTP. Aucune autre machine n'est contactée : [`wp_ffi::http`] refuse toute adresse
//! qui n'est pas celle de ce PC.

use std::time::Duration;

use serde_json::{Value, json};
use wp_ffi::http::{self, HttpError, Request};

const HERE: &[&str] = &["localhost"];

#[derive(Debug, thiserror::Error)]
pub enum AssistantError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error("réponse illisible")]
    Answer(#[from] serde_json::Error),
    #[error("aucun modèle installé dans cet assistant")]
    NoModel,
    #[error("réponse vide")]
    Empty,
}

fn call(base: &str, path: &str, json: Option<&str>, seconds: u64) -> Result<Value, AssistantError> {
    let url = format!("{}{path}", base.trim().trim_end_matches('/'));
    let bytes = http::fetch(&Request {
        url: &url,
        json,
        agent_header: None,
        hosts: HERE,
        limit: 4 << 20,
        patience: Duration::from_secs(seconds),
    })?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Modèles de discussion installés (ceux d'indexation sont écartés).
pub fn models(base: &str) -> Result<Vec<String>, AssistantError> {
    let answer = call(base, "/v1/models", None, 5)?;
    Ok(answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .filter(|id| !id.contains("embed"))
        .map(str::to_owned)
        .collect())
}

/// Pose la question et rend le texte de la réponse. `model` vide : le premier installé.
pub fn ask(base: &str, model: &str, prompt: &str) -> Result<String, AssistantError> {
    let model = if model.is_empty() {
        models(base)?
            .into_iter()
            .next()
            .ok_or(AssistantError::NoModel)?
    } else {
        model.to_owned()
    };
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
        "temperature": 0.4,
        "stream": false,
    })
    .to_string();
    // Un modèle local se charge parfois pendant une minute avant de répondre.
    let answer = call(base, "/v1/chat/completions", Some(&body), 300)?;
    let text = answer["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    // Certains modèles écrivent d'abord leur réflexion.
    let text = text.rsplit("</think>").next().unwrap_or(text).trim();
    if text.is_empty() {
        return Err(AssistantError::Empty);
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn other_machines_are_refused() {
        for url in [
            "http://192.168.1.10:11434",
            "https://api.exemple.com",
            "http://exemple.com",
        ] {
            assert!(matches!(
                models(url),
                Err(AssistantError::Http(HttpError::Refused(_)))
            ));
        }
    }

    #[test]
    fn it_picks_a_model_and_drops_the_reasoning() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let answers = [
                r#"{"data":[{"id":"nomic-embed"},{"id":"petit"}]}"#,
                r#"{"choices":[{"message":{"content":"<think>hum {</think>\n{\"a\":1}"}}]}"#,
            ];
            let mut seen = String::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_millis(300)))
                    .unwrap();
                let mut buffer = [0u8; 4096];
                while let Ok(n) = stream.read(&mut buffer) {
                    seen += &String::from_utf8_lossy(&buffer[..n]);
                    let sends = seen.contains("POST ");
                    if n == 0
                        || (!sends && seen.ends_with("\r\n\r\n"))
                        || (sends && seen.ends_with('}'))
                    {
                        break;
                    }
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
            seen
        });
        assert_eq!(ask(&base, "", "bonjour").unwrap(), "{\"a\":1}");
        let seen = server.join().unwrap();
        assert!(seen.contains("GET /v1/models") && seen.contains("\"model\":\"petit\""));
    }
}
