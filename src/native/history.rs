use super::{
    jellyfin::{Item, UserData},
    *,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Watch {
    pub item: Item,
    pub position: f64,
    pub duration: f64,
    pub updated: u64,
    pub complete: bool,
}
impl Watch {
    pub fn new(mut item: Item, position: f64, duration: f64, ended: bool) -> Self {
        let position = if position.is_finite() {
            position.max(0.0)
        } else {
            0.0
        };
        let duration = if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
        let complete = ended || (duration > 0.0 && position / duration >= 0.95);
        if duration > 0.0 {
            item.run_time_ticks = Some((duration * 10_000_000.0) as u64);
        }
        let data = item.user_data.get_or_insert_with(UserData::default);
        data.played = complete;
        data.playback_position_ticks = if complete {
            0
        } else {
            (position * 10_000_000.0) as u64
        };
        Self {
            item,
            position: if complete { 0.0 } else { position },
            duration,
            complete,
            updated: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    }
}
pub fn resumable(item: &Item) -> bool {
    item.user_data.as_ref().is_some_and(|d| {
        !d.played
            && d.playback_position_ticks > 0
            && item.run_time_ticks.is_none_or(|total| {
                total == 0 || d.playback_position_ticks as f64 / (total as f64) < 0.95
            })
    })
}
fn order(item: &Item) -> (u32, u32) {
    (
        item.parent_index_number.unwrap_or(0),
        item.index_number.unwrap_or(0),
    )
}
/// The episode a series continues with and when it was last watched: the latest
/// one while it is unfinished, else the following unfinished episode. `None`
/// for a series never started or already finished.
pub fn next_up<'a>(
    episodes: &[&'a Item],
    preferences: &data::Preferences,
    scope: &str,
) -> Option<(&'a Item, u64)> {
    let watch = |item: &Item| preferences.history.get(&format!("{scope}|{}", item.id));
    // Opening a video and leaving at once says nothing about progress.
    let (latest, seen) = episodes
        .iter()
        .filter_map(|e| watch(e).map(|w| (*e, w)))
        .filter(|(_, w)| w.complete || resumable(&w.item))
        .max_by_key(|(e, w)| (w.updated, order(e)))?;
    if !seen.complete {
        return Some((latest, seen.updated));
    }
    let current = order(latest);
    episodes
        .iter()
        .filter(|e| order(e) > current && (order(e).0 > 0 || current.0 == 0))
        .filter(|e| !watch(e).is_some_and(|w| w.complete))
        .min_by_key(|e| order(e))
        .map(|e| (*e, seen.updated))
}
/// "Seguir viendo" for a file library: everything half-watched plus the next
/// episode of each series, most recent first.
fn resume_row(items: &[Item], preferences: &data::Preferences, scope: &str) -> Vec<Item> {
    let mut row: Vec<(&Item, u64)> = items
        .iter()
        .filter_map(|item| {
            let watch = preferences.history.get(&format!("{scope}|{}", item.id))?;
            resumable(&watch.item).then_some((item, watch.updated))
        })
        .collect();
    let mut series = std::collections::HashMap::<&str, Vec<&Item>>::new();
    for item in items.iter().filter(|i| i.kind == "Episode") {
        if let Some(id) = item.series_id.as_deref() {
            series.entry(id).or_default().push(item);
        }
    }
    for episodes in series.values() {
        if let Some((next, updated)) = next_up(episodes, preferences, scope)
            && !row.iter().any(|(item, _)| item.id == next.id)
        {
            row.push((next, updated));
        }
    }
    row.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
    row.into_iter().map(|(item, _)| item.clone()).collect()
}
fn same_title(a: &str, b: &str) -> bool {
    let normalize = |s: &str| {
        let s = s
            .rsplit_once(" (")
            .filter(|(_, year)| {
                year.len() == 5
                    && year.ends_with(')')
                    && year[..4].bytes().all(|c| c.is_ascii_digit())
            })
            .map_or(s, |(title, _)| title);
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    !a.is_empty() && !b.is_empty() && normalize(a) == normalize(b)
}
fn same_work(a: &Item, b: &Item) -> bool {
    if a.kind != b.kind {
        return false;
    }
    if a.kind == "Episode" {
        return a.parent_index_number.is_some()
            && a.index_number.is_some()
            && a.parent_index_number == b.parent_index_number
            && a.index_number == b.index_number
            && same_title(
                a.series_name.as_deref().unwrap_or(""),
                b.series_name.as_deref().unwrap_or(""),
            );
    }
    let shared_id = a.provider_ids.iter().any(|(k, v)| {
        !v.is_empty()
            && b.provider_ids
                .iter()
                .any(|(bk, bv)| k.eq_ignore_ascii_case(bk) && v == bv)
    });
    shared_id
        || (same_title(&a.name, &b.name)
            && a.production_year.is_some()
            && a.production_year == b.production_year)
}
// One-time bridge from already-saved server history to the same files in a direct source.
// Exact, unique matches only. Existing direct-source progress is never overwritten.
pub fn import_direct_history(preferences: &mut data::Preferences, source: &str, items: &[Item]) {
    if preferences.imported_history_sources.contains(source) {
        return;
    }
    let old = preferences.history.clone();
    for profile in preferences.local_profiles.keys() {
        let suffix = format!("|{profile}");
        for (key, watch) in &old {
            let Some((scope, _)) = key.rsplit_once('|') else {
                continue;
            };
            if !scope.ends_with(&suffix)
                || !(scope.starts_with("http://") || scope.starts_with("https://"))
            {
                continue;
            }
            let mut candidates = items.iter().filter(|i| same_work(&watch.item, i));
            let Some(item) = candidates.next() else {
                continue;
            };
            if candidates.next().is_some() {
                continue;
            }
            let destination = format!("{source}|{profile}|{}", item.id);
            let mut imported =
                Watch::new(item.clone(), watch.position, watch.duration, watch.complete);
            imported.updated = watch.updated;
            preferences
                .history
                .entry(destination.clone())
                .or_insert(imported);
            if let Some(favorite) = preferences.favorites.get(key).copied() {
                preferences.favorites.entry(destination).or_insert(favorite);
            }
        }
    }
    preferences.imported_history_sources.insert(source.into());
}
fn apply_profile_state(item: &mut Item, preferences: &data::Preferences, scope: &str) {
    let key = format!("{scope}|{}", item.id);
    item.user_data = Some(UserData::default());
    if let Some(watch) = preferences.history.get(&key) {
        item.user_data = watch.item.user_data.clone();
        item.run_time_ticks = watch.item.run_time_ticks.or(item.run_time_ticks);
    }
    item.user_data
        .get_or_insert_with(UserData::default)
        .is_favorite = preferences.favorites.get(&key).copied().unwrap_or(false);
}
impl Megalodon {
    pub(super) fn visible_resume(&self) -> Vec<Item> {
        let scope = self.profile_key(&self.preferences.local_profile);
        self.resume_items
            .iter()
            .filter(|item| {
                !self
                    .preferences
                    .hidden_resume
                    .contains(&format!("{scope}|{}", item.id))
            })
            .cloned()
            .collect()
    }
    pub(super) fn hide_resume(&mut self, item: &Item) {
        let key = format!(
            "{}|{}",
            self.profile_key(&self.preferences.local_profile),
            item.id
        );
        if self.preferences.hidden_resume.insert(key.clone())
            && let Err(e) = self.save_preferences()
        {
            self.preferences.hidden_resume.remove(&key);
            self.error = Some(e);
        }
    }
    pub(super) fn record_watch(&mut self, item: Item, position: f64, duration: f64, ended: bool) {
        if self.no_report || item.id.is_empty() {
            return;
        }
        if self.catalog.is_none() {
            return;
        }
        let key = format!(
            "{}|{}",
            self.profile_key(&self.preferences.local_profile),
            item.id
        );
        let watch = Watch::new(item, position, duration, ended);
        self.preferences.hidden_resume.remove(&key);
        self.preferences.positions.remove(&key);
        self.update_item(&watch.item);
        self.resume_items.retain(|i| i.id != watch.item.id);
        if resumable(&watch.item) {
            self.resume_items.insert(0, watch.item.clone());
        }
        let complete = watch.complete;
        self.preferences.history.insert(key, watch);
        // A finished episode hands its place to the next one.
        if complete && self.files.is_some() {
            self.refresh_file_resume();
        }
    }
    pub(super) fn refresh_file_resume(&mut self) {
        let Some(files) = self.files.clone() else {
            return;
        };
        let scope = self.profile_key(&self.preferences.local_profile);
        let mut row = resume_row(&files.items, &self.preferences, &scope);
        for item in &mut row {
            self.local_state(item);
        }
        self.resume_items = row;
    }
    /// Marks episodes as watched or not for the current profile only.
    pub(super) fn set_watched(&mut self, items: &[Item], watched: bool) {
        let scope = self.profile_key(&self.preferences.local_profile);
        let previous = self.preferences.history.clone();
        for item in items {
            let key = format!("{scope}|{}", item.id);
            if watched {
                let duration = item.run_time_ticks.unwrap_or(0) as f64 / 10_000_000.0;
                self.preferences
                    .history
                    .insert(key, Watch::new(item.clone(), 0.0, duration, true));
            } else {
                self.preferences.history.remove(&key);
            }
        }
        if let Err(error) = self.save_preferences() {
            self.preferences.history = previous;
            self.error = Some(error);
            return;
        }
        for item in items {
            let mut item = item.clone();
            self.local_state(&mut item);
            self.update_item(&item);
        }
        if self.files.is_some() {
            self.refresh_file_resume();
        } else {
            self.resume_items.retain(resumable);
        }
    }
    pub(super) fn update_item(&mut self, item: &Item) {
        if let Some(catalog) = &mut self.catalog {
            let catalog = Arc::make_mut(catalog);
            if let Some(old) = catalog.items.iter_mut().find(|i| i.id == item.id) {
                *old = item.clone();
            }
        }
        if self.detail.as_ref().is_some_and(|i| i.id == item.id) {
            self.detail = Some(item.clone());
        }
        if let Some(old) = self.episodes.iter_mut().find(|i| i.id == item.id) {
            *old = item.clone();
        }
        if let Some(old) = self.resume_items.iter_mut().find(|i| i.id == item.id) {
            *old = item.clone();
        }
    }
    pub(super) fn local_state(&self, item: &mut Item) {
        if let Some(parent) = item
            .series_id
            .as_ref()
            .and_then(|id| self.metadata.patches.get(id))
        {
            parent.apply_episode(item);
        }
        if let Some(patch) = self.metadata.patches.get(&item.id) {
            patch.apply(item);
        }
        for (id, kind) in self.metadata.uploads.keys() {
            if id == &item.id {
                if kind == "Backdrop" {
                    if !item.backdrop_image_tags.iter().any(|t| t == "local") {
                        item.backdrop_image_tags.insert(0, "local".into());
                    }
                } else {
                    item.image_tags.insert(kind.clone(), "local".into());
                }
            }
        }
        let scope = self.profile_key(&self.preferences.local_profile);
        apply_profile_state(item, &self.preferences, &scope);
    }
    pub(super) fn refresh_profile_state(&mut self) {
        if let Some(catalog) = self.catalog.take() {
            let mut catalog = (*catalog).clone();
            for item in &mut catalog.items {
                self.local_state(item);
            }
            self.catalog = Some(Arc::new(catalog));
        }
        if self.files.is_some() {
            self.refresh_file_resume();
            return;
        }
        let prefix = format!("{}|", self.profile_key(&self.preferences.local_profile));
        let mut watched: Vec<_> = self
            .preferences
            .history
            .iter()
            .filter(|(key, watch)| key.starts_with(&prefix) && resumable(&watch.item))
            .map(|(_, w)| w.clone())
            .collect();
        watched.sort_by_key(|w| std::cmp::Reverse(w.updated));
        self.resume_items = watched
            .into_iter()
            .filter_map(|mut w| {
                let exists = self.catalog.as_ref().is_some_and(|c| {
                    c.items
                        .iter()
                        .any(|i| i.id == w.item.id || Some(&i.id) == w.item.series_id.as_ref())
                });
                if !exists {
                    return None;
                }
                self.local_state(&mut w.item);
                Some(w.item)
            })
            .collect();
    }
    pub(super) fn toggle_favorite(&mut self, _ctx: &Context, mut item: Item) {
        let favorite = !item.user_data.as_ref().is_some_and(|d| d.is_favorite);
        let key = format!(
            "{}|{}",
            self.profile_key(&self.preferences.local_profile),
            item.id
        );
        let previous = self.preferences.favorites.insert(key.clone(), favorite);
        if let Err(e) = self.save_preferences() {
            if let Some(old) = previous {
                self.preferences.favorites.insert(key, old);
            } else {
                self.preferences.favorites.remove(&key);
            }
            self.error = Some(e);
            return;
        }
        item.user_data
            .get_or_insert_with(UserData::default)
            .is_favorite = favorite;
        self.update_item(&item);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn episode(season: u32, number: u32) -> Item {
        Item {
            id: format!("s{season}e{number}"),
            kind: "Episode".into(),
            series_id: Some("pokemon".into()),
            parent_index_number: Some(season),
            index_number: Some(number),
            ..Default::default()
        }
    }
    fn watched(p: &mut data::Preferences, item: &Item, position: f64, ended: bool, at: u64) {
        let mut watch = Watch::new(item.clone(), position, 1200.0, ended);
        watch.updated = at;
        p.history.insert(format!("drive|anto|{}", item.id), watch);
    }
    fn row(items: &[Item], p: &data::Preferences) -> Vec<String> {
        resume_row(items, p, "drive|anto")
            .into_iter()
            .map(|i| i.id)
            .collect()
    }
    #[test]
    fn a_finished_episode_hands_its_place_to_the_next_one() {
        let mut p: data::Preferences = serde_json::from_str("{}").unwrap();
        let items = [
            episode(0, 1),
            episode(1, 1),
            episode(1, 2),
            episode(1, 3),
            episode(2, 1),
        ];
        assert!(row(&items, &p).is_empty());
        watched(&mut p, &items[1], 0.0, true, 10);
        assert_eq!(row(&items, &p), ["s1e2"]);
        assert!(resume_row(&items, &p, "drive|other").is_empty());
        // Opened and closed at once: the series must not leave the row.
        watched(&mut p, &items[2], 0.0, false, 20);
        assert_eq!(row(&items, &p), ["s1e2"]);
        watched(&mut p, &items[2], 300.0, false, 30);
        assert_eq!(row(&items, &p), ["s1e2"]);
        // The season ends and the next one continues; specials never interrupt.
        watched(&mut p, &items[2], 0.0, true, 40);
        watched(&mut p, &items[3], 0.0, true, 50);
        assert_eq!(row(&items, &p), ["s2e1"]);
        watched(&mut p, &items[4], 0.0, true, 60);
        assert!(row(&items, &p).is_empty());
    }
    #[test]
    fn an_old_unfinished_episode_does_not_hide_where_the_series_continues() {
        let mut p: data::Preferences = serde_json::from_str("{}").unwrap();
        let items = [episode(1, 1), episode(1, 2), episode(1, 3)];
        watched(&mut p, &items[0], 300.0, false, 10);
        watched(&mut p, &items[1], 0.0, true, 20);
        let all: Vec<_> = items.iter().collect();
        assert_eq!(next_up(&all, &p, "drive|anto").unwrap().0.id, "s1e3");
        assert_eq!(row(&items, &p), ["s1e3", "s1e1"]);
    }
    #[test]
    fn direct_migration_keeps_people_separate_and_rejects_ambiguous_episodes() {
        let mut p: data::Preferences = serde_json::from_str("{}").unwrap();
        p.local_profiles.insert("alice".into(), "Alice".into());
        p.local_profiles.insert("bob".into(), "Bob".into());
        let old = Item {
            id: "server-id".into(),
            kind: "Episode".into(),
            series_name: Some("Dragon Ball".into()),
            parent_index_number: Some(1),
            index_number: Some(2),
            ..Default::default()
        };
        let direct = Item {
            id: "file-id".into(),
            series_name: Some("Dragon Ball (1986)".into()),
            ..old.clone()
        };
        p.history.insert(
            "http://localhost|alice|server-id".into(),
            Watch::new(old, 42.0, 900.0, false),
        );
        import_direct_history(&mut p, "drive", std::slice::from_ref(&direct));
        assert_eq!(p.history["drive|alice|file-id"].position, 42.0);
        assert!(!p.history.contains_key("drive|bob|file-id"));
        let duplicate = Item {
            id: "duplicate".into(),
            ..direct.clone()
        };
        import_direct_history(&mut p, "another", &[direct, duplicate]);
        assert!(!p.history.keys().any(|k| k.starts_with("another|")));
    }
    #[test]
    fn profiles_and_sources_never_inherit_each_others_progress_or_server_state() {
        let mut preferences: data::Preferences = serde_json::from_str("{}").unwrap();
        let mut item = Item {
            id: "film".into(),
            user_data: Some(UserData {
                is_favorite: true,
                played: true,
                playback_position_ticks: 900_000_000,
            }),
            ..Default::default()
        };
        preferences.history.insert(
            "drive|alice|film".into(),
            Watch::new(item.clone(), 42.25, 180.0, false),
        );
        preferences
            .favorites
            .insert("drive|alice|film".into(), true);
        apply_profile_state(&mut item, &preferences, "drive|alice");
        assert!(item.user_data.as_ref().unwrap().is_favorite);
        assert_eq!(
            item.user_data.as_ref().unwrap().playback_position_ticks,
            422_500_000
        );
        for scope in ["drive|bob", "folder|alice", "jellyfin|alice"] {
            apply_profile_state(&mut item, &preferences, scope);
            let state = item.user_data.as_ref().unwrap();
            assert!(!state.is_favorite && !state.played);
            assert_eq!(state.playback_position_ticks, 0);
        }
        apply_profile_state(&mut item, &preferences, "drive|alice");
        assert_eq!(
            item.user_data.as_ref().unwrap().playback_position_ticks,
            422_500_000
        );
    }
    #[test]
    fn hidden_titles_keep_progress_and_are_scoped_to_one_profile_and_library() {
        let mut prefs: data::Preferences = serde_json::from_str("{}").unwrap();
        let key = "drive|alice|film";
        let mut film = Item {
            id: "film".into(),
            ..Default::default()
        };
        prefs
            .history
            .insert(key.into(), Watch::new(film.clone(), 42.0, 3600.0, false));
        prefs.hidden_resume.insert(key.into());
        let saved = serde_json::to_vec(&prefs).unwrap();
        let restored: data::Preferences = serde_json::from_slice(&saved).unwrap();
        assert!(restored.hidden_resume.contains(key));
        assert!(!restored.hidden_resume.contains("drive|bob|film"));
        assert!(!restored.hidden_resume.contains("folder|alice|film"));
        apply_profile_state(&mut film, &restored, "drive|alice");
        assert_eq!(film.user_data.unwrap().playback_position_ticks, 420_000_000);
    }
    #[test]
    fn finished_titles_leave_resume_and_unknown_lengths_stay_resumable() {
        let item = Item {
            id: "test".into(),
            kind: "Episode".into(),
            ..Default::default()
        };
        assert!(resumable(&Watch::new(item.clone(), 42.25, 0.0, false).item));
        assert!(!resumable(
            &Watch::new(item.clone(), 96.0, 100.0, false).item
        ));
        assert!(!resumable(&Watch::new(item.clone(), 42.0, 0.0, true).item));
        assert_eq!(
            Watch::new(item, 42.25, 100.0, false)
                .item
                .user_data
                .unwrap()
                .playback_position_ticks,
            422_500_000
        );
    }
}
