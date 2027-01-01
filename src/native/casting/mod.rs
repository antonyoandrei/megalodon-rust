//! LAN receivers are discovered only on request. A relay exposes one temporary media session,
//! never a library credential or a general-purpose proxy.
pub mod captions;
mod cast;
mod dlna;
mod relay;

use super::{data, jellyfin::Library};
use captions::Captions;
pub use relay::{Origin, Relay, sendable};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Device {
    pub name: String,
    pub ip: Ipv4Addr,
    pub kind: Kind,
}
#[derive(Clone)]
pub enum Kind {
    Cast(u16),
    Dlna { control: String, service: String },
}
impl Device {
    pub fn protocol(&self) -> &'static str {
        match self.kind {
            Kind::Cast(_) => "Chromecast",
            Kind::Dlna { .. } => "Reproductor de la TV (DLNA)",
        }
    }
    pub fn key(&self) -> String {
        format!("{}:{}", self.protocol(), self.ip)
    }
}
pub fn local_address(ip: Ipv4Addr) -> Result<Ipv4Addr, String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|_| "No se pudo abrir la conexión de red.")?;
    socket
        .connect((ip, 9))
        .map_err(|_| "El receptor no está en una red accesible.")?;
    match socket
        .local_addr()
        .map_err(|_| "No se pudo identificar la red.")?
        .ip()
    {
        IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Ok(ip),
        _ => Err("Conecta ambos dispositivos a la misma red local.".into()),
    }
}
pub fn lan_ip(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

/// A short technical record of the last session, kept on this computer, to find
/// out why a receiver fails. Never titles, addresses or credentials.
fn trace(line: &str) {
    use std::io::Write;
    if cfg!(test) {
        return;
    }
    static LOG: std::sync::Mutex<Option<(std::fs::File, Instant, u32)>> =
        std::sync::Mutex::new(None);
    let mut log = LOG.lock().unwrap();
    if log.is_none() || line == NEW_SESSION {
        let path = data::data_dir().join("casting.log");
        *log = std::fs::File::create(path)
            .ok()
            .map(|file| (file, Instant::now(), 0));
    }
    if let Some((file, since, lines)) = log.as_mut()
        && *lines < 5000
    {
        *lines += 1;
        let _ = writeln!(file, "{:8.2} {line}", since.elapsed().as_secs_f64());
    }
}
const NEW_SESSION: &str = "new session";

pub async fn discover() -> Result<Vec<Device>, String> {
    let (cast, dlna) = tokio::join!(discover_cast(), dlna::discover());
    if cast.is_err() && dlna.is_err() {
        return Err(
            "No se pudo buscar en la red local. Comprueba la conexión y el firewall.".into(),
        );
    }
    let mut devices = cast.unwrap_or_default();
    devices.extend(dlna.unwrap_or_default());
    // A TV's own player opens more formats than its Chromecast: offer it first.
    devices.sort_by_key(|d| (d.name.to_lowercase(), matches!(d.kind, Kind::Cast(_))));
    devices.dedup_by_key(|d| d.key());
    Ok(devices)
}
async fn discover_cast() -> Result<Vec<Device>, String> {
    use mdns_sd::{ServiceDaemon, ServiceEvent};
    let daemon = ServiceDaemon::new().map_err(|_| "No se pudo buscar Chromecast.")?;
    let events = daemon
        .browse("_googlecast._tcp.local.")
        .map_err(|_| "No se pudo buscar Chromecast.")?;
    let mut devices = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.recv_async()).await {
        if let ServiceEvent::ServiceResolved(info) = event {
            // Bit 0 is video output; Chromecast Audio is not a video target.
            let video = info
                .get_property_val_str("ca")
                .and_then(|s| s.parse::<u32>().ok())
                .is_none_or(|v| v & 1 != 0);
            if video && let Some(ip) = info.get_addresses_v4().into_iter().find(|ip| lan_ip(*ip)) {
                devices.push(Device {
                    name: info
                        .get_property_val_str("fn")
                        .unwrap_or("Chromecast")
                        .to_owned(),
                    ip,
                    kind: Kind::Cast(info.get_port()),
                });
            }
        }
    }
    let _ = daemon.stop_browse("_googlecast._tcp.local.");
    let _ = daemon.shutdown();
    Ok(devices)
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Pause(bool),
    Seek(f64),
    Stop,
}
#[derive(Clone, Default)]
pub struct Status {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    /// The receiver has nothing left to play.
    pub ended: bool,
    /// It says the video reached its end, rather than being stopped.
    pub finished: bool,
}
pub enum Event {
    Connected,
    Status(Status),
    Failed(String),
    Ended,
}

pub struct Remote {
    pub device: Device,
    pub relay: Relay,
    pub status: Status,
    pub connected: bool,
    pub playback: data::Playback,
    /// Only for receivers that need their subtitles sent apart.
    pub captions: Option<Arc<Captions>>,
    pub events: mpsc::Receiver<Event>,
    commands: mpsc::Sender<Command>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Remote {
    pub fn command(&self, command: Command) {
        let _ = self.commands.send(command);
    }
    pub fn shutdown(&mut self) {
        self.command(Command::Stop);
        self.relay.close();
    }
    /// For closing the app: the receiver must hear it before the process ends.
    pub fn take_worker(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.worker.take()
    }
    pub fn finish(&mut self) {
        self.shutdown();
        // Every socket operation has a deadline. Do not freeze the UI waiting for a TV.
        if self.worker.as_ref().is_some_and(|w| w.is_finished())
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}
impl Drop for Remote {
    fn drop(&mut self) {
        self.finish();
    }
}

pub async fn start(
    origin: Origin,
    playback: data::Playback,
    device: Device,
    start: f64,
    captions: Option<Arc<Captions>>,
) -> Result<Remote, String> {
    trace(NEW_SESSION);
    trace(&format!("{}, from {start:.0} s", device.protocol()));
    let local = local_address(device.ip)?;
    let captions = captions.filter(|_| matches!(device.kind, Kind::Cast(_)));
    let relay = match Relay::start(origin, &playback, local, Some(device.ip), start).await {
        Ok(relay) => relay,
        Err(error) => {
            if let Some(captions) = &captions {
                captions.close();
            }
            return Err(error);
        }
    };
    if let Some(captions) = &captions {
        relay.caption(captions.clone());
    }
    let (commands, rx) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let address = SocketAddr::from((
        device.ip,
        match device.kind {
            Kind::Cast(port) => port,
            _ => 0,
        },
    ));
    let selected = device.clone();
    let url = relay.media_url();
    let mime = relay.mime.clone();
    let title = playback.item.name.clone();
    let tracks = captions.as_ref().map_or_else(Vec::new, |captions| {
        cast::text_tracks(&captions.tracks, |id| relay.caption_url(id))
    });
    let texts = captions.clone();
    let duration = playback.item.run_time_ticks.unwrap_or(0) as f64 / 10_000_000.0;
    let worker = std::thread::Builder::new()
        .name("megalodon-cast".into())
        .spawn(move || {
            let run = || -> Result<(), String> {
                let stopped = std::cell::Cell::new(false);
                let cancelled = || {
                    if matches!(
                        rx.try_recv(),
                        Ok(Command::Stop) | Err(mpsc::TryRecvError::Disconnected)
                    ) {
                        stopped.set(true);
                    }
                    stopped.get()
                };
                let mut backend = match &selected.kind {
                    Kind::Cast(_) => Backend::Cast(Box::new(cast::Connection::open(
                        address, &url, &mime, &title, start, duration, tracks,
                    )?)),
                    Kind::Dlna { control, service } => Backend::Dlna(dlna::Connection::open(
                        control, service, &url, &mime, &title, start, &cancelled,
                    )?),
                };
                // Cancelled while the receiver was connecting: stop only this session.
                if cancelled() {
                    let _ = backend.command(Command::Stop);
                    return Ok(());
                }
                let _ = tx.send(Event::Connected);
                let mut last_poll = Instant::now() - Duration::from_secs(3);
                let mut shown = None;
                loop {
                    let active = texts.as_ref().and_then(|t| t.active());
                    if active != shown {
                        shown = active;
                        backend.show_text(active)?;
                    }
                    match rx.recv_timeout(Duration::from_millis(150)) {
                        Ok(command) => {
                            // A refused pause or jump must not end the video. If the
                            // receiver is gone, its status will say so.
                            let result = backend.command(command);
                            if matches!(command, Command::Stop) {
                                return result;
                            }
                            last_poll = Instant::now() - Duration::from_secs(3);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            let _ = backend.command(Command::Stop);
                            return Ok(());
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if last_poll.elapsed() >= Duration::from_secs(2) {
                        let status = backend.status()?;
                        let ended = status.ended;
                        let _ = tx.send(Event::Status(status));
                        if ended {
                            let _ = tx.send(Event::Ended);
                            return Ok(());
                        }
                        last_poll = Instant::now();
                    }
                }
            };
            if let Err(error) = run() {
                trace(&format!("failed: {error}"));
                let _ = tx.send(Event::Failed(error));
            }
        })
        .map_err(|_| "No se pudo iniciar la transmisión.")?;
    let mut remote_playback = playback;
    remote_playback.start = start;
    remote_playback.session_id.clone_from(&relay.session);
    remote_playback.source_id.clone_from(&relay.source);
    Ok(Remote {
        device,
        status: Status {
            position: start,
            duration,
            ..Default::default()
        },
        connected: false,
        playback: remote_playback,
        captions,
        relay,
        events,
        commands,
        worker: Some(worker),
    })
}
enum Backend {
    Cast(Box<cast::Connection>),
    Dlna(dlna::Connection),
}
impl Backend {
    fn command(&mut self, command: Command) -> Result<(), String> {
        match self {
            Self::Cast(c) => c.command(command),
            Self::Dlna(c) => c.command(command),
        }
    }
    fn show_text(&mut self, track: Option<usize>) -> Result<(), String> {
        match self {
            Self::Cast(c) => c.show_text(track),
            Self::Dlna(_) => Ok(()),
        }
    }
    fn status(&mut self) -> Result<Status, String> {
        match self {
            Self::Cast(c) => c.status(),
            Self::Dlna(c) => c.status(),
        }
    }
}
