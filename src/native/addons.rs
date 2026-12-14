//! Declarative subset of the Stremio protocol. No scripts, native libraries,
//! torrents, credentials from the library or background catalogue submissions.
use super::{Item, data};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};

#[derive(Clone, Serialize, Deserialize)]
pub struct Addon {
    pub id: String,
    pub name: String,
    pub host: String,
    pub enabled: bool,
    pub movies: bool,
    pub series: bool,
    // Configuration paths and query strings can contain credentials.
    protected_url: Vec<u8>,
}

impl Addon {
    pub fn types(&self) -> &'static str {
        match (self.movies, self.series) {
            (true, true) => "Películas y series",
            (true, _) => "Películas",
            _ => "Series",
        }
    }

    pub fn supports(&self, series: bool) -> bool {
        self.enabled && if series { self.series } else { self.movies }
    }

    fn manifest(&self) -> Result<Url, String> {
        let bytes = data::protect(&self.protected_url, true)
            .map_err(|_| "Vuelve a añadir el complemento en este equipo.")?;
        manifest_url(std::str::from_utf8(&bytes).map_err(|_| "Enlace no válido.")?)
    }
}

pub struct Stream {
    pub label: String,
    pub detail: String,
    pub url: String,
}

pub struct Target {
    pub item: Item,
    pub series: bool,
    pub video_id: Option<String>,
}

fn imdb(item: &Item) -> Option<String> {
    item.provider_ids
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("imdb"))
        .map(|(_, v)| v.trim())
        .filter(|s| {
            s.strip_prefix("tt").is_some_and(|n| {
                (1..=12).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
            })
        })
        .map(str::to_owned)
}

impl Target {
    pub fn new(item: Item, parent: Option<&Item>) -> Self {
        let series = item.kind == "Episode";
        let video_id = if series {
            parent
                .filter(|p| p.kind == "Series" && Some(&p.id) == item.series_id.as_ref())
                .and_then(imdb)
                .and_then(|id| {
                    Some(format!(
                        "{id}:{}:{}",
                        item.parent_index_number?, item.index_number?
                    ))
                })
        } else {
            imdb(&item)
        };
        Self {
            item,
            series,
            video_id,
        }
    }
}

fn loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn usable(url: &Url) -> bool {
    url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (url.scheme() == "https" || (url.scheme() == "http" && loopback(url)))
}

fn manifest_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.len() > 8192 {
        return Err("El enlace es demasiado largo.".into());
    }
    let input = input
        .strip_prefix("stremio://")
        .map_or_else(|| input.to_owned(), |path| format!("https://{path}"));
    Url::parse(&input)
        .ok()
        .filter(|u| usable(u) && u.path().ends_with("/manifest.json"))
        .ok_or_else(|| "Pega el enlace HTTPS o stremio:// que termina en /manifest.json.".into())
}

fn display(value: &Value, limit: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

fn parse_manifest(url: &Url, manifest: &Value) -> Result<Addon, String> {
    if manifest["behaviorHints"]["configurationRequired"] == true {
        return Err("Configura el complemento en su web y pega el enlace personalizado.".into());
    }
    let id = display(&manifest["id"], 192);
    let name = display(&manifest["name"], 80);
    if id.is_empty() || name.is_empty() {
        return Err("El manifiesto no contiene el identificador y nombre del complemento.".into());
    }
    let supports = |kind: &str| {
        manifest["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|entry| {
                let scope = if entry == "stream" {
                    manifest
                } else if entry["name"] == "stream" {
                    entry
                } else {
                    return false;
                };
                scope
                    .get("types")
                    .unwrap_or(&manifest["types"])
                    .as_array()
                    .is_some_and(|ts| ts.iter().any(|t| t == kind))
                    && scope.get("idPrefixes").is_none_or(|v| {
                        v.as_array().is_some_and(|ps| {
                            ps.iter()
                                .any(|p| p.as_str().is_some_and(|s| "tt".starts_with(s)))
                        })
                    })
            })
    };
    let (movies, series) = (supports("movie"), supports("series"));
    if !movies && !series {
        return Err(
            "Este complemento no ofrece enlaces para películas o series con identificador IMDb."
                .into(),
        );
    }
    Ok(Addon {
        id,
        name,
        movies,
        series,
        enabled: true,
        host: url.host_str().unwrap_or_default().into(),
        protected_url: data::protect(url.as_str().as_bytes(), false)?,
    })
}

async fn get(url: Url) -> Result<Value, String> {
    const LIMIT: usize = 1_048_576;
    let client = reqwest::Client::builder()
        .user_agent(concat!("Megalodon/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "No se pudo iniciar la consulta.")?;
    let mut res = client
        .get(url)
        .send()
        .await
        .map_err(|_| "No se pudo conectar con el complemento.")?;
    if !res.status().is_success() {
        return Err(format!(
            "El complemento respondió con el código {}. Comprueba el enlace.",
            res.status().as_u16()
        ));
    }
    let mut bytes = vec![];
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| "Se interrumpió la consulta.")?
    {
        if chunk.len() > LIMIT - bytes.len() {
            return Err("La respuesta supera 1 MB.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "El complemento no devolvió una respuesta JSON válida.".into())
}

pub async fn inspect(input: String) -> Result<Addon, String> {
    let url = manifest_url(&input)?;
    parse_manifest(&url, &get(url.clone()).await?)
}

fn links(response: &Value, source: &Url) -> Result<Vec<Stream>, String> {
    let mut seen = HashSet::new();
    let mut streams = vec![];
    for value in response["streams"]
        .as_array()
        .ok_or("El complemento no devolvió una lista de fuentes.")?
    {
        if !value["behaviorHints"]["proxyHeaders"].is_null() || !value["infoHash"].is_null() {
            continue;
        }
        let Some(url) = value["url"]
            .as_str()
            .filter(|u| u.len() <= 16_384)
            .and_then(|u| Url::parse(u).ok())
            .filter(usable)
        else {
            continue;
        };
        if (loopback(&url) && source.origin() != url.origin()) || !seen.insert(url.clone()) {
            continue;
        }
        let mut label = display(&value["name"], 80);
        if label.is_empty() {
            label = "Reproducir".into();
        }
        let mut detail = url.host_str().unwrap_or_default().to_owned();
        let description = display(value.get("description").unwrap_or(&value["title"]), 110);
        if !description.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&description);
        }
        streams.push(Stream {
            label,
            detail,
            url: url.into(),
        });
        if streams.len() >= 32 {
            break;
        }
    }
    if streams.is_empty() {
        return Err(
            "Este complemento no tiene enlaces directos compatibles para este título.".into(),
        );
    }
    Ok(streams)
}

pub async fn lookup(addon: Addon, series: bool, video_id: String) -> Result<Vec<Stream>, String> {
    if !addon.supports(series) {
        return Err("Este complemento no está disponible.".into());
    }
    let mut url = addon.manifest()?;
    url.path_segments_mut()
        .map_err(|_| "Dirección no válida.")?
        .pop()
        .push("stream")
        .push(if series { "series" } else { "movie" })
        .push(&format!("{video_id}.json"));
    links(&get(url.clone()).await?, &url)
}

pub enum Response {
    Manifest(Addon),
    Streams(Vec<Stream>),
}

#[derive(Default)]
pub struct State {
    pub input: String,
    pub pending: Option<Addon>,
    pub target: Option<Target>,
    pub provider: Option<String>,
    pub streams: Vec<Stream>,
    pub error: Option<String>,
    pub task: Option<tokio::task::JoinHandle<()>>,
    pub request: u64,
}

impl State {
    pub fn reset(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        *self = Self {
            request: self.request.wrapping_add(1),
            ..Self::default()
        };
    }
    pub fn finish(&mut self, request: u64, result: Result<Response, String>) {
        if self.request != request {
            return;
        }
        self.task = None;
        match result {
            Ok(Response::Manifest(addon)) => {
                self.input.clear();
                self.pending = Some(addon);
            }
            Ok(Response::Streams(streams)) => self.streams = streams,
            Err(e) => self.error = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn manifest_respects_resource_scope_and_protects_config() {
        let url = manifest_url("stremio://example.org/private-config/manifest.json").unwrap();
        assert_eq!(url.scheme(), "https");
        let mut m = json!({"id":"org.test", "name":"Test", "types":["series","movie"],
            "resources":["stream"],"idPrefixes":["kitsu:"]});
        assert!(parse_manifest(&url, &m).is_err());
        m["resources"] = json!([{"name":"stream","types":["movie"],"idPrefixes":["tt"]}]);
        let a = parse_manifest(&url, &m).unwrap();
        assert!(a.supports(false) && !a.supports(true));
        assert!(
            !serde_json::to_string(&a)
                .unwrap()
                .contains("private-config")
        );
        assert_eq!(a.manifest().unwrap(), url);
        m["behaviorHints"] = json!({"configurationRequired":true});
        assert!(parse_manifest(&url, &m).is_err());
        for invalid in [
            "file:///manifest.json",
            "http://example.org/manifest.json",
            "https://abc:abc@example.org/manifest.json",
            "https://example.org/other.json",
        ] {
            assert!(manifest_url(invalid).is_err());
        }
    }

    #[test]
    fn streams_are_direct_unique_and_not_local_from_remote() {
        let url = manifest_url("https://example.org/manifest.json").unwrap();
        let links = links(
            &json!({"streams":[
                {"url":"file:///local"}, {"infoHash":"..."},
                {"url":"http://127.0.0.1:8080/movie"},
                {"url":"https://example.org/b", "behaviorHints":{"proxyHeaders":{"request":{}}}},
                {"url":"https://example.org/a","name":"1080p\nES"},
                {"url":"https://example.org/a"}
            ]}),
            &url,
        )
        .unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].label, "1080p ES");
    }

    #[test]
    fn episodes_require_parent_id_and_stale_replies_are_discarded() {
        let series = Item {
            id: "serie".into(),
            kind: "Series".into(),
            provider_ids: [("Imdb".into(), "tt1203".into())].into(),
            ..Default::default()
        };
        let ep = Item {
            kind: "Episode".into(),
            series_id: Some(series.id.clone()),
            parent_index_number: Some(0),
            index_number: Some(2),
            ..Default::default()
        };
        assert!(Target::new(ep.clone(), None).video_id.is_none());
        let target = Target::new(ep, Some(&series));
        assert_eq!(target.video_id.as_deref(), Some("tt1203:0:2"));
        let mut state = State {
            target: Some(target),
            ..Default::default()
        };
        let old = state.request;
        state.reset();
        state.finish(old, Err("antigua".into()));
        assert!(state.target.is_none() && state.error.is_none());
    }

    #[tokio::test]
    async fn stream_request_preserves_configuration_and_sends_only_the_episode_id() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (route, response) in [
                (
                    "/cfg/manifest.json?option=es",
                    json!({"id":"demo","name":"Test","resources":["stream"],"types":["series"]}),
                ),
                (
                    "/cfg/stream/series/tt1203:1:2.json?option=es",
                    json!({"streams":[{"url":"https://example.org/video.mp4"}]}),
                ),
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&client).lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), format!("GET {route} HTTP/1.1"));
                assert!(
                    !lines
                        .take_while(|line| !line.is_empty())
                        .any(|line| line.to_lowercase().contains("authorization"))
                );
                write!(client, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{response}").unwrap();
            }
        });
        let addon = inspect(format!("http://{address}/cfg/manifest.json?option=es"))
            .await
            .unwrap();
        let entries = lookup(addon, true, "tt1203:1:2".into()).await.unwrap();
        assert_eq!(entries[0].url, "https://example.org/video.mp4");
        server.join().unwrap();
    }
}
