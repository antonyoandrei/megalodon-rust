use super::{Command, Device, Kind, Status, lan_ip};
use reqwest::Url;
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};

fn local_url(value: &str, ip: Ipv4Addr) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|_| "El televisor devolvió una dirección no válida.")?;
    if !lan_ip(ip)
        || url.scheme() != "http"
        || url.host_str() != Some(ip.to_string().as_str())
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("El televisor devolvió una dirección ajena a su red.".into());
    }
    Ok(url)
}
fn location(packet: &str, ip: Ipv4Addr) -> Option<Url> {
    if !packet.starts_with("HTTP/1.1 200") {
        return None;
    }
    packet
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("location"))
        .and_then(|(_, v)| local_url(v.trim(), ip).ok())
}
fn text<'a>(doc: &'a roxmltree::Document<'a>, name: &str) -> Option<&'a str> {
    doc.descendants()
        .find(|n| n.has_tag_name(name))
        .and_then(|n| n.text())
}
fn parse_device(xml: &str, location: &Url, ip: Ipv4Addr) -> Result<Device, String> {
    let doc =
        roxmltree::Document::parse(xml).map_err(|_| "Descripción del televisor no válida.")?;
    let service = doc
        .descendants()
        .filter(|n| n.has_tag_name("service"))
        .find(|node| {
            node.children().any(|n| {
                n.has_tag_name("serviceType")
                    && n.text()
                        .is_some_and(|s| s.starts_with("urn:schemas-upnp-org:service:AVTransport:"))
            })
        })
        .ok_or("El dispositivo no admite vídeo DLNA.")?;
    let kind = service
        .children()
        .find(|n| n.has_tag_name("serviceType"))
        .and_then(|n| n.text())
        .unwrap();
    if !kind
        .rsplit(':')
        .next()
        .is_some_and(|v| v.parse::<u32>().is_ok())
    {
        return Err("Servicio DLNA no válido.".into());
    }
    let path = service
        .children()
        .find(|n| n.has_tag_name("controlURL"))
        .and_then(|n| n.text())
        .ok_or("Falta el control del televisor.")?;
    let base = text(&doc, "URLBase")
        .filter(|s| !s.trim().is_empty())
        .map(|s| local_url(s.trim(), ip))
        .transpose()?
        .unwrap_or_else(|| location.clone());
    let control = local_url(
        base.join(path)
            .map_err(|_| "Control de vídeo no válido.")?
            .as_str(),
        ip,
    )?;
    Ok(Device {
        name: text(&doc, "friendlyName")
            .unwrap_or("Televisor")
            .chars()
            .take(100)
            .collect(),
        ip,
        kind: Kind::Dlna {
            control: control.into(),
            service: kind.into(),
        },
    })
}
pub async fn discover() -> Result<Vec<Device>, String> {
    let mut jobs = tokio::task::JoinSet::new();
    let mut ips = HashSet::new();
    for interface in if_addrs::get_if_addrs().map_err(|_| "No se pudo consultar la red local.")? {
        if let IpAddr::V4(ip) = interface.ip()
            && lan_ip(ip)
            && ips.insert(ip)
            && ips.len() <= 16
        {
            jobs.spawn(async move {
                let socket=tokio::net::UdpSocket::bind((ip,0)).await.ok()?;
                let _=socket.set_multicast_ttl_v4(2);
                let query=b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
                socket.send_to(query,(Ipv4Addr::new(239,255,255,250),1900)).await.ok()?;
                let until=tokio::time::Instant::now()+Duration::from_secs(3);
                let mut found=Vec::new();
                let mut bytes=[0u8;8192];
                while found.len()<32 {
                    let Ok(Ok((size,sender)))=tokio::time::timeout_at(until,socket.recv_from(&mut bytes)).await else {break};
                    if let IpAddr::V4(peer)=sender.ip() && let Some(url)=location(&String::from_utf8_lossy(&bytes[..size]),peer) {
                        found.push((peer,url));
                    }
                }
                Some(found)
            });
        }
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| "No se pudo buscar televisores.")?;
    let mut descriptions = tokio::task::JoinSet::new();
    let mut known = HashSet::new();
    while let Some(Ok(Some(found))) = jobs.join_next().await {
        for (ip, url) in found {
            if known.len() >= 32 || !known.insert(url.to_string()) {
                continue;
            }
            let client = client.clone();
            descriptions.spawn(async move {
                let mut response = client
                    .get(url.clone())
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?;
                let mut bytes = Vec::new();
                while let Some(chunk) = response.chunk().await.ok()? {
                    if bytes.len() + chunk.len() > 262_144 {
                        return None;
                    }
                    bytes.extend_from_slice(&chunk);
                }
                parse_device(std::str::from_utf8(&bytes).ok()?, &url, ip).ok()
            });
        }
    }
    let mut devices = Vec::new();
    while let Some(result) = descriptions.join_next().await {
        if let Ok(Some(device)) = result {
            devices.push(device);
        }
    }
    Ok(devices)
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn soap(service: &str, action: &str, args: &[(&str, String)]) -> String {
    let body = args
        .iter()
        .map(|(name, value)| format!("<{name}>{}</{name}>", escape(value)))
        .collect::<String>();
    format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{service}\">{body}</u:{action}></s:Body></s:Envelope>"
    )
}
const UNREACHABLE: &str = "El televisor no responde. Comprueba su conexión.";
pub struct Connection {
    client: reqwest::blocking::Client,
    control: String,
    service: String,
    url: String,
    last: f64,
    /// Where to jump once the TV allows it, and how many times it may still refuse.
    resume: Option<(f64, u8)>,
    shown: Status,
    /// Questions in a row without an answer. A busy TV skips some.
    missed: u8,
}
/// Byte seeking on an unconverted file, in DLNA's vocabulary.
pub const SEEKABLE: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";
impl Connection {
    pub fn open(
        control: &str,
        service: &str,
        url: &str,
        mime: &str,
        title: &str,
        start: f64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "No se pudo conectar con el televisor.")?;
        let mut connection = Self {
            client,
            control: control.into(),
            service: service.into(),
            url: url.into(),
            last: start,
            resume: (start >= 1.0).then_some((start, 15)),
            shown: Status::default(),
            missed: 0,
        };
        let features = if mime.contains("mpegurl") {
            "*"
        } else {
            SEEKABLE
        };
        let metadata = format!(
            "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"0\" parentID=\"-1\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>object.item.videoItem</upnp:class><res protocolInfo=\"http-get:*:{}:{features}\">{}</res></item></DIDL-Lite>",
            escape(title),
            escape(mime),
            escape(url)
        );
        connection.release(cancelled);
        let mut tries = 0;
        while let Err(error) = connection.call(
            "SetAVTransportURI",
            vec![
                ("CurrentURI", url.into()),
                ("CurrentURIMetaData", metadata.clone()),
            ],
        ) {
            // The TV may need a moment after letting go of the last video.
            tries += 1;
            if tries == 3 || cancelled() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(800));
            connection.release(cancelled);
        }
        // SetAVTransportURI must succeed before Play. On failure, do not stop another owner's media.
        let mut loaded = || -> Result<(), String> {
            // LG answers only once it has opened the video, which from the cloud takes
            // a while. Without an answer, what counts is whether it starts.
            if let Err(error) = connection.call("Play", vec![("Speed", "1".into())])
                && error != UNREACHABLE
            {
                return Err(error);
            }
            // A TV refuses to seek while it is still opening the video.
            connection.wait_until_playing(Duration::from_secs(60), cancelled)?;
            connection.resume();
            Ok(())
        };
        if let Err(error) = loaded() {
            // A TV may also refuse to stop while it is opening the video.
            for _ in 0..3 {
                if connection.command(Command::Stop).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            return Err(error);
        }
        Ok(connection)
    }
    /// A TV whose video vanished, because the computer closed or changed network,
    /// can stay opening it for hours and refuses any other until it is stopped.
    /// Only a session that Megalodon started is ended this way.
    fn release(&self, cancelled: &dyn Fn() -> bool) {
        if !self.position().is_ok_and(|(url, _, _)| relayed(&url)) {
            return;
        }
        let _ = self.call("Stop", vec![]);
        for _ in 0..12 {
            let stopped = self
                .transport()
                .is_ok_and(|s| matches!(s.as_str(), "STOPPED" | "NO_MEDIA_PRESENT"));
            if stopped || cancelled() {
                return;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    /// Jumps to the saved point. A refusal is not a failure: the video goes on
    /// and the next status tries again.
    fn resume(&mut self) {
        if let Some((start, tries)) = self.resume.take() {
            let done = self.command(Command::Seek(start)).is_ok();
            self.resume = (!done && tries > 0).then(|| (start, tries - 1));
        }
    }
    fn call(&self, action: &str, mut args: Vec<(&str, String)>) -> Result<String, String> {
        use std::io::Read;
        args.insert(0, ("InstanceID", "0".into()));
        let slow = matches!(action, "SetAVTransportURI" | "Play");
        let started = std::time::Instant::now();
        let response = self
            .client
            .post(&self.control)
            .timeout(Duration::from_secs(if slow { 30 } else { 5 }))
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", format!("\"{}#{action}\"", self.service))
            .body(soap(&self.service, action, &args))
            .send()
            .map_err(|_| {
                super::trace(&format!("{action}: no answer, {:?}", started.elapsed()));
                UNREACHABLE
            })?;
        let ok = response.status().is_success();
        let mut body = String::new();
        response
            .take(262_145)
            .read_to_string(&mut body)
            .map_err(|_| "Respuesta del televisor no válida.")?;
        if body.len() > 262_144 {
            return Err("Respuesta del televisor demasiado grande.".into());
        }
        if !ok {
            // UPnP: 701 and 705 mean busy, not that the video is unsuitable.
            let code = roxmltree::Document::parse(&body)
                .ok()
                .and_then(|doc| text(&doc, "errorCode").map(str::to_owned));
            super::trace(&format!(
                "{action}: refused {code:?}, {:?}",
                started.elapsed()
            ));
            let busy = matches!(code.as_deref(), Some("701" | "705"));
            return Err(match action {
                "SetAVTransportURI" if busy => {
                    "El televisor sigue ocupado con otro vídeo. Ciérralo en la TV y vuelve a intentarlo."
                }
                "Seek" => "Este televisor no admite saltos en este formato.",
                "SetAVTransportURI" => "El televisor no admite este vídeo.",
                _ => "El televisor rechazó el control de reproducción.",
            }
            .into());
        }
        if !action.starts_with("Get") {
            super::trace(&format!("{action}: ok, {:?}", started.elapsed()));
        }
        Ok(body)
    }
    fn transport(&self) -> Result<String, String> {
        let body = self.call("GetTransportInfo", vec![])?;
        let doc =
            roxmltree::Document::parse(&body).map_err(|_| "Estado del televisor no válido.")?;
        Ok(text(&doc, "CurrentTransportState").unwrap_or("").into())
    }
    fn wait_until_playing(
        &self,
        limit: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let started = std::time::Instant::now();
        let mut first = None;
        loop {
            if cancelled() {
                return Err("Conexión cancelada.".into());
            }
            let state = match self.transport() {
                Ok(state) => state,
                // Busy opening the video.
                Err(error) if error == UNREACHABLE && started.elapsed() < limit => continue,
                Err(error) => return Err(error),
            };
            match state.as_str() {
                "PLAYING" | "PAUSED_PLAYBACK" => return Ok(()),
                // Some receivers report the previous state for a moment.
                "STOPPED" | "NO_MEDIA_PRESENT" if started.elapsed() > limit / 3 => {
                    return Err("El televisor no pudo abrir este vídeo.".into());
                }
                "STOPPED" | "NO_MEDIA_PRESENT" => {}
                // Some TVs use states of their own, like LG_TRANSITIONING: a clock
                // that moves is proof enough.
                _ => {
                    let (url, position, duration) = self.position().unwrap_or_default();
                    super::trace(&format!("{state}: {position} of {duration}"));
                    if url == self.url && position > *first.get_or_insert(position) {
                        return Ok(());
                    }
                }
            }
            if started.elapsed() > limit {
                return Err("El televisor tardó demasiado en abrir el vídeo.".into());
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    fn position(&self) -> Result<(String, f64, f64), String> {
        let body = self.call("GetPositionInfo", vec![])?;
        let doc =
            roxmltree::Document::parse(&body).map_err(|_| "Posición del televisor no válida.")?;
        Ok((
            text(&doc, "TrackURI").unwrap_or("").into(),
            seconds(text(&doc, "RelTime").unwrap_or("0")),
            seconds(text(&doc, "TrackDuration").unwrap_or("0")),
        ))
    }
    pub fn command(&mut self, command: Command) -> Result<(), String> {
        let (url, _, _) = self.position()?;
        if url != self.url {
            return Err("El televisor está reproduciendo otro contenido.".into());
        }
        // A jump or a stop asked by the person replaces the saved point.
        if matches!(command, Command::Seek(_) | Command::Stop) {
            self.resume = None;
        }
        match command {
            Command::Pause(true) => self.call("Pause", vec![]),
            Command::Pause(false) => self.call("Play", vec![("Speed", "1".into())]),
            Command::Stop => self.call("Stop", vec![]),
            Command::Seek(value) => {
                let n = value.max(0.0) as u64;
                self.call(
                    "Seek",
                    vec![
                        ("Unit", "REL_TIME".into()),
                        (
                            "Target",
                            format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60),
                        ),
                    ],
                )
            }
        }
        .map(|_| ())
    }
    pub fn status(&mut self) -> Result<Status, String> {
        match self.ask() {
            Err(error) if error == UNREACHABLE && self.missed < 4 => {
                self.missed += 1;
                Ok(self.shown.clone())
            }
            Err(error) => Err(error),
            Ok(status) => {
                self.missed = 0;
                self.shown = status.clone();
                Ok(status)
            }
        }
    }
    fn ask(&mut self) -> Result<Status, String> {
        self.resume();
        let (url, position, duration) = self.position()?;
        if !url.is_empty() && url != self.url {
            return Err("La reproducción del televisor cambió desde otro dispositivo.".into());
        }
        let state = self.transport()?;
        let ended = matches!(state.as_str(), "STOPPED" | "NO_MEDIA_PRESENT");
        super::trace(&format!("{state}: {position} of {duration}"));
        // A stopped TV reports 0: keep where the video really was.
        // Before the jump, its clock is not where the person was.
        if !ended && self.resume.is_none() {
            self.last = position;
        }
        Ok(Status {
            position: self.last,
            duration,
            paused: state == "PAUSED_PLAYBACK",
            ended,
            finished: false,
        })
    }
}
/// An address of a Megalodon relay, of this session or an earlier one.
fn relayed(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        let parts: Vec<_> = url.path_segments().into_iter().flatten().collect();
        matches!(parts[..], [ticket, "media", "0"]
            if ticket.len() == 48 && ticket.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}
fn seconds(text: &str) -> f64 {
    let parts: Vec<_> = text.split(':').collect();
    if parts.len() != 3 {
        return 0.0;
    }
    parts
        .iter()
        .try_fold(0.0, |sum, p| p.parse::<f64>().ok().map(|v| sum * 60.0 + v))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn soap_loads_before_playing_and_never_stops_another_owners_video() {
        use axum::{Router, extract::State, http::HeaderMap, routing::post};
        use std::sync::{Arc, Mutex};
        #[derive(Default)]
        struct Receiver {
            uri: String,
            actions: Vec<String>,
            title: String,
            target: String,
            stopped: bool,
        }
        async fn control(
            State(state): State<Arc<Mutex<Receiver>>>,
            headers: HeaderMap,
            body: String,
        ) -> String {
            let action = headers["soapaction"]
                .to_str()
                .unwrap()
                .trim_matches('"')
                .rsplit('#')
                .next()
                .unwrap();
            let doc = roxmltree::Document::parse(&body).unwrap();
            let mut state = state.lock().unwrap();
            state.actions.push(action.into());
            let result = match action {
                "SetAVTransportURI" => {
                    state.uri = text(&doc, "CurrentURI").unwrap().into();
                    let metadata =
                        roxmltree::Document::parse(text(&doc, "CurrentURIMetaData").unwrap())
                            .unwrap();
                    state.title = text(&metadata, "title").unwrap().into();
                    String::new()
                }
                "Seek" => {
                    state.target = text(&doc, "Target").unwrap().into();
                    String::new()
                }
                "GetPositionInfo" => format!(
                    "<TrackURI>{}</TrackURI><RelTime>00:01:12</RelTime><TrackDuration>01:30:00</TrackDuration>",
                    escape(&state.uri)
                ),
                "GetTransportInfo" => {
                    let asked = state.actions.iter().filter(|a| *a == action).count();
                    let current = match asked {
                        1 => "TRANSITIONING",
                        _ if state.stopped => "STOPPED",
                        _ => "PAUSED_PLAYBACK",
                    };
                    format!("<CurrentTransportState>{current}</CurrentTransportState>")
                }
                _ => String::new(),
            };
            format!("<Response>{result}</Response>")
        }
        let state = Arc::new(Mutex::new(Receiver::default()));
        let router = Router::new()
            .route("/control", post(control))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/control", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        tokio::task::spawn_blocking(move || {
            let mut receiver = Connection::open(
                &url,
                "urn:schemas-upnp-org:service:AVTransport:1",
                "http://127.0.0.1/media?x=1&y=2",
                "video/mp4",
                "A & B",
                72.0,
                &|| false,
            )
            .unwrap();
            receiver.command(Command::Pause(true)).unwrap();
            let status = receiver.status().unwrap();
            assert_eq!(status.position, 72.0);
            assert_eq!(status.duration, 5400.0);
            assert!(status.paused);
            {
                let mut state = state.lock().unwrap();
                assert_eq!(
                    &state.actions[..8],
                    &[
                        "GetPositionInfo",
                        "SetAVTransportURI",
                        "Play",
                        "GetTransportInfo",
                        "GetPositionInfo",
                        "GetTransportInfo",
                        "GetPositionInfo",
                        "Seek"
                    ]
                );
                assert_eq!(state.title, "A & B");
                assert_eq!(state.target, "00:01:12");
                state.stopped = true;
            }
            let status = receiver.status().unwrap();
            assert!(status.ended && !status.finished);
            assert_eq!(status.position, 72.0);
            state.lock().unwrap().uri = "http://another-owner/video".into();
            assert!(receiver.command(Command::Stop).is_err());
            assert!(
                !state
                    .lock()
                    .unwrap()
                    .actions
                    .iter()
                    .any(|action| action == "Stop")
            );
        })
        .await
        .unwrap();
        server.abort();
    }
    /// A TV may not use the standard names for its states.
    #[tokio::test]
    async fn a_tv_with_its_own_states_counts_as_playing_when_its_clock_moves() {
        use axum::{Router, http::HeaderMap, http::StatusCode, routing::post};
        use std::sync::atomic::{AtomicU32, Ordering};
        static CLOCK: AtomicU32 = AtomicU32::new(0);
        static SEEKS: AtomicU32 = AtomicU32::new(0);
        async fn control(headers: HeaderMap) -> (StatusCode, String) {
            let action = headers["soapaction"].to_str().unwrap();
            if action.contains("#Seek") && SEEKS.fetch_add(1, Ordering::SeqCst) < 2 {
                return (StatusCode::INTERNAL_SERVER_ERROR, String::new());
            }
            let clock = CLOCK.fetch_add(1, Ordering::SeqCst) / 4;
            let body = format!(
                "<R><CurrentTransportState>LG_TRANSITIONING</CurrentTransportState><TrackURI>http://127.0.0.1/v</TrackURI><RelTime>00:00:{clock:02}</RelTime><TrackDuration>01:30:00</TrackDuration></R>"
            );
            (StatusCode::OK, body)
        }
        let router = Router::new().route("/control", post(control));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/control", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        tokio::task::spawn_blocking(move || {
            let service = "urn:schemas-upnp-org:service:AVTransport:1";
            let media = "http://127.0.0.1/v";
            let mut tv =
                Connection::open(&url, service, media, "video/mp4", "A", 1200.0, &|| false)
                    .unwrap();
            // The refused jump neither ends the session nor loses the saved point.
            let status = tv.status().unwrap();
            assert!(!status.ended && !status.paused);
            assert_eq!(status.position, 1200.0);
            // The third one is accepted: from now on the TV's clock counts.
            assert!(tv.status().unwrap().position < 60.0);
            assert_eq!(SEEKS.load(Ordering::SeqCst), 3);
        })
        .await
        .unwrap();
        server.abort();
    }
    /// Seen on an LG: after losing a video it only accepts Stop.
    #[tokio::test]
    async fn a_tv_stuck_on_an_old_session_is_released_first() {
        use axum::{Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
        use std::sync::{Arc, Mutex};
        type Shared = Arc<Mutex<(String, bool, Vec<String>)>>;
        async fn control(
            State(state): State<Shared>,
            headers: HeaderMap,
            body: String,
        ) -> (StatusCode, String) {
            let action = headers["soapaction"].to_str().unwrap();
            let action = action.trim_matches('"').rsplit('#').next().unwrap();
            let mut state = state.lock().unwrap();
            state.2.push(action.into());
            match action {
                "Stop" => state.1 = false,
                "SetAVTransportURI" if state.1 => {
                    let error = "<R><errorCode>705</errorCode></R>".to_owned();
                    return (StatusCode::INTERNAL_SERVER_ERROR, error);
                }
                "SetAVTransportURI" => {
                    let doc = roxmltree::Document::parse(&body).unwrap();
                    state.0 = text(&doc, "CurrentURI").unwrap().into();
                }
                "Play" => state.1 = true,
                _ => {}
            }
            let current = match (state.1, state.0.ends_with("new")) {
                (true, true) => "PLAYING",
                (true, false) => "LG_TRANSITIONING",
                _ => "STOPPED",
            };
            let body = format!(
                "<R><CurrentTransportState>{current}</CurrentTransportState><TrackURI>{}</TrackURI></R>",
                state.0
            );
            (StatusCode::OK, body)
        }
        let old = format!("http://192.168.1.20:1234/{}/media/0", "a1".repeat(24));
        assert!(relayed(&old));
        for (uri, ours) in [(old.as_str(), true), ("http://other/film.mp4", false)] {
            let state: Shared = Arc::new(Mutex::new((uri.to_owned(), true, vec![])));
            let router = Router::new()
                .route("/control", post(control))
                .with_state(state.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/control", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                axum::serve(listener, router).await.unwrap();
            });
            let result = tokio::task::spawn_blocking(move || {
                let service = "urn:schemas-upnp-org:service:AVTransport:1";
                Connection::open(
                    &url,
                    service,
                    "http://h/new",
                    "video/mp4",
                    "A",
                    0.0,
                    &|| false,
                )
                .map(|_| ())
            })
            .await
            .unwrap();
            let stopped = state.lock().unwrap().2.iter().any(|a| a == "Stop");
            assert_eq!(stopped, ours);
            if ours {
                result.unwrap();
            } else {
                assert!(result.unwrap_err().contains("ocupado"));
            }
            server.abort();
        }
    }
    #[test]
    fn receiver_discovery_rejects_cross_host_urls_and_escapes_metadata() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        let base = local_url("http://192.168.1.20:1234/device.xml", ip).unwrap();
        assert!(local_url("http://example.com/control", ip).is_err());
        assert!(local_url("http://user:pass@192.168.1.20/control", ip).is_err());
        let xml = "<root><device><friendlyName>LG salón</friendlyName><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/control</controlURL></service></serviceList></device></root>";
        assert_eq!(parse_device(xml, &base, ip).unwrap().name, "LG salón");
        assert!(
            parse_device(
                &xml.replace("/control", "http://192.168.1.21/control"),
                &base,
                ip
            )
            .is_err()
        );
        let body = soap(
            "urn:schemas-upnp-org:service:AVTransport:1",
            "SetAVTransportURI",
            &[("CurrentURI", "http://host/a?x=1&y=2".into())],
        );
        let doc = roxmltree::Document::parse(&body).unwrap();
        assert_eq!(text(&doc, "CurrentURI"), Some("http://host/a?x=1&y=2"));
        assert_eq!(seconds("01:02:03.5"), 3723.5);
    }
}
