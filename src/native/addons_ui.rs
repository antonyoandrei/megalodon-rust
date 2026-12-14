use super::controls::{self as ctl, ButtonStyle, Icon, muted, text_color};
use super::*;
use addons::{Addon, Response as Reply};

fn hint(ui: &mut Ui, message: impl Into<String>) {
    ui.label(RichText::new(message.into()).size(14.0).color(muted()));
}

fn action(ui: &mut Ui, label: &str, primary: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    ctl::button(
        ui,
        r,
        label,
        None,
        if primary {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Soft
        },
    )
    .clicked()
}

fn info_row(ui: &mut Ui, addon: &Addon, reserve: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover());
    let width = r.width() - reserve - 56.;
    let glyph = Rect::from_center_size(r.left_center() + vec2(17., 0.), Vec2::splat(22.));
    ctl::icon(ui.painter(), glyph, Icon::Cloud, muted());
    let heading = ui::paragraph(ui, &addon.name, width, 16., text_color(), 1);
    let subtitle = ui::paragraph(
        ui,
        &format!("{} · {}", addon.host, addon.types()),
        width,
        13.,
        muted(),
        1,
    );
    ui.painter()
        .galley(r.min + vec2(42., 12.), heading, text_color());
    ui.painter()
        .galley(r.min + vec2(42., 36.), subtitle, muted());
    r
}

impl Megalodon {
    fn profile_addons(&self) -> &[Addon] {
        self.preferences
            .addons
            .get(&self.preferences.local_profile)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(super) fn addons_summary(&self) -> String {
        let list = self.profile_addons();
        if list.is_empty() {
            return "Añadir desde Stremio".into();
        }
        let count = list.iter().filter(|a| a.enabled).count();
        match count {
            0 => "Todos desactivados".into(),
            1 => "1 activo en este perfil".into(),
            _ => format!("{count} activos en este perfil"),
        }
    }

    fn save_addons(&mut self, list: Vec<Addon>) {
        let key = self.preferences.local_profile.clone();
        let original = self.preferences.addons.remove(&key);
        if !list.is_empty() {
            self.preferences.addons.insert(key.clone(), list);
        }
        if let Err(e) = self.save_preferences() {
            self.preferences.addons.remove(&key);
            if let Some(old) = original {
                self.preferences.addons.insert(key, old);
            }
            self.addons.error = Some(e);
        } else {
            self.addons.reset();
        }
    }

    fn request_addon(
        &mut self,
        ctx: &Context,
        work: impl Future<Output = Result<Reply, String>> + Send + 'static,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.addons.error = None;
        self.addons.request = self.addons.request.wrapping_add(1);
        let request = self.addons.request;
        self.addons.task = Some(self.rt.spawn(async move {
            let _ = tx.send(Message::Addon(request, work.await));
            ctx.request_repaint();
        }));
    }

    pub(super) fn addons_settings(&mut self, ui: &mut Ui) {
        let list = self.profile_addons();
        if let Some(pending) = &self.addons.pending {
            let replace = list
                .iter()
                .position(|a| a.id == pending.id && a.host == pending.host);
            info_row(ui, pending, 0.);
            hint(
                ui,
                "Al elegir esta fuente, recibirá el identificador de IMDb de ese título y, si corresponde, la temporada y el episodio.",
            );
            ui.add_space(16.);
            if action(
                ui,
                if replace.is_some() {
                    "Actualizar en este perfil"
                } else {
                    "Añadir a este perfil"
                },
                true,
            ) {
                let mut next = list.to_vec();
                if let Some(i) = replace {
                    next[i] = pending.clone();
                } else {
                    next.push(pending.clone());
                }
                self.save_addons(next);
            }
            if action(ui, "Cancelar", false) {
                self.addons.reset();
            }
        } else if self.addons.task.is_some() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
            ctl::loading(ui, r.center(), 12.);
            if action(ui, "Cancelar consulta", false) {
                self.addons.reset();
            }
        } else {
            for (i, addon) in list.iter().enumerate() {
                let row = info_row(ui, addon, 138.);
                let mut enabled = addon.enabled;
                if ctl::switch(
                    ui,
                    Rect::from_center_size(row.right_center() - vec2(112., 0.), vec2(44., 26.)),
                    &mut enabled,
                    &format!("Activar {}", addon.name),
                )
                .changed()
                {
                    let mut next = list.to_vec();
                    next[i].enabled = enabled;
                    self.save_addons(next);
                    return;
                }
                if ctl::button(
                    ui,
                    Rect::from_center_size(row.right_center() - vec2(40., 0.), vec2(80., 40.)),
                    "Quitar",
                    None,
                    ButtonStyle::Quiet,
                )
                .clicked()
                {
                    let mut next = list.to_vec();
                    next.remove(i);
                    self.save_addons(next);
                    return;
                }
            }
            if !list.is_empty() {
                ui.add_space(14.);
            }
            hint(
                ui,
                "Pega el enlace de un complemento de Stremio de confianza. Admite vídeo directo por HTTPS para películas y series con IMDb.",
            );
            ui.add_space(10.);
            let edit = ui.add(
                TextEdit::singleline(&mut self.addons.input)
                    .id(Id::new("addon-url"))
                    .hint_text("https://…/manifest.json")
                    .password(true)
                    .char_limit(8192)
                    .desired_width(f32::INFINITY)
                    .margin(vec2(12., 13.)),
            );
            if edit.changed() {
                self.addons.error = None;
            }
            ui.add_space(10.);
            let valid = !self.addons.input.trim().is_empty();
            if ui
                .add_enabled_ui(valid, |ui| action(ui, "Comprobar enlace", valid))
                .inner
                || (valid && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                let input = self.addons.input.clone();
                self.request_addon(ui.ctx(), async move {
                    addons::inspect(input).await.map(Reply::Manifest)
                });
            }
        }
        if let Some(e) = &self.addons.error {
            ui.add_space(8.);
            ui.label(e);
        }
    }

    pub(super) fn other_sources_button(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        item: &Item,
        next: Option<&Item>,
    ) {
        let target = next.unwrap_or(item);
        let episode = target.kind == "Episode";
        if (!episode && target.kind != "Movie")
            || !self.profile_addons().iter().any(|a| a.supports(episode))
        {
            return;
        }
        if !ctl::button(ui, r, "Otras fuentes", Some(Icon::Cloud), ButtonStyle::Soft).clicked() {
            return;
        }
        let parent = if item.kind == "Series" {
            Some(item)
        } else {
            self.catalog.as_ref().and_then(|cat| {
                cat.items
                    .iter()
                    .find(|i| Some(&i.id) == target.series_id.as_ref())
            })
        };
        self.addons.reset();
        self.addons.target = Some(addons::Target::new(target.clone(), parent));
    }

    pub(super) fn sources_picker(&mut self, ctx: &Context) {
        if self.addons.target.is_none() {
            return;
        }
        if self.page != Page::Detail
            || ctl::dialog(ctx, "stream-source", "Otras fuentes", 520., |ui| {
                self.source_choices(ui)
            })
        {
            self.addons.reset();
        }
    }

    fn source_choices(&mut self, ui: &mut Ui) {
        let Some(target) = self.addons.target.as_ref() else {
            return;
        };
        let series = target.series;
        let name = if series {
            format!(
                "T{} · E{}   {}",
                target.item.parent_index_number.unwrap_or_default(),
                target.item.index_number.unwrap_or_default(),
                target.item.name
            )
        } else {
            target.item.name.clone()
        };
        hint(ui, name);
        ui.add_space(12.);
        let Some(id) = target.video_id.clone() else {
            hint(
                ui,
                "Falta el identificador de IMDb o el número de episodio. Actualiza la ficha desde Imágenes y fichas.",
            );
            return;
        };
        if let Some(name) = &self.addons.provider {
            ui.label(RichText::new(name).size(17.));
            if self.addons.task.is_some() {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
                ctl::loading(ui, r.center(), 12.);
            }
            if let Some(e) = &self.addons.error {
                hint(ui, e);
            }
            for stream in &self.addons.streams {
                if ctl::menu_row(ui, &stream.label, &stream.detail, false).clicked() {
                    let mut item = target.item.clone();
                    let url = stream.url.clone();
                    self.addons.reset();
                    self.stop();
                    self.local_state(&mut item);
                    let start = item
                        .user_data
                        .as_ref()
                        .filter(|d| !d.played)
                        .map_or(0., |d| d.playback_position_ticks as f64 / 10_000_000.);
                    self.error = None;
                    self.start_playback(data::Playback {
                        item,
                        url,
                        start,
                        headers: String::new(),
                        session_id: String::new(),
                        source_id: String::new(),
                        subtitles: Vec::new(),
                    });
                    return;
                }
            }
            ui.add_space(12.);
            if action(ui, "Volver a los complementos", false) {
                let target = self.addons.target.take();
                self.addons.reset();
                self.addons.target = target;
            }
        } else {
            for addon in self.profile_addons().iter().filter(|a| a.supports(series)) {
                if ctl::menu_row(ui, &addon.name, &addon.host, false).clicked() {
                    let addon = addon.clone();
                    self.addons.provider = Some(addon.name.clone());
                    self.request_addon(ui.ctx(), async move {
                        addons::lookup(addon, series, id).await.map(Reply::Streams)
                    });
                    return;
                }
            }
            ui.add_space(12.);
            hint(
                ui,
                "Solo el complemento que elijas recibirá el identificador de este título.",
            );
        }
    }
}
