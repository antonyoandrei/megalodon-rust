//! Everything personal travels with the library: profiles, progress, favourites,
//! hidden titles, settings and the exact images and facts of every title live in
//! `.megalodon-state/devices`, next to the media.
//!
//! Each device writes only its own two files and reads everyone else's, so no
//! device can overwrite another. The most recent change to each thing wins.
//! Titles are known by their path in the library: internal ids depend on how
//! each computer is connected. Credentials and provider keys never leave it.
use super::{
    data::{Preferences, ProfileSettings},
    drive, files,
    history::Watch,
    metadata::{self, Choices, EpisodeInfo, Patch},
    sources::{self, Kind, Source},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};
use unicode_normalization::UnicodeNormalization;

pub const FOLDER: &str = ".megalodon-state";
const KINDS: [&str; 3] = ["Primary", "Backdrop", "Logo"];
/// The name a profile has until somebody writes theirs.
const UNNAMED: &str = "Mi perfil";

/// Where the shared state lives: «» for the library root, or the folder that
/// already holds it. A device connected to the whole Drive and another one
/// connected to a folder inside it have to meet in the same place.
pub fn root<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let marker = format!("{FOLDER}/");
    paths
        .filter_map(|path| {
            let at = path.find(&marker)?;
            let root = &path[..at];
            (root.is_empty() || root.ends_with('/')).then(|| {
                let current = path[at + marker.len()..].starts_with("devices/");
                (!current, root.matches('/').count(), root)
            })
        })
        .min()
        .map(|(_, _, root)| root.to_owned())
        .unwrap_or_default()
}
/// The name of a title shared by every device: its path from the shared folder.
pub fn title_path(path: &str, root: &str) -> String {
    let clean = |s: &str| -> String {
        s.replace('\\', "/")
            .nfc()
            .collect::<String>()
            .to_lowercase()
    };
    let path = clean(path);
    match path.strip_prefix(&clean(root)) {
        Some(inside) => inside.to_owned(),
        None => format!("/{path}"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// When it changed, in milliseconds.
    pub at: u64,
    /// `null` records that it was removed.
    pub value: Value,
    /// Already reflected in this device's own data. Never shared.
    #[serde(skip)]
    pub applied: bool,
    /// How this device holds it when it cannot hold it as written (an older
    /// version, a last profile that must stay). That is not a change of its own.
    #[serde(skip)]
    pub local: Option<Value>,
}
impl Entry {
    fn held(&self) -> &Value {
        self.local.as_ref().unwrap_or(&self.value)
    }
}
pub type Entries = BTreeMap<String, Entry>;
/// What a device found out about a title. One device looks after each title, so
/// everybody sees the same poster instead of each computer choosing its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Title {
    /// The image preferences it was chosen with.
    pub basis: u64,
    /// Whether TMDB could be consulted.
    pub strength: u8,
    pub created: u64,
    pub origin: String,
    pub at: u64,
    pub facts: Patch,
    #[serde(default)]
    pub episodes: BTreeMap<String, EpisodeInfo>,
}
pub type Titles = BTreeMap<String, Title>;

#[derive(Serialize, Deserialize)]
struct Document<T> {
    schema: u32,
    device: String,
    entries: T,
}
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    adopted: bool,
    unsent: bool,
    unsent_titles: bool,
    entries: Entries,
    applied: Vec<String>,
    #[serde(default)]
    local: BTreeMap<String, Value>,
}

/// This device's copy of the shared state, kept on disk to open without waiting.
#[derive(Default)]
pub struct Ledger {
    pub device: String,
    pub source: String,
    /// The shared state has been read at least once. Until then nothing is sent:
    /// a new device must not pass its blank settings off as news.
    pub adopted: bool,
    pub unsent: bool,
    pub unsent_titles: bool,
    pub entries: Entries,
    pub titles: Titles,
}
/// The data of this device that the shared state reads and writes.
pub struct Local<'a> {
    pub preferences: &'a mut Preferences,
    pub choices: &'a mut Choices,
    pub settings: &'a mut metadata::Settings,
    pub files: &'a files::Files,
}
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub preferences: bool,
    pub choices: bool,
    pub policy: bool,
}
impl Applied {
    pub fn any(&self) -> bool {
        self.preferences || self.choices || self.policy
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn millis(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}
fn split(key: &str) -> (&str, &str, &str) {
    let mut parts = key.splitn(3, '|');
    (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
    )
}
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}
fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let error = || "No se pudo guardar la copia de tu progreso.".to_owned();
    std::fs::create_dir_all(path.parent().ok_or_else(error)?).map_err(|_| error())?;
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec(value).map_err(|_| error())?)
        .and_then(|_| std::fs::rename(&temporary, path))
        .map_err(|_| error())
}

impl Local<'_> {
    fn library_avatar(&self, id: &str, shared: bool) -> String {
        let root = &self.files.state_root;
        match id.strip_prefix("library:") {
            Some(path) if shared => {
                format!(
                    "library:{}",
                    path.strip_prefix(root.as_str()).unwrap_or(path)
                )
            }
            Some(path) => format!("library:{root}{path}"),
            None => id.to_owned(),
        }
    }
    /// Everything this device would share now, with its date when it has one.
    fn snapshot(&self) -> BTreeMap<String, (Option<u64>, Value)> {
        let mut all = BTreeMap::new();
        let p = &self.preferences;
        for (id, name) in &p.local_profiles {
            all.insert(format!("profile|{id}"), (None, json!(name)));
            if let Some(avatar) = p.avatars.get(&format!("local|{id}")) {
                let avatar = self.library_avatar(avatar, true);
                all.insert(format!("avatar|{id}"), (None, json!(avatar)));
            }
            let settings = if *id == p.local_profile {
                Some(p.current_settings())
            } else {
                p.profile_settings.get(&format!("local|{id}")).cloned()
            };
            if let Some(s) = settings {
                // The volume belongs to each computer's speakers.
                all.insert(
                    format!("settings|{id}"),
                    (
                        None,
                        json!({
                            "theme": s.theme.unwrap_or_default(),
                            "auto_next": s.auto_next,
                            "reduced_motion": s.reduced_motion,
                        }),
                    ),
                );
            }
        }
        let scope = format!("{}|", self.files.source.id);
        let locate = |key: &str| -> Option<String> {
            let (profile, id) = key.strip_prefix(&scope)?.split_once('|')?;
            p.local_profiles.get(profile)?;
            Some(format!("{profile}|{}", self.files.paths.get(id)?))
        };
        for (key, w) in &p.history {
            if let Some(key) = locate(key) {
                all.insert(
                    format!("watch|{key}"),
                    (
                        Some(w.updated * 1000),
                        json!({
                            "position": millis(w.position),
                            "duration": millis(w.duration),
                            "complete": w.complete,
                        }),
                    ),
                );
            }
        }
        for key in p.favorites.iter().filter(|(_, v)| **v).map(|(k, _)| k) {
            if let Some(key) = locate(key) {
                all.insert(format!("favorite|{key}"), (None, json!(true)));
            }
        }
        for key in &p.hidden_resume {
            if let Some(key) = locate(key) {
                all.insert(format!("hidden|{key}"), (None, json!(true)));
            }
        }
        for (id, kinds) in self.choices.iter() {
            if let Some(path) = self.files.paths.get(id) {
                for (kind, choice) in kinds {
                    all.insert(format!("art|{kind}|{path}"), (None, json!(choice)));
                }
            }
        }
        let s = &self.settings;
        let root = self.files.state_root.as_str();
        all.insert(
            "policy".into(),
            (
                None,
                json!({
                    "providers": s.providers,
                    "language": s.language,
                    "replace_images": s.replace_images,
                    "art_folder": s.art_folder.strip_prefix(root).unwrap_or(&s.art_folder),
                }),
            ),
        );
        all
    }
    /// Whether this device has where to keep the entry. Something about a video
    /// it does not list yet waits; its absence here is not a removal.
    fn holds(&self, key: &str) -> bool {
        let (kind, a, b) = split(key);
        match kind {
            "profile" | "policy" => true,
            "avatar" | "settings" => self.preferences.local_profiles.contains_key(a),
            "watch" | "favorite" | "hidden" => {
                self.preferences.local_profiles.contains_key(a) && self.files.titles.contains_key(b)
            }
            "art" => self.files.titles.contains_key(b),
            _ => false,
        }
    }
    fn apply(&mut self, key: &str, entry: &Entry, done: &mut Applied) {
        let (kind, a, b) = split(key);
        let value = &entry.value;
        let p = &mut *self.preferences;
        let title = self.files.titles.get(b);
        let scoped = title.map(|id| format!("{}|{a}|{id}", self.files.source.id));
        match kind {
            "profile" => {
                match value.as_str() {
                    Some(name) if (1..=64).contains(&name.chars().count()) => {
                        p.local_profiles.insert(a.into(), name.into());
                    }
                    Some(_) => return,
                    None => {
                        if p.local_profile == a
                            && let Some(other) = p.local_profiles.keys().find(|id| *id != a)
                        {
                            p.local_profile = other.clone();
                        }
                        p.remove_profile(a);
                    }
                }
                done.preferences = true;
            }
            "avatar" => {
                let key = format!("local|{a}");
                match value.as_str() {
                    Some(id) if id.starts_with("library:") || id.starts_with("color-") => {
                        let id = self.library_avatar(id, false);
                        self.preferences.avatars.insert(key, id);
                    }
                    Some(_) => return,
                    None => {
                        p.avatars.remove(&key);
                    }
                }
                done.preferences = true;
            }
            "settings" => {
                if value.is_null() {
                    return;
                }
                let key = format!("local|{a}");
                let current = p.current_settings();
                let mut next = p
                    .profile_settings
                    .get(&key)
                    .cloned()
                    .unwrap_or(ProfileSettings {
                        volume: p
                            .profile_defaults
                            .as_ref()
                            .map_or(current.volume, |d| d.volume),
                        ..current
                    });
                next.theme = Some(value["theme"].as_str().unwrap_or("").to_owned());
                next.auto_next = value["auto_next"].as_bool().unwrap_or(next.auto_next);
                next.reduced_motion = value["reduced_motion"]
                    .as_bool()
                    .unwrap_or(next.reduced_motion);
                if p.local_profile == a {
                    p.theme = next.theme.clone().unwrap_or_default();
                    p.auto_next = next.auto_next;
                    p.reduced_motion = next.reduced_motion;
                    next.volume = p.volume;
                }
                p.profile_settings.insert(key, next);
                done.preferences = true;
            }
            "watch" => {
                let (Some(key), Some(id)) = (scoped, title) else {
                    return;
                };
                if value.is_null() {
                    p.history.remove(&key);
                } else if let Some(item) = self.files.items.iter().find(|i| i.id == *id) {
                    let seconds = |name: &str| value[name].as_u64().unwrap_or(0) as f64 / 1000.0;
                    let mut watch = Watch::new(
                        item.clone(),
                        seconds("position"),
                        seconds("duration"),
                        value["complete"] == true,
                    );
                    watch.updated = entry.at / 1000;
                    p.history.insert(key, watch);
                }
                done.preferences = true;
            }
            "favorite" => {
                let Some(key) = scoped else { return };
                p.favorites.insert(key, value == true);
                done.preferences = true;
            }
            "hidden" => {
                let Some(key) = scoped else { return };
                if value == true {
                    p.hidden_resume.insert(key);
                } else {
                    p.hidden_resume.remove(&key);
                }
                done.preferences = true;
            }
            "art" => {
                let Some(id) = title.filter(|_| KINDS.contains(&a)) else {
                    return;
                };
                let kinds = self.choices.entry(id.clone()).or_default();
                match value.as_str() {
                    Some(choice)
                        if choice == metadata::LOCAL_CHOICE || metadata::allowed_image(choice) =>
                    {
                        kinds.insert(a.into(), choice.into());
                    }
                    _ => {
                        kinds.remove(a);
                    }
                }
                if kinds.is_empty() {
                    self.choices.remove(id);
                }
                done.choices = true;
            }
            "policy" => {
                let s = &mut *self.settings;
                if let Ok(providers) = serde_json::from_value(value["providers"].clone()) {
                    s.providers = providers;
                }
                if let Some(language) = value["language"].as_str() {
                    s.language = language.into();
                }
                if let Some(replace) = value["replace_images"].as_bool() {
                    s.replace_images = replace;
                }
                if let Some(folder) = value["art_folder"].as_str()
                    && !folder.contains("..")
                {
                    s.art_folder = folder.into();
                }
                *s = s.clone().normalized();
                done.policy = true;
            }
            _ => {}
        }
    }
}

impl Ledger {
    fn file(&self, name: &str) -> PathBuf {
        folder(&self.source).join(name)
    }
    pub fn load(source: &str) -> Self {
        let saved: Saved = read(&folder(source).join("state.json")).unwrap_or_default();
        let mut entries = saved.entries;
        for key in &saved.applied {
            if let Some(entry) = entries.get_mut(key) {
                entry.applied = true;
            }
        }
        for (key, value) in saved.local {
            if let Some(entry) = entries.get_mut(&key) {
                entry.local = Some(value);
            }
        }
        Self {
            device: device(),
            source: source.into(),
            adopted: saved.adopted,
            unsent: saved.unsent,
            unsent_titles: saved.unsent_titles,
            entries,
            titles: read(&folder(source).join("titles.json")).unwrap_or_default(),
        }
    }
    pub fn save(&self) -> Result<(), String> {
        write(
            &self.file("state.json"),
            &Saved {
                adopted: self.adopted,
                unsent: self.unsent,
                unsent_titles: self.unsent_titles,
                entries: self.entries.clone(),
                applied: self
                    .entries
                    .iter()
                    .filter(|(_, e)| e.applied)
                    .map(|(key, _)| key.clone())
                    .collect(),
                local: self
                    .entries
                    .iter()
                    .filter_map(|(key, e)| Some((key.clone(), e.local.clone()?)))
                    .collect(),
            },
        )
    }
    pub fn save_titles(&self) -> Result<(), String> {
        write(&self.file("titles.json"), &self.titles)
    }

    /// Notes what changed here and brings in what changed elsewhere.
    pub fn reconcile(&mut self, local: &mut Local, now: u64) -> Applied {
        let snapshot = local.snapshot();
        for (key, (date, value)) in &snapshot {
            let change = match self.entries.get_mut(key) {
                None => date.unwrap_or(now),
                Some(entry) if *entry.held() == *value => {
                    entry.applied = true;
                    continue;
                }
                Some(entry) if entry.applied => date.unwrap_or(now).max(entry.at + 1),
                // Both sides have something to say: only a dated, newer one here wins.
                Some(entry) => match date {
                    Some(date) if *date > entry.at => *date,
                    _ => continue,
                },
            };
            self.unsent = true;
            self.entries.insert(
                key.clone(),
                Entry {
                    at: change,
                    value: value.clone(),
                    applied: true,
                    local: None,
                },
            );
        }
        let mut pending = vec![];
        for (key, entry) in &mut self.entries {
            if !entry.applied {
                if entry.value.is_null() && !snapshot.contains_key(key) {
                    entry.applied = true;
                } else {
                    pending.push(key.clone());
                }
            } else if !entry.held().is_null() && !snapshot.contains_key(key) && local.holds(key) {
                entry.value = Value::Null;
                entry.local = None;
                entry.at = now.max(entry.at + 1);
                self.unsent = true;
            }
        }
        // People first: everything else belongs to one of them.
        pending.sort_by_key(|key| !key.starts_with("profile|"));
        let mut done = Applied::default();
        pending.retain(|key| {
            let Some(entry) = self.entries.get_mut(key).filter(|_| local.holds(key)) else {
                return false;
            };
            local.apply(key, entry, &mut done);
            entry.applied = true;
            true
        });
        if !pending.is_empty() {
            let mut held = local.snapshot();
            for key in &pending {
                let value = held.remove(key).map_or(Value::Null, |(_, value)| value);
                if let Some(entry) = self.entries.get_mut(key) {
                    entry.local = (value != entry.value).then_some(value);
                }
            }
        }
        done
    }

    /// Adds what another device knows. Order never matters: the same documents
    /// always end in the same state.
    pub fn merge(&mut self, entries: Entries) -> bool {
        let mut changed = false;
        for (key, mut theirs) in entries {
            let newer = self.entries.get(&key).is_none_or(|ours| {
                (theirs.at, theirs.value.to_string()) > (ours.at, ours.value.to_string())
            });
            if newer {
                if let Some(ours) = self.entries.get(&key)
                    && ours.applied
                    && ours.value == theirs.value
                {
                    (theirs.applied, theirs.local) = (true, ours.local.clone());
                }
                self.entries.insert(key, theirs);
                changed = true;
            }
        }
        changed
    }
    pub fn merge_titles(&mut self, titles: Titles) -> bool {
        let mut changed = false;
        for (path, theirs) in titles {
            if self
                .titles
                .get(&path)
                .is_none_or(|ours| ours.loses(&theirs))
            {
                self.titles.insert(path, theirs);
                changed = true;
            }
        }
        changed
    }
    /// When the image preferences in force were chosen.
    pub fn basis(&self) -> u64 {
        self.entries.get("policy").map_or(0, |e| e.at)
    }
    /// Keeps what this device has just looked up, unless another one already
    /// looks after the title with the same preferences.
    pub fn record(&mut self, files: &files::Files, patches: &HashMap<String, Patch>, tmdb: bool) {
        let (basis, strength, now) = (self.basis(), u8::from(tmdb), now());
        let mut changed = false;
        for (id, patch) in patches {
            let Some(path) = files.paths.get(id) else {
                continue;
            };
            let previous = self.titles.get(path);
            if let Some(t) = previous
                && t.origin != self.device
                && (t.basis, t.strength) >= (basis, strength)
            {
                continue;
            }
            // A bad day for the provider must not undo what it answered before.
            if let Some(t) = previous
                && t.origin == self.device
                && t.basis == basis
                && t.strength > strength
            {
                continue;
            }
            let mut facts = patch.clone();
            facts.id.clear();
            facts.images.clear();
            facts.alternatives.clear();
            facts.episodes = Default::default();
            let episodes: BTreeMap<_, _> = patch
                .episodes
                .iter()
                .filter_map(|(id, info)| Some((files.paths.get(id)?.clone(), info.clone())))
                .collect();
            let own = previous.filter(|t| t.origin == self.device);
            if own.is_some_and(|t| {
                t.facts == facts
                    && t.episodes == episodes
                    && (t.basis, t.strength) == (basis, strength)
            }) {
                continue;
            }
            let title = Title {
                basis,
                strength,
                created: own.map_or(now, |t| t.created),
                origin: self.device.clone(),
                at: own.map_or(now, |t| now.max(t.at + 1)),
                facts,
                episodes,
            };
            self.titles.insert(path.clone(), title);
            changed = true;
        }
        if changed {
            self.unsent_titles = true;
            let _ = self.save_titles();
        }
    }
    /// The shared images and facts for a title, over whatever this device found.
    /// `own` is its fresh result, which already rules the titles it looks after.
    pub fn overlay(&self, files: &files::Files, id: &str, own: Option<Patch>) -> Option<Patch> {
        let shared = files
            .paths
            .get(id)
            .and_then(|path| self.titles.get(path))
            .filter(|t| t.basis >= self.basis());
        let Some(shared) = shared else { return own };
        let known = |episodes: &mut HashMap<String, EpisodeInfo>| {
            for (path, info) in &shared.episodes {
                if let Some(id) = files.titles.get(path) {
                    episodes.insert(id.clone(), info.clone());
                }
            }
        };
        if let Some(mut own) = own.clone().filter(|_| shared.origin == self.device) {
            // Episodes arrive after the series; meanwhile, the ones from last time.
            if own.episodes.is_empty() {
                known(std::sync::Arc::make_mut(&mut own.episodes));
            }
            return Some(own);
        }
        let mut patch = shared.facts.clone();
        patch.id = id.to_owned();
        if let Some(own) = &own {
            for (kind, url) in &own.auto_images {
                let image = patch.auto_images.entry(kind.clone());
                image.or_insert_with(|| url.clone());
            }
        }
        // The person's own image, perhaps newer than that search, goes first.
        let replace = self
            .entries
            .get("policy")
            .is_some_and(|e| e.value["replace_images"] == true);
        patch.auto_images.retain(|kind, url| {
            metadata::allowed_image(url)
                && (replace || !files.pictures.contains_key(&(id.to_owned(), kind.clone())))
        });
        patch.images = patch.auto_images.clone();
        let mut episodes: HashMap<String, EpisodeInfo> = own
            .as_ref()
            .map(|own| (*own.episodes).clone())
            .unwrap_or_default();
        known(&mut episodes);
        patch.episodes = std::sync::Arc::new(episodes);
        patch.alternatives = own.map(|own| own.alternatives).unwrap_or_default();
        Some(patch)
    }

    /// First contact of this device with a library that others already use.
    /// Returns true when nobody had used Megalodon here yet.
    pub fn adopt(&mut self, local: &mut Local) -> bool {
        let p = &mut *local.preferences;
        let others: Vec<(String, String)> = self
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let id = key.strip_prefix("profile|")?;
                Some((id.to_owned(), entry.value.as_str()?.to_owned()))
            })
            .collect();
        self.adopted = true;
        if others.is_empty() {
            return false;
        }
        let used = |p: &Preferences, id: &str| {
            let middle = format!("|{id}|");
            p.history
                .keys()
                .chain(p.favorites.keys())
                .any(|k| k.contains(&middle))
        };
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        let active = p.local_profile.clone();
        let name = p.local_profiles.get(&active).cloned().unwrap_or_default();
        let fresh = !p.local_profiles.keys().any(|id| used(p, id));
        // Every new installation starts with a profile called «local».
        if let Some(own) = p.local_profiles.get("local").cloned() {
            let theirs = others.iter().find(|(id, _)| id == "local").map(|(_, n)| n);
            if !used(p, "local") {
                if theirs.is_none()
                    && (own == UNNAMED || others.iter().any(|(_, other)| same(other, &own)))
                {
                    p.local_profiles.remove("local");
                }
            } else if theirs.is_some_and(|theirs| !same(theirs, &own)) {
                // Two different people: this one needs an identity of their own.
                let id = format!("local-{}", sources::stable_id(&self.device));
                p.rename_profile_id("local", &id);
            }
        }
        if fresh {
            let named: Vec<_> = others.iter().filter(|(_, n)| same(n, &name)).collect();
            if let [(id, other)] = named[..] {
                p.local_profiles.insert(id.clone(), other.clone());
                p.local_profile = id.clone();
            }
        }
        if p.local_profiles.is_empty() {
            p.local_profiles.extend(others.iter().cloned());
        }
        if !p.local_profiles.contains_key(&p.local_profile) {
            p.local_profile = p.local_profiles.keys().next().unwrap().clone();
        }
        fresh
    }
    /// Progress from the previous Megalodon, only for people with none of their own.
    fn adopt_legacy(&mut self, local: &Local, documents: Vec<Legacy>) {
        let p = &local.preferences;
        let scope = &local.files.source.id;
        let mut latest: BTreeMap<String, Entry> = BTreeMap::new();
        for entry in documents.into_iter().flat_map(|d| d.entries.into_values()) {
            let profile = format!("imported-{}", entry.user_id);
            let started = format!("{scope}|{profile}|");
            if !p.local_profiles.contains_key(&profile)
                || p.history.keys().any(|k| k.starts_with(&started))
            {
                continue;
            }
            let Some((kind, path)) = entry.path.as_deref().and_then(|s| s.split_once(':')) else {
                continue;
            };
            if !matches!(kind, "Movie" | "Episode") {
                continue;
            }
            let path = title_path(path, "");
            let (key, value) = match entry.kind.as_str() {
                "hidden" if entry.value == true => ("hidden", json!(true)),
                "state" => {
                    let complete = entry.value["Played"] == true;
                    let position =
                        entry.value["PlaybackPositionTicks"].as_u64().unwrap_or(0) / 10_000;
                    if !complete && position == 0 {
                        continue;
                    }
                    (
                        "watch",
                        json!({
                            "position": if complete { 0 } else { position },
                            "duration": 0,
                            "complete": complete,
                        }),
                    )
                }
                _ => continue,
            };
            let key = format!("{key}|{profile}|{path}");
            if latest.get(&key).is_none_or(|old| old.at < entry.at) {
                latest.insert(
                    key,
                    Entry {
                        at: entry.at,
                        value,
                        applied: false,
                        local: None,
                    },
                );
            }
        }
        if self.merge(latest) {
            self.unsent = true;
        }
    }
    /// Takes in a reading of the shared folder. `true` the first time on a
    /// device nobody had used.
    pub fn receive(&mut self, pull: Pull, local: &mut Local) -> (Applied, bool, bool) {
        // Whatever was done here while reading goes first, with its own date.
        let mut done = if self.adopted {
            self.reconcile(local, now())
        } else {
            Applied::default()
        };
        self.merge(pull.entries);
        let titles = self.merge_titles(pull.titles);
        let mut fresh = false;
        if !self.adopted {
            fresh = self.adopt(local);
            self.adopt_legacy(local, pull.legacy);
            done.preferences = true;
        }
        let more = self.reconcile(local, now());
        done.preferences |= more.preferences;
        done.choices |= more.choices;
        done.policy |= more.policy;
        (done, titles, fresh)
    }
}
impl Title {
    fn loses(&self, other: &Title) -> bool {
        let rank = |t: &Title| {
            (
                t.basis,
                t.strength,
                std::cmp::Reverse((t.created, t.origin.clone())),
                t.at,
            )
        };
        rank(other) > rank(self)
    }
}

#[derive(Deserialize)]
struct Legacy {
    entries: HashMap<String, LegacyEntry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyEntry {
    user_id: String,
    kind: String,
    #[serde(default)]
    path: Option<String>,
    at: u64,
    #[serde(default)]
    value: Value,
}

fn folder(source: &str) -> PathBuf {
    super::data::data_dir()
        .join("state")
        .join(sources::stable_id(source))
}
/// A random name for this installation; it says nothing about the computer.
fn device() -> String {
    let path = super::data::data_dir().join("state").join("device");
    if let Ok(id) = std::fs::read_to_string(&path)
        && id.len() == 32
        && id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return id;
    }
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let _ = std::fs::write(path, &id);
    id
}

/// The shared folder of a library, reached with the library's own connection.
#[derive(Clone)]
pub struct Shared {
    exe: PathBuf,
    config: PathBuf,
    remote: String,
    environment: Vec<(String, String)>,
    pub read_only: bool,
}
/// What other devices have written since the last reading.
#[derive(Default)]
pub struct Pull {
    pub entries: Entries,
    pub titles: Titles,
    legacy: Vec<Legacy>,
}
impl Shared {
    pub fn supports(source: &Source) -> bool {
        matches!(source.kind, Kind::Drive { .. } | Kind::WebDav { .. })
    }
    pub fn open(source: &Source, root: &str) -> Result<Self, String> {
        let inside = |remote: &str| {
            let root = root.trim_end_matches('/');
            if root.is_empty() || remote.ends_with(':') || remote.ends_with('/') {
                format!("{remote}{root}")
            } else {
                format!("{remote}/{root}")
            }
        };
        match &source.kind {
            Kind::Drive {
                executable,
                config,
                remote,
            } => Ok(Self {
                exe: drive::executable().unwrap_or_else(|| executable.clone()),
                read_only: drive::read_only(config, remote),
                config: config.clone(),
                remote: inside(remote),
                environment: vec![],
            }),
            Kind::WebDav {
                url,
                user,
                credential,
            } => {
                let exe = drive::prepare()?;
                let password = String::from_utf8(super::data::protect(credential, true)?)
                    .map_err(|_| "La credencial WebDAV no es válida.")?;
                Ok(Self {
                    environment: drive::webdav_environment(&exe, url, user, &password)?,
                    exe,
                    config: crate::platform::EMPTY_CONFIG.into(),
                    remote: inside(drive::WEBDAV_REMOTE),
                    read_only: false,
                })
            }
            _ => Err("Esta conexión no comparte datos.".into()),
        }
    }
    /// Reads the other devices. rclone only brings files that have changed.
    pub fn pull(&self, ledger: (&str, &str, bool), cancel: &AtomicBool) -> Result<Pull, String> {
        let (source, device, adopted) = ledger;
        let copy = folder(source).join("remote");
        drive::fetch_state(
            &self.exe,
            &self.config,
            &self.remote,
            &copy,
            (device, adopted),
            cancel,
            &self.environment,
        )?;
        let copy = copy.join(FOLDER);
        let listed = |name: &str| -> Vec<PathBuf> {
            std::fs::read_dir(copy.join(name))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect()
        };
        let mut pull = Ledger::default();
        let mut devices = 0;
        for path in listed("devices") {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            // After reconnecting, this device's own file is news too.
            if adopted && name.starts_with(device) {
                continue;
            }
            // A newer Megalodon may write what this one cannot read: leave it be.
            if name.ends_with(".titles.json") {
                if let Some(d) = read::<Document<Titles>>(&path).filter(|d| d.schema == 1) {
                    pull.merge_titles(d.entries);
                }
            } else if name.ends_with(".json")
                && let Some(d) = read::<Document<Entries>>(&path).filter(|d| d.schema == 1)
            {
                devices += 1;
                pull.merge(d.entries);
            }
        }
        let legacy = if adopted || devices > 0 {
            vec![]
        } else {
            listed("progress").iter().filter_map(|p| read(p)).collect()
        };
        Ok(Pull {
            entries: pull.entries,
            titles: pull.titles,
            legacy,
        })
    }
    /// The library's image folder as it is now. `None` if it does not exist or
    /// cannot be read: that is never taken for «everything was deleted».
    pub fn images(&self, files: &files::Files, cancel: &AtomicBool) -> Option<Vec<drive::Entry>> {
        let folder = files.art_folder.strip_prefix(&files.state_root)?;
        let remote = if self.remote.ends_with(':') || self.remote.ends_with('/') {
            format!("{}{folder}", self.remote)
        } else {
            format!("{}/{folder}", self.remote)
        };
        let mut art =
            drive::inventory(&self.exe, &self.config, &remote, cancel, &self.environment).ok()?;
        for entry in &mut art {
            entry.path = format!("{}/{}", files.art_folder, entry.path);
        }
        Some(art)
    }
    pub fn push(&self, parcel: &Parcel, cancel: &AtomicBool, wait: Duration) -> Result<(), String> {
        for (name, bytes) in &parcel.files {
            let local = folder(&parcel.source).join("sent").join(name);
            std::fs::create_dir_all(local.parent().unwrap())
                .and_then(|_| std::fs::write(&local, bytes))
                .map_err(|_| "No se pudo preparar tu progreso para guardarlo.")?;
            drive::upload(
                &self.exe,
                &self.config,
                &self.remote,
                &format!("{FOLDER}/devices/{name}"),
                &local,
                cancel,
                &self.environment,
                wait,
            )?;
        }
        Ok(())
    }
}
/// This device's files, ready to send.
pub struct Parcel {
    source: String,
    files: Vec<(String, Vec<u8>)>,
}
impl Ledger {
    pub fn parcel(&self) -> Option<Parcel> {
        if !self.adopted || !(self.unsent || self.unsent_titles) {
            return None;
        }
        let mut files = vec![];
        if self.unsent {
            files.push((
                format!("{}.json", self.device),
                serde_json::to_vec(&Document {
                    schema: 1,
                    device: self.device.clone(),
                    entries: &self.entries,
                })
                .ok()?,
            ));
        }
        if self.unsent_titles {
            files.push((
                format!("{}.titles.json", self.device),
                serde_json::to_vec(&Document {
                    schema: 1,
                    device: self.device.clone(),
                    entries: &self.titles,
                })
                .ok()?,
            ));
        }
        Some(Parcel {
            source: self.source.clone(),
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One computer: its own connection, its own folder names, its own data.
    struct Computer {
        files: files::Files,
        preferences: Preferences,
        choices: Choices,
        settings: metadata::Settings,
        ledger: Ledger,
    }
    const EPISODE: &str = "Series/Pokémon (1997)/Temporada 1/Pokémon - S01E05.mkv";
    const FILM: &str = "Películas/Dune (2021)/Dune.mkv";

    fn library(source: &str, root: &str) -> files::Files {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "megalodon-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        for path in [
            EPISODE,
            FILM,
            "posters/avatars/Pokémon/Gengar.png",
            ".megalodon-state/devices/x.json",
        ] {
            let path = folder.join(format!("{root}{path}"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        // Other things in the same Drive, among them a second copy of the film.
        if !root.is_empty() {
            std::fs::create_dir_all(folder.join("maletero")).unwrap();
            std::fs::write(folder.join("maletero/Dune.mkv"), b"x").unwrap();
        }
        let mut made = sources::folder(&folder, source).unwrap();
        made.id = source.into();
        let files = files::Files::load(made, Default::default()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        files
    }
    impl Computer {
        fn new(name: &str, root: &str) -> Self {
            Self {
                files: library(name, root),
                preferences: Preferences {
                    local_profile: "local".into(),
                    local_profiles: [("local".into(), UNNAMED.into())].into(),
                    volume: 75.0,
                    ..Default::default()
                },
                choices: Choices::new(),
                settings: metadata::Settings::default().normalized(),
                ledger: Ledger {
                    device: name.into(),
                    source: name.into(),
                    ..Default::default()
                },
            }
        }
        fn act<T>(&mut self, act: impl FnOnce(&mut Ledger, &mut Local) -> T) -> T {
            act(
                &mut self.ledger,
                &mut Local {
                    preferences: &mut self.preferences,
                    choices: &mut self.choices,
                    settings: &mut self.settings,
                    files: &self.files,
                },
            )
        }
        fn notice(&mut self, now: u64) -> Applied {
            self.act(|ledger, local| ledger.reconcile(local, now))
        }
        /// Reads what the others wrote, as it travels: through JSON.
        fn read(&mut self, others: &[&Computer]) -> bool {
            self.read_with(others, vec![])
        }
        fn read_with(&mut self, others: &[&Computer], legacy: Vec<Legacy>) -> bool {
            let mut pull = Ledger::default();
            for other in others {
                let text = serde_json::to_vec(&other.ledger.entries).unwrap();
                pull.merge(serde_json::from_slice(&text).unwrap());
                let text = serde_json::to_vec(&other.ledger.titles).unwrap();
                pull.merge_titles(serde_json::from_slice(&text).unwrap());
            }
            let pull = Pull {
                entries: pull.entries,
                titles: pull.titles,
                legacy,
            };
            self.act(|ledger, local| ledger.receive(pull, local)).2
        }
        fn id(&self, path: &str) -> String {
            self.files.titles[&title_path(path, "")].clone()
        }
        fn key(&self, profile: &str, path: &str) -> String {
            format!("{}|{profile}|{}", self.files.source.id, self.id(path))
        }
        fn watch(&mut self, profile: &str, path: &str, position: f64, at: u64) {
            let id = self.id(path);
            let item = self.files.items.iter().find(|i| i.id == id).unwrap();
            let mut watch = Watch::new(item.clone(), position, 1400.0, false);
            watch.updated = at;
            self.preferences
                .history
                .insert(self.key(profile, path), watch);
        }
        fn position(&self, profile: &str, path: &str) -> Option<f64> {
            let w = self.preferences.history.get(&self.key(profile, path))?;
            Some(w.position)
        }
    }
    fn household() -> Computer {
        let mut pc = Computer::new("pc", "");
        let p = &mut pc.preferences;
        p.local_profiles.insert("imported-1".into(), "Anto".into());
        p.local_profiles.insert("imported-2".into(), "Alina".into());
        p.local_profile = "imported-1".into();
        p.theme = "cine".into();
        p.avatars.insert(
            "local|imported-1".into(),
            "library:posters/avatars/Pokémon/Gengar.png".into(),
        );
        pc.watch("imported-1", EPISODE, 600.25, 1_000);
        let film = pc.id(FILM);
        pc.preferences
            .favorites
            .insert(pc.key("imported-1", FILM), true);
        pc.preferences
            .hidden_resume
            .insert(pc.key("imported-1", FILM));
        pc.choices.entry(film).or_default().insert(
            "Primary".into(),
            "https://image.tmdb.org/t/p/original/mine.jpg".into(),
        );
        pc.settings.language = "es".into();
        pc.read(&[]);
        pc
    }

    #[test]
    fn the_shared_folder_is_found_from_any_connection() {
        let root = |paths: &[&str]| super::root(paths.iter().copied());
        assert_eq!(root(&["a.mkv", ".megalodon-state/progress/a.json"]), "");
        assert_eq!(
            root(&["Antoflix/.megalodon-state/progress/a.json"]),
            "Antoflix/"
        );
        assert_eq!(
            root(&[
                ".megalodon-state/progress/a.json",
                "A/B/.megalodon-state/devices/a.json"
            ]),
            "A/B/"
        );
        assert_eq!(root(&["x.megalodon-state/devices/a.json"]), "");
        assert_eq!(
            title_path("Antoflix/Pel\\Dune.MKV", "Antoflix/"),
            "pel/dune.mkv"
        );
        // Composed and decomposed accents are the same title.
        assert_eq!(title_path("Poke\u{301}mon", ""), title_path("Pokémon", ""));
        assert_ne!(
            title_path("Otros/a.mkv", "Antoflix/"),
            title_path("Antoflix/Otros/a.mkv", "Antoflix/")
        );
    }

    #[test]
    fn a_new_computer_ends_up_exactly_like_the_first() {
        let pc = household();
        // The laptop sees the whole Drive, so every path and id is different.
        let mut laptop = Computer::new("laptop", "Antoflix/");
        assert_eq!(laptop.files.state_root, "Antoflix/");
        assert_eq!(laptop.files.art_folder, "Antoflix/posters");
        // Only the library, not the rest of the Drive.
        assert_eq!(laptop.files.media.len(), pc.files.media.len());
        assert_ne!(laptop.id(EPISODE), pc.id(EPISODE));
        assert!(laptop.read(&[&pc]), "nobody had used the laptop");
        let p = &laptop.preferences;
        assert_eq!(p.local_profiles, pc.preferences.local_profiles);
        assert_eq!(laptop.position("imported-1", EPISODE), Some(600.25));
        assert_eq!(
            p.favorites.get(&laptop.key("imported-1", FILM)),
            Some(&true)
        );
        assert!(p.hidden_resume.contains(&laptop.key("imported-1", FILM)));
        assert_eq!(laptop.choices[&laptop.id(FILM)], pc.choices[&pc.id(FILM)]);
        assert_eq!(laptop.settings.language, "es");
        assert_eq!(
            p.profile_settings["local|imported-1"].theme.as_deref(),
            Some("cine")
        );
        let avatar = &p.avatars["local|imported-1"];
        assert_eq!(
            avatar,
            "library:Antoflix/posters/avatars/Pokémon/Gengar.png"
        );
        assert!(laptop.files.avatars.iter().any(|a| a.id == *avatar));
        // And it has nothing to add to what it has just read.
        laptop.ledger.unsent = false;
        laptop.notice(9_000_000);
        assert!(!laptop.ledger.unsent);
    }

    #[test]
    fn the_latest_change_wins_in_both_directions_even_backwards() {
        let mut pc = household();
        let mut laptop = Computer::new("laptop", "Antoflix/");
        laptop.read(&[&pc]);
        // Rewound on the laptop: further on is not the same as later.
        laptop.watch("imported-1", EPISODE, 120.0, 2_000);
        laptop.notice(2_000_000);
        pc.read(&[&laptop]);
        assert_eq!(pc.position("imported-1", EPISODE), Some(120.0));
        // Marked as not watched, unfavourited and a person removed on the PC.
        let (watch, favorite) = (pc.key("imported-1", EPISODE), pc.key("imported-1", FILM));
        pc.preferences.history.remove(&watch);
        pc.preferences.favorites.insert(favorite, false);
        pc.preferences.hidden_resume.clear();
        pc.choices.clear();
        pc.preferences.remove_profile("imported-2");
        pc.notice(3_000_000_000_000);
        laptop.read(&[&pc]);
        assert_eq!(laptop.position("imported-1", EPISODE), None);
        assert_ne!(
            laptop
                .preferences
                .favorites
                .get(&laptop.key("imported-1", FILM)),
            Some(&true)
        );
        assert!(laptop.preferences.hidden_resume.is_empty() && laptop.choices.is_empty());
        assert!(!laptop.preferences.local_profiles.contains_key("imported-2"));
        // Both have settled: reading each other again changes nothing.
        pc.read(&[&laptop]);
        laptop.read(&[&pc]);
        let values = |c: &Computer| -> Vec<_> {
            c.ledger
                .entries
                .iter()
                .map(|(k, e)| (k.clone(), e.at, e.value.clone()))
                .collect()
        };
        assert_eq!(values(&pc), values(&laptop));
    }

    #[test]
    fn a_video_not_listed_yet_waits_and_is_never_taken_for_a_removal() {
        let pc = household();
        let mut laptop = Computer::new("laptop", "Antoflix/");
        let path = title_path(EPISODE, "");
        let id = laptop.files.titles.remove(&path).unwrap();
        laptop.files.paths.remove(&id);
        laptop.read(&[&pc]);
        laptop.notice(5_000_000);
        let key = format!("watch|imported-1|{path}");
        assert!(!laptop.ledger.entries[&key].value.is_null());
        laptop.files.paths.insert(id.clone(), path.clone());
        laptop.files.titles.insert(path, id);
        laptop.notice(6_000_000);
        assert_eq!(laptop.position("imported-1", EPISODE), Some(600.25));
    }

    #[test]
    fn two_people_called_local_do_not_become_one() {
        let mut pc = household();
        pc.preferences
            .local_profiles
            .insert("local".into(), "Pilar".into());
        pc.watch("local", FILM, 50.0, 10);
        pc.notice(1);
        let mut laptop = Computer::new("laptop", "");
        laptop
            .preferences
            .local_profiles
            .insert("local".into(), "Juan".into());
        laptop.watch("local", EPISODE, 30.0, 20);
        assert!(!laptop.read(&[&pc]));
        let p = &laptop.preferences;
        assert_eq!(p.local_profiles["local"], "Pilar");
        assert_eq!(p.local_profiles[&p.local_profile], "Juan");
        assert_eq!(laptop.position(&p.local_profile, EPISODE), Some(30.0));
        assert_eq!(laptop.position("local", FILM), Some(50.0));
        // Someone who writes their own name on a new computer is themselves.
        let mut tablet = Computer::new("tablet", "");
        tablet
            .preferences
            .local_profiles
            .insert("local".into(), "anto".into());
        assert!(tablet.read(&[&pc]));
        assert_eq!(tablet.preferences.local_profile, "imported-1");
    }

    #[test]
    fn old_progress_only_reaches_people_who_have_none() {
        let old = |user: &str, at: u64, ticks: u64| -> Legacy {
            serde_json::from_value(json!({"schema": 1, "device": "d", "entries": {"k": {
                "userId": user, "itemId": "i", "kind": "state", "at": at, "origin": "d",
                "path": format!("Episode:{}", EPISODE.to_lowercase()),
                "value": {"Played": false, "PlaybackPositionTicks": ticks}
            }}}))
            .unwrap()
        };
        let mut pc = household();
        pc.ledger = Ledger {
            device: "pc".into(),
            source: "pc".into(),
            ..Default::default()
        };
        pc.read_with(
            &[],
            vec![
                old("1", 9_000_000, 10_000_000),
                old("2", 5_000, 590_000_000),
                old("2", 4_000, 10_000_000),
                old("9", 5_000, 590_000_000),
            ],
        );
        assert_eq!(pc.position("imported-1", EPISODE), Some(600.25));
        assert_eq!(pc.position("imported-2", EPISODE), Some(59.0));
        assert!(!pc.preferences.local_profiles.contains_key("imported-9"));
    }

    #[test]
    fn every_computer_shows_the_poster_of_whoever_looks_after_the_title() {
        let found = |c: &Computer, name: &str| -> HashMap<String, Patch> {
            let id = c.id(FILM);
            let patch = Patch {
                id: id.clone(),
                name: Some("Dune".into()),
                auto_images: [(
                    "Primary".to_owned(),
                    format!("https://image.tmdb.org/t/p/original/{name}.jpg"),
                )]
                .into(),
                ..Default::default()
            };
            [(id, patch)].into()
        };
        let poster = |c: &Computer, own: Option<Patch>| {
            let patch = c.ledger.overlay(&c.files, &c.id(FILM), own).unwrap();
            patch.images["Primary"]
                .rsplit('/')
                .next()
                .unwrap()
                .to_owned()
        };
        let mut pc = household();
        pc.act(|l, local| l.record(local.files, &HashMap::new(), true));
        let patches = found(&pc, "pc");
        pc.ledger.record(&pc.files, &patches, true);
        let mut laptop = Computer::new("laptop", "Antoflix/");
        laptop.read(&[&pc]);
        let own = found(&laptop, "laptop");
        // Without a key of its own, before looking anything up, and after.
        assert_eq!(poster(&laptop, None), "pc.jpg");
        assert_eq!(poster(&laptop, own.values().next().cloned()), "pc.jpg");
        laptop.ledger.record(&laptop.files, &own, true);
        assert_eq!(poster(&laptop, None), "pc.jpg");
        // A day without TMDB does not spoil it; new preferences do replace it.
        let worse = found(&pc, "worse");
        pc.ledger.record(&pc.files, &worse, false);
        assert_eq!(poster(&pc, None), "pc.jpg");
        laptop.settings.language = "en".into();
        laptop.notice(now() + 1_000);
        laptop.ledger.record(&laptop.files, &own, true);
        pc.read(&[&laptop]);
        assert_eq!(pc.settings.language, "en");
        assert_eq!(poster(&pc, None), "laptop.jpg");
        // A poster put in the library later goes before the one found online.
        let key = (laptop.id(FILM), "Primary".to_owned());
        laptop
            .files
            .pictures
            .insert(key.clone(), "poster.jpg".into());
        let patch = laptop.ledger.overlay(&laptop.files, &key.0, None).unwrap();
        assert!(patch.images.is_empty());
        laptop.files.pictures.clear();
        assert_eq!(poster(&laptop, None), "laptop.jpg");
        // Only the image providers' own servers are ever accepted.
        let title = pc.ledger.titles.values_mut().next().unwrap();
        title
            .facts
            .auto_images
            .insert("Logo".into(), "https://example.com/a.png".into());
        let patch = pc.ledger.overlay(&pc.files, &pc.id(FILM), None).unwrap();
        assert!(!patch.images.contains_key("Logo"));
    }

    #[test]
    fn what_a_device_cannot_hold_is_not_sent_back_as_a_change() {
        let mut pc = household();
        let mut laptop = Computer::new("laptop", "");
        laptop.read(&[&pc]);
        pc.ledger.entries.insert(
            "avatar|imported-2".into(),
            Entry {
                at: now() + 10,
                value: json!("future:hologram"),
                applied: true,
                local: None,
            },
        );
        laptop.read(&[&pc]);
        laptop.ledger.unsent = false;
        laptop.notice(now() + 50_000);
        assert!(!laptop.ledger.unsent);
        assert_eq!(
            laptop.ledger.entries["avatar|imported-2"].value,
            "future:hologram"
        );
    }

    #[test]
    fn nothing_private_is_shared() {
        let mut pc = household();
        pc.settings.tmdb = b"secret".to_vec();
        pc.notice(1);
        pc.ledger.unsent_titles = true;
        let parcel = pc.ledger.parcel().unwrap();
        for (_, bytes) in &parcel.files {
            let text = String::from_utf8(bytes.clone()).unwrap();
            for private in ["tmdb\":[", "token", "volume", "rclone", "127.0.0.1"] {
                assert!(!text.contains(private), "{private}");
            }
        }
        let fresh = Computer::new("nobody", "");
        assert!(fresh.ledger.parcel().is_none());
    }

    #[test]
    #[ignore = "integration: requires rclone"]
    fn two_devices_meet_through_rclone() {
        #[cfg(windows)]
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join(".tools/rclone/rclone.exe");
        #[cfg(target_os = "linux")]
        let exe = drive::executable().expect("rclone");
        let base = std::env::temp_dir().join(format!("megalodon-state-{}", std::process::id()));
        std::fs::create_dir_all(base.join("drive/Películas")).unwrap();
        std::fs::write(base.join("drive/Películas/a.mkv"), b"video").unwrap();
        let config = base.join("rclone.conf");
        std::fs::write(
            &config,
            format!(
                "[cloud]\ntype = alias\nscope = drive\nremote = {}\n",
                base.join("drive").display()
            ),
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let fetch = |device: &str, adopted: bool| {
            let copy = base.join(device);
            drive::fetch_state(
                &exe,
                &config,
                "cloud:",
                &copy,
                (device, adopted),
                &cancel,
                &[],
            )?;
            let mut names: Vec<_> = std::fs::read_dir(copy.join(FOLDER).join("devices"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| std::fs::read_to_string(e.path()).unwrap())
                .collect();
            names.sort();
            Ok::<_, String>(names)
        };
        // An empty library answers; an unreachable one is an error, not «empty».
        assert_eq!(fetch("b", false).unwrap(), Vec::<String>::new());
        assert!(
            drive::fetch_state(
                &exe,
                &config,
                "gone:",
                &base.join("c"),
                ("c", false),
                &cancel,
                &[]
            )
            .is_err()
        );
        let local = base.join("a.json");
        for text in ["one", "two"] {
            std::fs::write(&local, text).unwrap();
            let to = format!("{FOLDER}/devices/a.json");
            let wait = Duration::from_secs(30);
            drive::upload(&exe, &config, "cloud:", &to, &local, &cancel, &[], wait).unwrap();
            assert_eq!(fetch("b", true).unwrap(), [text]);
        }
        assert_eq!(fetch("a", true).unwrap(), Vec::<String>::new());
        assert!(!base.join("b/Películas").exists(), "only the state travels");
        assert!(!drive::read_only(&config, "cloud:"));
        std::fs::write(
            &config,
            "[cloud]\nscope = drive.readonly\n[z]\nscope = drive\n",
        )
        .unwrap();
        assert!(drive::read_only(&config, "cloud:Antoflix"));
        assert!(!drive::read_only(&config, "z:"));
        std::fs::remove_dir_all(base).unwrap();
    }
}
