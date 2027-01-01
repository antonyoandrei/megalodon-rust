//! When the shared state is read and written, and what the screen does with it.
use super::{
    sync::{Applied, Ledger, Local, Parcel, Pull, Shared},
    *,
};
use controls::{self as ctl, ButtonStyle, Icon, muted};
use std::sync::atomic::{AtomicBool, Ordering};

/// Local changes are noticed this often.
const NOTICE: Duration = Duration::from_secs(5);
/// Time for a few changes in a row to travel together.
const GATHER: Duration = Duration::from_secs(12);
const GATHER_PLAYING: Duration = Duration::from_secs(60);
const READ_AGAIN: Duration = Duration::from_secs(180);
const READ_AGAIN_AWAY: Duration = Duration::from_secs(900);
const RETRY: Duration = Duration::from_secs(120);
const SEND_WAIT: Duration = Duration::from_secs(60);
/// Closing waits for the last minutes watched, but never for long.
const LAST_SEND_WAIT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct State {
    ledger: Ledger,
    busy: bool,
    failed: bool,
    read_only: bool,
    noticed: Option<Instant>,
    read: Option<Instant>,
    sent: Option<Instant>,
    tried: Option<Instant>,
    cancel: Arc<AtomicBool>,
    /// What is on its way: the state, the titles.
    sending: (bool, bool),
    /// What this device is looking up, and the preferences it does it with.
    found: HashMap<String, metadata::Patch>,
    run: Option<u64>,
}
pub struct Reading {
    pull: Pull,
    read_only: bool,
    /// The library again, when its images have changed anywhere.
    renewed: Option<files::Files>,
}

fn elapsed(since: Option<Instant>, wait: Duration) -> bool {
    since.is_none_or(|at| at.elapsed() >= wait)
}

impl Megalodon {
    fn with_ledger<T>(&mut self, act: impl FnOnce(&mut Ledger, &mut Local) -> T) -> Option<T> {
        let files = self.files.clone()?;
        let mut ledger = std::mem::take(&mut self.sync.ledger);
        let result = act(
            &mut ledger,
            &mut Local {
                preferences: &mut self.preferences,
                choices: &mut self.metadata.choices,
                settings: &mut self.metadata.settings,
                files: &files,
            },
        );
        self.sync.ledger = ledger;
        Some(result)
    }
    pub(super) fn shares(&self) -> bool {
        self.files
            .as_ref()
            .is_some_and(|f| Shared::supports(&f.source) && f.source.id == self.sync.ledger.source)
    }
    /// A library has just been listed: this device's copy of the shared state
    /// gives it its images and progress at once, before any connection.
    pub(super) fn open_state(&mut self, ctx: &Context) {
        let Some(files) = self.files.clone() else {
            return;
        };
        if self.sync.ledger.source != files.source.id {
            self.sync.cancel.store(true, Ordering::Relaxed);
            self.sync = State::default();
            if !Shared::supports(&files.source) {
                return;
            }
            self.sync.ledger = Ledger::load(&files.source.id);
        }
        if self.sync.ledger.adopted {
            self.notice_changes(ctx);
        }
        self.share_titles();
    }
    /// Notes local changes and applies whatever was waiting for its title.
    pub(super) fn notice_changes(&mut self, ctx: &Context) {
        self.sync.noticed = Some(Instant::now());
        if !self.shares() || !self.sync.ledger.adopted || self.no_report {
            return;
        }
        let before = self.sync.ledger.unsent;
        let Some((applied, changed)) = self.with_ledger(|ledger, local| {
            ledger.unsent = false;
            let applied = ledger.reconcile(local, sync::now());
            let changed = ledger.unsent;
            ledger.unsent |= before;
            (applied, changed)
        }) else {
            return;
        };
        if changed || applied.any() {
            let _ = self.sync.ledger.save();
        }
        if applied.any() {
            self.show_applied(ctx, applied);
        }
    }
    /// Shared images and facts over the ones already on screen.
    fn share_titles(&mut self) {
        let Some(files) = self.files.clone().filter(|_| self.shares()) else {
            return;
        };
        for item in files.items.iter().filter(|i| i.kind != "Episode") {
            let current = self.metadata.patches.remove(&item.id);
            if let Some(patch) = self.sync.ledger.overlay(&files, &item.id, current) {
                let patch = self.with_choices(patch);
                self.metadata.patches.insert(item.id.clone(), patch);
            }
        }
    }
    fn show_applied(&mut self, ctx: &Context, applied: Applied) {
        if applied.preferences {
            let key = self.identity_key(&self.preferences.local_profile);
            if self.active_preferences != key {
                // The person in use has changed: nothing of theirs is the
                // previous one's, so there is nothing to remember first.
                self.addons.reset();
                self.preferences.activate_settings(&key);
                self.active_preferences = key;
            }
            self.auto_next = self.preferences.auto_next;
            if let Err(e) = self.save_preferences() {
                self.error = Some(e);
            }
        }
        if applied.choices
            && let Err(e) = metadata::save_choices(&self.metadata.choices)
        {
            self.error = Some(e);
        }
        if applied.policy
            && let Err(e) = self.metadata.settings.save()
        {
            self.error = Some(e);
        }
        self.share_titles();
        self.refresh_files(ctx);
        let Some(files) = self.files.clone() else {
            return;
        };
        let renew = |id: &str| files.items.iter().find(|i| i.id == id).cloned();
        if let Some(mut item) = self.detail.as_ref().and_then(|i| renew(&i.id)) {
            self.local_state(&mut item);
            self.detail = Some(item);
        }
        let mut episodes = std::mem::take(&mut self.episodes);
        for episode in &mut episodes {
            if let Some(mut item) = renew(&episode.id) {
                self.local_state(&mut item);
                *episode = item;
            }
        }
        self.episodes = episodes;
        if self.page == Page::Profiles {
            self.list_profiles();
        }
    }

    pub(super) fn poll_state(&mut self, ctx: &Context) {
        if !self.shares() {
            return;
        }
        if elapsed(self.sync.noticed, NOTICE) {
            self.notice_changes(ctx);
            // Preferences that arrived from another device need their own search.
            if self.sync.ledger.adopted
                && !self.metadata.busy
                && self.sync.run != Some(self.sync.ledger.basis())
            {
                self.start_metadata(ctx);
            }
        }
        if self.sync.busy || (self.sync.failed && !elapsed(self.sync.tried, RETRY)) {
            return;
        }
        let playing = self.playback.is_some() || self.preparing;
        let again = if ctx.input(|i| i.focused) {
            READ_AGAIN
        } else {
            READ_AGAIN_AWAY
        };
        let read = !playing && elapsed(self.sync.read, again);
        let gather = if playing { GATHER_PLAYING } else { GATHER };
        let parcel = if !read && elapsed(self.sync.sent, gather) {
            self.parcel()
        } else {
            None
        };
        if read {
            self.read_state(ctx);
        } else if let Some(parcel) = parcel {
            self.send_state(ctx, parcel);
        }
    }
    fn parcel(&self) -> Option<Parcel> {
        if self.sync.read_only || self.no_report || cfg!(feature = "dev-preview") {
            return None;
        }
        self.sync.ledger.parcel()
    }
    fn read_state(&mut self, ctx: &Context) {
        let Some(files) = self.files.clone() else {
            return;
        };
        self.sync.busy = true;
        self.sync.tried = Some(Instant::now());
        let art_folder = self.metadata.settings.art_folder.clone();
        let (device, adopted) = (self.sync.ledger.device.clone(), self.sync.ledger.adopted);
        let (tx, ctx, cancel) = (self.tx.clone(), ctx.clone(), self.sync.cancel.clone());
        self.rt.spawn_blocking(move || {
            let source = &files.source;
            let result = Shared::open(source, &files.state_root).and_then(|shared| {
                let pull = shared.pull((&source.id, &device, adopted), &cancel)?;
                Ok(Reading {
                    renewed: shared
                        .images(&files, &cancel)
                        .and_then(|art| files.with_art(art, &art_folder)),
                    pull,
                    read_only: shared.read_only,
                })
            });
            let _ = tx.send(Message::StateRead(source.id.clone(), result));
            ctx.request_repaint();
        });
    }
    fn send_state(&mut self, ctx: &Context, parcel: Parcel) {
        let Some(files) = self.files.clone() else {
            return;
        };
        self.sync.busy = true;
        self.sync.tried = Some(Instant::now());
        // Anything that changes from here on goes in the next one.
        let ledger = &mut self.sync.ledger;
        self.sync.sending = (
            std::mem::take(&mut ledger.unsent),
            std::mem::take(&mut ledger.unsent_titles),
        );
        let (tx, ctx, cancel) = (self.tx.clone(), ctx.clone(), self.sync.cancel.clone());
        self.rt.spawn_blocking(move || {
            let result = Shared::open(&files.source, &files.state_root)
                .and_then(|shared| shared.push(&parcel, &cancel, SEND_WAIT));
            let _ = tx.send(Message::StateSent(files.source.id.clone(), result));
            ctx.request_repaint();
        });
    }
    pub(super) fn state_read(
        &mut self,
        ctx: &Context,
        source: &str,
        result: Result<Reading, String>,
    ) {
        if source != self.sync.ledger.source {
            return;
        }
        self.sync.busy = false;
        self.sync.failed = result.is_err();
        let Ok(reading) = result else { return };
        self.sync.read = Some(Instant::now());
        self.sync.read_only = reading.read_only;
        if self.no_report || !self.shares() {
            return;
        }
        if let Some(files) = reading.renewed {
            self.renew_images(files);
        }
        if !self.sync.ledger.adopted {
            keep_a_copy();
        }
        let Some((applied, titles, fresh)) =
            self.with_ledger(|ledger, local| ledger.receive(reading.pull, local))
        else {
            return;
        };
        let _ = self.sync.ledger.save();
        if titles {
            let _ = self.sync.ledger.save_titles();
        }
        if applied.any() || titles {
            self.show_applied(ctx, applied);
        }
        if fresh && self.onboarding.is_none() && self.playback.is_none() {
            self.open_profiles(ctx);
        }
    }
    /// An image has just been saved: read its folder again and tell the others.
    pub(super) fn image_saved(&mut self) {
        self.sync.read = None;
    }
    /// Posters and avatars that somebody added, replaced or deleted, here, on
    /// another device or straight in Drive.
    fn renew_images(&mut self, files: files::Files) {
        // The library already has these; the copies made when uploading them
        // would hide whatever replaces them later.
        self.metadata
            .uploads
            .retain(|key, _| !files.pictures.contains_key(key));
        self.profiles
            .uploaded_avatars
            .retain(|own| !files.avatars.iter().any(|a| a.id == own.id));
        // Handled like any other reading of the library.
        let _ = self.tx.send(Message::Files(self.session_epoch, Ok(files)));
    }
    pub(super) fn state_sent(&mut self, source: &str, result: Result<(), String>) {
        if source != self.sync.ledger.source {
            return;
        }
        self.sync.busy = false;
        self.sync.sent = Some(Instant::now());
        self.sync.failed = result.is_err();
        if result.is_err() {
            self.send_again();
        }
        let _ = self.sync.ledger.save();
    }
    fn send_again(&mut self) {
        let (state, titles) = std::mem::take(&mut self.sync.sending);
        self.sync.ledger.unsent |= state;
        self.sync.ledger.unsent_titles |= titles;
    }
    pub(super) fn state_writable(&mut self) {
        self.sync.read_only = false;
        self.sync.failed = false;
        self.sync.read = None;
    }

    pub(super) fn metadata_started(&mut self) {
        self.sync.run = Some(self.sync.ledger.basis());
        self.sync.found.clear();
    }
    pub(super) fn metadata_found(&mut self, patch: metadata::Patch) -> metadata::Patch {
        let Some(files) = self.files.clone().filter(|_| self.shares()) else {
            return patch;
        };
        self.sync.found.insert(patch.id.clone(), patch.clone());
        let id = patch.id.clone();
        self.sync
            .ledger
            .overlay(&files, &id, Some(patch))
            .unwrap_or_default()
    }
    pub(super) fn metadata_finished(&mut self, complete: bool) {
        let found = std::mem::take(&mut self.sync.found);
        if let Some(files) = self.files.clone()
            && complete
            && self.shares()
            && self.sync.ledger.adopted
            && self.sync.run == Some(self.sync.ledger.basis())
        {
            let tmdb = self.metadata.tmdb_status == metadata::TMDB_VERIFIED;
            self.sync.ledger.record(&files, &found, tmdb);
        }
    }

    /// Closing: what was watched until now must be there for the next device.
    pub(super) fn close_state(&mut self) {
        self.sync.cancel.store(true, Ordering::Relaxed);
        if self.shares() && self.sync.ledger.adopted && !self.no_report {
            self.with_ledger(|ledger, local| ledger.reconcile(local, sync::now()));
        }
        if self.sync.busy {
            // The interrupted sending may not have arrived.
            self.send_again();
        }
        if let (Some(files), true) = (self.files.clone(), self.shares())
            && !self.sync.failed
            && let Some(parcel) = self.parcel()
        {
            let sent = Shared::open(&files.source, &files.state_root)
                .and_then(|shared| shared.push(&parcel, &AtomicBool::new(false), LAST_SEND_WAIT));
            if sent.is_ok() {
                self.sync.ledger.unsent = false;
                self.sync.ledger.unsent_titles = false;
            }
        }
        if self.shares() && self.sync.ledger.adopted {
            // What could not be sent goes out the next time Megalodon opens.
            let _ = self.sync.ledger.save();
        }
    }

    /// One line under the connection in use, with the permission if it is missing.
    pub(super) fn state_settings(&mut self, ui: &mut Ui) {
        if !self.shares() {
            return;
        }
        let state = &self.sync;
        let (icon, text) = if state.read_only {
            (
                Icon::Cloud,
                "Este equipo ve lo que guardan los demás, pero aún no puede guardar lo suyo en Drive.",
            )
        } else if state.failed {
            (
                Icon::Cloud,
                "No se ha podido llegar a Drive. Tu progreso está a salvo aquí y se enviará después.",
            )
        } else if !state.ledger.adopted || state.ledger.unsent || state.ledger.unsent_titles {
            (
                Icon::Cloud,
                "Poniendo al día perfiles, progreso e imágenes…",
            )
        } else {
            (
                Icon::Check,
                "Perfiles, progreso e imágenes iguales en todos tus equipos.",
            )
        };
        let read_only = state.read_only;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ctl::icon(
            ui.painter(),
            Rect::from_center_size(row.left_center() + vec2(32.0, 0.0), Vec2::splat(18.0)),
            icon,
            muted(),
        );
        let label = super::ui::paragraph(ui, text, row.width() - 80.0, 13.0, muted(), 1);
        ui.painter().galley(
            pos2(row.left() + 60.0, row.center().y - label.size().y / 2.0),
            label,
            muted(),
        );
        if read_only
            && self.files.as_ref().is_some_and(|f| {
                matches!(&f.source.kind, sources::Kind::Drive { config, .. }
                    if config.starts_with(data::data_dir().join("drive")))
            })
        {
            let (r, _) = ui.allocate_exact_size(vec2(260.0, 44.0), Sense::hover());
            if ctl::button(
                ui,
                r.translate(vec2(56.0, 0.0)),
                "Permitir guardar en Drive",
                Some(Icon::Cloud),
                ButtonStyle::Soft,
            )
            .clicked()
            {
                self.allow_drive_writes(ui.ctx());
            }
            if !self.metadata.status.is_empty() {
                ui.label(
                    RichText::new(&self.metadata.status)
                        .size(13.0)
                        .color(muted()),
                );
            }
        }
        ui.add_space(8.0);
    }
}

/// Before the shared state touches anything, this device's data is set aside.
fn keep_a_copy() {
    let folder = data::data_dir();
    for name in ["preferences", "artwork-choices", "metadata-settings"] {
        let copy = folder.join(format!("{name}.before-sync.json"));
        if !copy.exists() {
            let _ = std::fs::copy(folder.join(format!("{name}.json")), copy);
        }
    }
}
