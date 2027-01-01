//! Subtitles for a Chromecast. Its player ignores the ones inside a video, so
//! they are read from the file's own index and served as separate WebVTT.
use reqwest::{StatusCode, header::RANGE};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::task::{AbortHandle, JoinSet};

/// A track is published in growing pieces: the next minutes first, then more,
/// then all of it. Reading every line of a film from the cloud takes minutes.
pub const STAGES: usize = 3;
const AHEAD: [f64; STAGES - 1] = [180.0, 1200.0];
/// Simultaneous reads. The cloud limits requests, and the video needs them too.
const READERS: usize = 8;
const LINE: u64 = 1500;
const GAP: u64 = 256 * 1024;
const GROUP: u64 = 2 * 1024 * 1024;
const MAX_INDEX: u64 = 16 * 1024 * 1024;
const UNREADABLE: &str = "No se pudieron leer los subtítulos de este vídeo.";

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A subtitle file: a path on this computer or an address of the library.
    File(String),
    /// A text track inside a Matroska video, by track number.
    Matroska(u64),
}
#[derive(Clone, Debug)]
pub struct Track {
    pub title: String,
    pub detail: String,
    pub language: String,
    pub source: Source,
}
/// Only text can be converted; picture subtitles cannot.
pub fn readable_file(location: &str) -> bool {
    let path = location.split(['?', '#']).next().unwrap_or(location);
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "srt" | "vtt" | "ass" | "ssa"
        )
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    Off,
    /// Nothing to show yet.
    Preparing,
    Ready,
    Failed,
}
#[derive(Default)]
struct State {
    selected: Option<usize>,
    texts: HashMap<(usize, usize), Arc<str>>,
    failed: bool,
    task: Option<AbortHandle>,
}
pub struct Captions {
    pub tracks: Vec<Track>,
    input: Input,
    cache: Option<(PathBuf, String)>,
    state: Mutex<State>,
    runtime: tokio::runtime::Handle,
}
impl Captions {
    /// `cache` is a folder and the identity of the title inside it.
    pub fn new(
        tracks: Vec<Track>,
        url: &str,
        header: &str,
        cache: Option<(PathBuf, String)>,
    ) -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            tracks,
            input: Input::new(url, header)?,
            cache,
            state: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
        }))
    }
    pub fn selected(&self) -> Option<usize> {
        self.state.lock().unwrap().selected
    }
    pub fn select(self: &Arc<Self>, track: Option<usize>, position: f64) {
        let track = track.filter(|t| *t < self.tracks.len());
        let mut state = self.state.lock().unwrap();
        if state.selected == track && !state.failed {
            return;
        }
        if let Some(task) = state.task.take() {
            task.abort();
        }
        state.selected = track;
        state.failed = false;
        let Some(track) = track else { return };
        if state.texts.contains_key(&(track, STAGES - 1)) {
            return;
        }
        // Partial pieces belong to another position.
        state.texts.retain(|(t, _), _| *t != track);
        let this = self.clone();
        state.task = Some(
            self.runtime
                .spawn(async move {
                    if this.load(track, position).await.is_err() {
                        let mut state = this.state.lock().unwrap();
                        if state.selected == Some(track) {
                            state.failed = true;
                        }
                    }
                })
                .abort_handle(),
        );
    }
    pub fn progress(&self) -> Progress {
        let state = self.state.lock().unwrap();
        match state.selected {
            None => Progress::Off,
            Some(_) if state.failed => Progress::Failed,
            Some(t) if (0..STAGES).any(|s| state.texts.contains_key(&(t, s))) => Progress::Ready,
            _ => Progress::Preparing,
        }
    }
    /// The receiver's track to show now: the most complete piece available.
    pub fn active(&self) -> Option<usize> {
        let state = self.state.lock().unwrap();
        let track = state.selected?;
        (0..STAGES)
            .rev()
            .find(|stage| state.texts.contains_key(&(track, *stage)))
            .map(|stage| track * STAGES + stage + 1)
    }
    /// A piece of the track with this receiver identifier, if it exists already.
    pub fn text(&self, id: usize) -> Option<Arc<str>> {
        let id = id.checked_sub(1)?;
        let state = self.state.lock().unwrap();
        state.texts.get(&(id / STAGES, id % STAGES)).cloned()
    }
    pub fn close(&self) {
        if let Some(task) = self.state.lock().unwrap().task.take() {
            task.abort();
        }
    }
    fn publish(&self, track: usize, stage: usize, cues: &[Cue]) -> Arc<str> {
        let text: Arc<str> = webvtt(cues).into();
        let mut state = self.state.lock().unwrap();
        state.texts.insert((track, stage), text.clone());
        text
    }
    async fn load(&self, track: usize, position: f64) -> Result<(), String> {
        let number = match &self.tracks[track].source {
            Source::File(location) => {
                let bytes = self.input.at(location)?.all().await?;
                self.publish(track, STAGES - 1, &parse_file(location, &decode(&bytes)));
                return Ok(());
            }
            Source::Matroska(number) => *number,
        };
        let index = Index::read(&self.input, number).await?;
        let cached = self.cache.as_ref().map(|(folder, title)| {
            let key = format!("{title}|{number}|{}|{}", index.position, index.lines.len());
            let name = format!("{}.vtt", crate::sources::stable_id(&key));
            folder.join(name)
        });
        if let Some(path) = &cached
            && let Ok(text) = tokio::fs::read_to_string(path).await
            && text.starts_with("WEBVTT")
        {
            let mut state = self.state.lock().unwrap();
            state.texts.insert((track, STAGES - 1), text.into());
            return Ok(());
        }
        let index = Arc::new(index);
        let mut phases: [Vec<Vec<Line>>; STAGES] = Default::default();
        for group in groups(&index.lines) {
            let at = group[0].start;
            let phase = if at < position - 15.0 {
                STAGES - 1
            } else {
                AHEAD
                    .iter()
                    .position(|ahead| at < position + ahead)
                    .unwrap_or(STAGES - 1)
            };
            phases[phase].push(group);
        }
        let (mut cues, mut lost) = (Vec::new(), 0);
        for (stage, groups) in phases.into_iter().enumerate() {
            let mut waiting = groups.into_iter();
            let mut running = JoinSet::new();
            loop {
                while running.len() < READERS
                    && let Some(group) = waiting.next()
                {
                    let (index, input) = (index.clone(), self.input.clone());
                    running.spawn(async move { index.cues(&input, &group).await });
                }
                match running.join_next().await {
                    Some(Ok((found, missing))) => {
                        cues.extend(found);
                        lost += missing;
                    }
                    Some(Err(_)) => return Err(UNREADABLE.into()),
                    None => break,
                }
            }
            if lost * 5 > index.lines.len() || (stage == STAGES - 1 && cues.is_empty()) {
                return Err(UNREADABLE.into());
            }
            let text = self.publish(track, stage, &cues);
            if stage == STAGES - 1
                && lost == 0
                && let Some(path) = &cached
            {
                // Only saves the next wait: a full disk must not stop the subtitles.
                if let Some(folder) = path.parent() {
                    let _ = tokio::fs::create_dir_all(folder).await;
                }
                let _ = tokio::fs::write(path, text.as_bytes()).await;
            }
        }
        Ok(())
    }
}
impl Drop for Captions {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
enum Place {
    Disk(PathBuf),
    Web(reqwest::Url),
}
#[derive(Clone)]
struct Input {
    client: reqwest::Client,
    place: Place,
}
impl Input {
    fn new(url: &str, header: &str) -> Result<Self, String> {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(value) = header.strip_prefix("Authorization: ") {
            let value = value.parse().map_err(|_| "Sesión no válida.")?;
            headers.insert("Authorization", value);
        }
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| UNREADABLE)?;
        let place = Self::place(url)?;
        Ok(Self { client, place })
    }
    fn place(location: &str) -> Result<Place, String> {
        if Path::new(location).is_absolute() {
            return Ok(Place::Disk(location.into()));
        }
        Ok(Place::Web(
            reqwest::Url::parse(location).map_err(|_| UNREADABLE)?,
        ))
    }
    /// Another file of the same library. The session never leaves its server.
    fn at(&self, location: &str) -> Result<Self, String> {
        let place = Self::place(location)?;
        if let (Place::Web(ours), Place::Web(other)) = (&self.place, &place)
            && ours.origin() != other.origin()
        {
            return Err(UNREADABLE.into());
        }
        Ok(Self {
            client: self.client.clone(),
            place,
        })
    }
    async fn all(&self) -> Result<Vec<u8>, String> {
        match &self.place {
            Place::Disk(path) => {
                let size = tokio::fs::metadata(path).await.map_err(|_| UNREADABLE)?;
                if size.len() > MAX_INDEX {
                    return Err(UNREADABLE.into());
                }
                tokio::fs::read(path).await.map_err(|_| UNREADABLE.into())
            }
            Place::Web(url) => {
                let response = self.client.get(url.clone()).send().await;
                let response = response
                    .and_then(|r| r.error_for_status())
                    .map_err(|_| UNREADABLE)?;
                body(response, MAX_INDEX).await
            }
        }
    }
    /// Up to `size` bytes; fewer at the end of the file.
    async fn read(&self, from: u64, size: u64) -> Result<Vec<u8>, String> {
        let url = match &self.place {
            Place::Disk(path) => {
                use tokio::io::{AsyncReadExt, AsyncSeekExt};
                let mut file = tokio::fs::File::open(path).await.map_err(|_| UNREADABLE)?;
                file.seek(std::io::SeekFrom::Start(from))
                    .await
                    .map_err(|_| UNREADABLE)?;
                let mut bytes = Vec::new();
                file.take(size)
                    .read_to_end(&mut bytes)
                    .await
                    .map_err(|_| UNREADABLE)?;
                return Ok(bytes);
            }
            Place::Web(url) => url,
        };
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(600 * attempt)).await;
            }
            let range = format!("bytes={from}-{}", from + size.max(1) - 1);
            let request = self.client.get(url.clone()).header(RANGE, range);
            if let Ok(response) = request.send().await
                && response.status() == StatusCode::PARTIAL_CONTENT
                && let Ok(bytes) = body(response, size).await
            {
                return Ok(bytes);
            }
        }
        Err(UNREADABLE.into())
    }
}
async fn body(mut response: reqwest::Response, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNREADABLE)? {
        if (bytes.len() + chunk.len()) as u64 > limit {
            return Err(UNREADABLE.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

// Matroska: only what is needed to find and read one text track.
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CUES: u32 = 0x1C53_BB6B;
const CLUSTER: u32 = 0x1F43_B675;

/// Identifier and where the contents start and end, which may be past the buffer.
fn element(bytes: &[u8], at: usize) -> Option<(u32, usize, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 4 {
        return None;
    }
    let id = bytes
        .get(at..at + length)?
        .iter()
        .fold(0u32, |id, b| id << 8 | u32::from(*b));
    let (size, start) = number(bytes, at + length)?;
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    Some((id, start, start.saturating_add(size)))
}
/// A variable-length number and the offset after it. Unknown sizes are the maximum.
fn number(bytes: &[u8], at: usize) -> Option<(u64, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let rest = bytes.get(at + 1..at + length)?;
    let head = u64::from(first) & ((1 << (8 - length)) - 1);
    let value = rest.iter().fold(head, |v, b| v << 8 | u64::from(*b));
    let unknown = value == (1 << (7 * length)) - 1;
    Some((if unknown { u64::MAX } else { value }, at + length))
}
/// Complete children of an element.
fn children(bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (id, start, end) = element(bytes, at)?;
        at = end;
        Some((id, bytes.get(start..end)?))
    })
}
fn child(bytes: &[u8], id: u32) -> Option<&[u8]> {
    children(bytes).find(|c| c.0 == id).map(|c| c.1)
}
fn unsigned(bytes: &[u8]) -> u64 {
    let last = &bytes[bytes.len().saturating_sub(8)..];
    last.iter().fold(0, |v, b| v << 8 | u64::from(*b))
}
fn uint(bytes: &[u8], id: u32) -> Option<u64> {
    child(bytes, id).map(unsigned)
}

/// Where one line of text is, from the index of the file.
#[derive(Clone, Debug)]
struct Line {
    start: f64,
    duration: Option<f64>,
    /// Offset without the header of its cluster, whose length is not indexed.
    offset: u64,
}
struct Index {
    track: u64,
    styled: bool,
    /// Bytes removed from the start of every block by the muxer.
    prefix: Vec<u8>,
    /// Nanoseconds in a unit of time.
    scale: f64,
    position: u64,
    lines: Vec<Line>,
}
impl Index {
    async fn read(input: &Input, track: u64) -> Result<Self, String> {
        let head = input.read(0, 64 * 1024).await?;
        let (_, _, header) = element(&head, 0).ok_or(UNREADABLE)?;
        let (id, segment, _) = element(&head, header).ok_or(UNREADABLE)?;
        if id != SEGMENT {
            return Err(UNREADABLE.into());
        }
        let mut places = HashMap::new();
        let mut at = segment;
        while let Some((id, start, end)) = element(&head, at) {
            if id == CLUSTER {
                break;
            }
            places.insert(id, at as u64);
            if id == SEEK_HEAD
                && let Some(seeks) = head.get(start..end)
            {
                for (_, seek) in children(seeks).filter(|c| c.0 == 0x4DBB) {
                    if let (Some(id), Some(position)) = (uint(seek, 0x53AB), uint(seek, 0x53AC)) {
                        places
                            .entry(id as u32)
                            .or_insert((segment as u64).saturating_add(position));
                    }
                }
            }
            at = end;
        }
        let place = |id| places.get(&id).copied().ok_or(UNREADABLE);
        let (tracks, info, position) = (place(TRACKS)?, places.get(&INFO), place(CUES)?);
        let tracks = section(input, tracks, TRACKS).await?;
        let scale = match info {
            Some(at) => uint(&section(input, *at, INFO).await?, 0x2A_D7B1),
            None => None,
        };
        let scale = scale.unwrap_or(1_000_000) as f64;
        let entry = children(&tracks)
            .filter(|c| c.0 == 0xAE)
            .map(|c| c.1)
            .find(|entry| uint(entry, 0xD7) == Some(track))
            .ok_or(UNREADABLE)?;
        let codec = child(entry, 0x86).unwrap_or_default();
        let styled = match codec {
            b"S_TEXT/ASS" | b"S_TEXT/SSA" | b"S_ASS" | b"S_SSA" => true,
            b"S_TEXT/UTF8" | b"S_TEXT/ASCII" | b"S_TEXT/WEBVTT" => false,
            _ => return Err(UNREADABLE.into()),
        };
        let mut prefix = Vec::new();
        for (_, encoding) in child(entry, 0x6D80).into_iter().flat_map(children) {
            let packed = child(encoding, 0x5034).ok_or(UNREADABLE)?;
            if uint(packed, 0x4254) != Some(3) {
                return Err(UNREADABLE.into());
            }
            prefix = child(packed, 0x4255).unwrap_or_default().to_vec();
        }
        let cues = section(input, position, CUES).await?;
        let mut lines = Vec::new();
        for (_, point) in children(&cues).filter(|c| c.0 == 0xBB) {
            let Some(time) = uint(point, 0xB3) else {
                continue;
            };
            for (_, place) in children(point).filter(|c| c.0 == 0xB7) {
                if uint(place, 0xF7) == Some(track)
                    && let (Some(cluster), Some(inside)) = (uint(place, 0xF1), uint(place, 0xF0))
                {
                    lines.push(Line {
                        start: time as f64 * scale / 1e9,
                        duration: uint(place, 0xB2).map(|d| d as f64 * scale / 1e9),
                        offset: (segment as u64)
                            .saturating_add(cluster)
                            .saturating_add(inside),
                    });
                }
            }
        }
        if lines.is_empty() {
            return Err(UNREADABLE.into());
        }
        lines.sort_by_key(|l| l.offset);
        Ok(Self {
            track,
            styled,
            prefix,
            scale,
            position,
            lines,
        })
    }
    /// Reads neighbouring lines at once. Also gives how many could not be read.
    async fn cues(&self, input: &Input, group: &[Line]) -> (Vec<Cue>, usize) {
        let from = group[0].offset;
        let size = group[group.len() - 1].offset - from + LINE;
        let Ok(bytes) = input.read(from, size).await else {
            return (vec![], group.len());
        };
        let mut cues = Vec::new();
        let mut lost = 0;
        for line in group {
            let at = (line.offset - from) as usize;
            let found = match self.block(&bytes, at) {
                Found::Text(text, duration) => Some((text, duration)),
                // A long line, such as one with many style changes.
                Found::Cut(length) if length <= 256 * 1024 => input
                    .read(line.offset, length as u64)
                    .await
                    .ok()
                    .and_then(|bytes| match self.block(&bytes, 0) {
                        Found::Text(text, duration) => Some((text, duration)),
                        _ => None,
                    }),
                _ => None,
            };
            let Some((text, duration)) = found else {
                lost += 1;
                continue;
            };
            let duration = line.duration.or(duration).unwrap_or(4.0);
            let end = line.start + duration;
            cues.extend(if self.styled {
                styled(text.splitn(9, ',').nth(8).unwrap_or(""), line.start, end)
            } else {
                plain(&text, line.start, end)
            });
        }
        (cues, lost)
    }
    /// The block after a cluster header of unknown length. Its track number and
    /// structure tell the right offset apart.
    fn block(&self, bytes: &[u8], at: usize) -> Found {
        let mut cut = None;
        for header in 5..=12 {
            let Some((id, start, end)) = element(bytes, at + header) else {
                continue;
            };
            if !matches!(id, 0xA0 | 0xA3) {
                continue;
            }
            let Some(content) = bytes.get(start..end) else {
                if self.ours(id, bytes.get(start..).unwrap_or_default()) {
                    cut = Some(end - at);
                }
                continue;
            };
            let block = if id == 0xA0 {
                child(content, 0xA1)
            } else {
                Some(content)
            };
            let duration = (id == 0xA0).then(|| uint(content, 0x9B)).flatten();
            if let Some((number, data)) = block.and_then(|b| number(b, 0).map(|n| (n, b)))
                && number.0 == self.track
                // No lacing: text blocks hold a single line.
                && data.get(number.1 + 2).is_some_and(|flags| flags & 0x06 == 0)
            {
                let mut text = self.prefix.clone();
                text.extend_from_slice(&data[number.1 + 3..]);
                return Found::Text(
                    String::from_utf8_lossy(&text)
                        .trim_end_matches('\0')
                        .to_owned(),
                    duration.map(|d| d as f64 * self.scale / 1e9),
                );
            }
        }
        cut.map_or(Found::Nothing, Found::Cut)
    }
    fn ours(&self, id: u32, content: &[u8]) -> bool {
        let block = if id == 0xA0 {
            match element(content, 0) {
                Some((0xA1, start, _)) => content.get(start..).unwrap_or_default(),
                _ => return false,
            }
        } else {
            content
        };
        number(block, 0).is_some_and(|n| n.0 == self.track)
    }
}
enum Found {
    Text(String, Option<f64>),
    Cut(usize),
    Nothing,
}
async fn section(input: &Input, at: u64, expected: u32) -> Result<Vec<u8>, String> {
    let mut bytes = input.read(at, 64 * 1024).await?;
    let (id, start, end) = element(&bytes, 0).ok_or(UNREADABLE)?;
    if id != expected || end as u64 > MAX_INDEX {
        return Err(UNREADABLE.into());
    }
    if end > bytes.len() {
        let missing = (end - bytes.len()) as u64;
        bytes.extend(input.read(at + bytes.len() as u64, missing).await?);
    }
    bytes
        .get(start..end)
        .map(<[u8]>::to_vec)
        .ok_or(UNREADABLE.into())
}
/// Joins lines that are close together in the file into a single read.
fn groups(lines: &[Line]) -> Vec<Vec<Line>> {
    let mut groups: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        match groups.last_mut() {
            Some(group)
                if line.offset - group[group.len() - 1].offset <= GAP
                    && line.offset - group[0].offset <= GROUP =>
            {
                group.push(line.clone());
            }
            _ => groups.push(vec![line.clone()]),
        }
    }
    groups.sort_by(|a, b| a[0].start.total_cmp(&b[0].start));
    groups
}

#[derive(Clone, Debug, PartialEq)]
struct Cue {
    start: f64,
    end: f64,
    /// Shown at the top, away from what the picture already says below.
    top: bool,
    text: String,
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn cue(text: String, top: bool, start: f64, end: f64) -> Option<Cue> {
    // An empty line would end the cue early.
    let text = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty() && end > start && start >= 0.0).then_some(Cue {
        start,
        end,
        top,
        text,
    })
}
/// Removes `{\…}` marks. Gives the text, if it goes at the top and if it is a drawing.
fn unmarked(text: &str) -> (String, bool, bool) {
    let (mut out, mut top, mut drawing) = (String::new(), false, false);
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{\\") {
        out.push_str(before);
        let Some((marks, next)) = after.split_once('}') else {
            return (out, top, drawing);
        };
        for mark in marks.split('\\') {
            top |= matches!(mark.trim(), "an7" | "an8" | "an9");
            drawing |= mark
                .strip_prefix('p')
                .and_then(|n| n.trim().parse::<u8>().ok())
                .is_some_and(|n| n > 0);
        }
        rest = next;
    }
    out.push_str(rest);
    (out, top, drawing)
}
fn styled(text: &str, start: f64, end: f64) -> Option<Cue> {
    let (text, top, drawing) = unmarked(text);
    if drawing {
        return None;
    }
    let text = text
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ");
    cue(escape(&text), top, start, end)
}
/// SRT and WebVTT text. Keeps italics, bold and underline; drops other tags.
fn plain(text: &str, start: f64, end: f64) -> Option<Cue> {
    let (text, top, drawing) = unmarked(text);
    if drawing {
        return None;
    }
    let mut out = String::new();
    let mut open: Vec<char> = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('<') {
        out.push_str(&entities(&rest[..at]));
        let after = &rest[at + 1..];
        let tag = after
            .split_once('>')
            .filter(|(tag, _)| tag.starts_with(|c: char| c == '/' || c.is_ascii_alphanumeric()));
        let Some((tag, next)) = tag else {
            out.push_str("&lt;");
            rest = after;
            continue;
        };
        let name = tag.to_ascii_lowercase();
        match name.as_str() {
            "i" | "b" | "u" => {
                out.push_str(&format!("<{name}>"));
                open.extend(name.chars());
            }
            "/i" | "/b" | "/u" if open.last() == name.chars().last().as_ref() => {
                out.push_str(&format!("<{name}>"));
                open.pop();
            }
            _ => {}
        }
        rest = next;
    }
    out.push_str(&entities(rest));
    while let Some(tag) = open.pop() {
        out.push_str(&format!("</{tag}>"));
    }
    cue(out, top, start, end)
}
/// Escapes text that may already carry WebVTT entities.
fn entities(text: &str) -> String {
    let mut text = escape(text);
    for name in ["amp", "lt", "gt", "nbsp", "lrm", "rlm"] {
        text = text.replace(&format!("&amp;{name};"), &format!("&{name};"));
    }
    text
}
fn seconds(time: &str) -> Option<f64> {
    time.trim()
        .replace(',', ".")
        .split(':')
        .try_fold(0.0, |total, part| {
            part.trim().parse::<f64>().ok().map(|p| total * 60.0 + p)
        })
}
fn parse_file(location: &str, text: &str) -> Vec<Cue> {
    let path = location.split(['?', '#']).next().unwrap_or(location);
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ass") || lower.ends_with(".ssa") {
        return text
            .lines()
            .filter_map(|line| {
                let fields: Vec<_> = line.strip_prefix("Dialogue:")?.splitn(10, ',').collect();
                styled(
                    fields.get(9)?,
                    seconds(fields.get(1)?)?,
                    seconds(fields.get(2)?)?,
                )
            })
            .collect();
    }
    let mut cues = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some((from, to)) = line.split_once("-->") else {
            continue;
        };
        let body: Vec<_> = lines
            .by_ref()
            .take_while(|l| !l.trim().is_empty())
            .collect();
        // WebVTT writes the position after the time.
        let to = to.split_whitespace().next().unwrap_or("");
        if let (Some(from), Some(to)) = (seconds(from), seconds(to)) {
            cues.extend(plain(&body.join("\n"), from, to));
        }
    }
    cues
}
/// Subtitle files without a declared encoding are UTF-8 or Western Windows.
fn decode(bytes: &[u8]) -> String {
    let wide = |order: fn([u8; 2]) -> u16| {
        let units: Vec<_> = bytes[2..]
            .as_chunks()
            .0
            .iter()
            .map(|pair| order(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => return wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    const HIGH: [char; 32] = [
        '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            _ => char::from(*b),
        })
        .collect()
}
fn webvtt(cues: &[Cue]) -> String {
    let mut sorted = cues.to_vec();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Styled subtitles repeat a line in layers or frame by frame: show it once.
    let mut joined: Vec<Cue> = Vec::new();
    let mut last: HashMap<String, usize> = HashMap::new();
    for cue in sorted {
        if let Some(previous) = last.get(&cue.text).map(|i| &mut joined[*i])
            && previous.top == cue.top
            && cue.start <= previous.end + 0.05
        {
            previous.end = previous.end.max(cue.end);
            continue;
        }
        last.insert(cue.text.clone(), joined.len());
        joined.push(cue);
    }
    let time = |seconds: f64| {
        let ms = (seconds * 1000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02}.{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let mut out = String::from("WEBVTT\n");
    for cue in joined {
        out.push_str(&format!(
            "\n{} --> {}{}\n{}\n",
            time(cue.start),
            time(cue.end),
            if cue.top { " line:5%" } else { "" },
            cue.text
        ));
    }
    out
}

#[cfg(test)]
#[path = "captions_tests.rs"]
mod tests;
