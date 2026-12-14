//! First run: name and avatar, a way of seeing the app, then a library.
//! Four short steps; every one can be changed later in Ajustes.
use super::controls::{self as ctl, ButtonStyle, Icon};
use super::profile_ui::paint_avatar;
use super::*;
use egui::emath::GuiRounding;

pub(super) const STEPS: usize = 4;

/// Swatches work without a library on first run. In settings, hovering or
/// focusing one previews its colours on the same still, without saving it.
fn swatches(ui: &mut Ui, current: usize) -> (usize, Option<usize>) {
    let count = ctl::THEMES.len();
    let cols = if ui.available_width() < 500. {
        3
    } else {
        count
    };
    let width = ui.available_width() / cols as f32;
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), count.div_ceil(cols) as f32 * 90.),
        Sense::hover(),
    );
    let mut pick = None;
    let mut focused = None;
    let mut hovered = None;
    for (i, (id, name, _, p)) in ctl::THEMES.iter().enumerate() {
        let r = Rect::from_min_size(
            row.min + vec2((i % cols) as f32 * width, (i / cols) as f32 * 90.),
            vec2(width, 88.),
        );
        let resp = ui
            .interact(r, ui.id().with(("palette", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let selected = current == i;
        resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, *name));
        let over = resp.hovered() || resp.has_focus();
        if resp.has_focus() {
            focused = Some(i);
        }
        if resp.hovered() {
            hovered = Some(i);
        }
        if resp.clicked() {
            pick = Some(i);
        }
        let t = ctl::motion(ui.ctx(), resp.id.with("over"), over, 0.16);
        let c = r.center_top() + vec2(0., 32.);
        let radius = 21. + if ctl::reduced(ui.ctx()) { 0. } else { t * 1.5 };
        let brush = ui.painter();
        // Two tones of the canvas meet the accent along a curved horizon.
        brush.circle_filled(c, radius, p.cinema);
        let mut mesh = Mesh::default();
        for j in 0..=48 {
            let a = (j as f32 / 48. - 0.5) * std::f32::consts::PI;
            let x = a.sin() * radius;
            let h = a.cos().max(0.) * radius;
            let wave = (0.12 - 0.42 * (a * 2.35).sin()) * h;
            for (y, color) in [
                (-h, p.screen),
                (wave, p.cinema),
                (wave, p.primary),
                (h, p.focus),
            ] {
                mesh.colored_vertex(c + vec2(x, y), color);
            }
            if j > 0 {
                for base in [0, 2] {
                    let k = (j - 1) * 4 + base;
                    mesh.add_triangle(k, k + 1, k + 4);
                    mesh.add_triangle(k + 1, k + 4, k + 5);
                }
            }
        }
        brush.add(Shape::mesh(mesh));
        brush.circle_stroke(c, radius, Stroke::new(1_f32, Color32::from_white_alpha(42)));
        if selected || over {
            brush.circle_stroke(
                c,
                radius + 4.,
                Stroke::new(
                    2_f32,
                    if selected {
                        p.primary
                    } else {
                        ctl::text_color().gamma_multiply(0.65)
                    },
                ),
            );
        }
        if selected {
            let badge = c + vec2(17., 15.);
            brush.circle_filled(badge, 10., ctl::palette().menu);
            brush.circle_filled(badge, 8.5, p.primary);
            ctl::icon(
                brush,
                Rect::from_center_size(badge, Vec2::splat(13.)),
                Icon::Check,
                p.on_primary,
            );
        }
        brush.text(
            r.center_bottom() - vec2(0., 15.),
            Align2::CENTER_CENTER,
            *name,
            ctl::semibold(14.),
            if selected {
                ctl::text_color()
            } else {
                ctl::muted().lerp_to_gamma(ctl::text_color(), t)
            },
        );
    }
    (hovered.or(focused).unwrap_or(current), pick)
}

impl Megalodon {
    fn apply_theme(&mut self, ctx: &Context, id: &str) {
        let old = std::mem::replace(&mut self.preferences.theme, id.to_owned());
        if let Err(e) = self.save_preferences() {
            self.preferences.theme = old;
            self.error = Some(e);
        }
        ctx.request_repaint();
    }

    pub(super) fn appearance(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let h = (width * 0.405).clamp(182., 276.);
        let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let current = ctl::theme_index(&self.preferences.theme);
        ui.add_space(6.);
        let (hover, pick) = swatches(ui, current);
        let preview = pick.unwrap_or(hover);
        let (_, name, description, _) = ctl::THEMES[preview];
        let key = ui.id().with("appearance-preview");
        let previous = ui
            .data(|d| d.get_temp::<ctl::Palette>(key))
            .unwrap_or(ctl::THEMES[current].3);
        let p = ctl::transition(ui.ctx(), key.with("blend"), preview, previous);
        ui.data_mut(|d| d.insert_temp(key, p));

        let art = self.preview_artwork(ui.ctx());
        let brush = ui.painter();
        let r = r.round_to_pixels(brush.pixels_per_point());
        brush.rect_filled(r, 0, p.cinema);
        if let Some((tex, wide)) = art {
            let canvas = if wide {
                r
            } else {
                Rect::from_min_size(r.right_top() - vec2(h * 0.68, 0.), vec2(h * 0.68, h))
            };
            ui::paint_cover(
                brush,
                &tex,
                canvas,
                0,
                self.image_alpha(ui.ctx(), &tex),
                vec2(0.5, 0.30),
            );
        }
        ui::stage_light(brush, r, p.cinema);
        ui::mask_corners(brush, r, 14, ctl::palette().menu);
        let left = r.left() + 26.;
        let symbol = Rect::from_min_size(pos2(left - 2., r.top() + 21.), Vec2::splat(40.));
        brush.image(
            self.brand.id(),
            symbol,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            p.text,
        );
        brush.text(
            pos2(left, r.bottom() - 54.),
            Align2::LEFT_BOTTOM,
            name,
            ctl::bold((width * 0.067).clamp(31., 44.)),
            p.primary,
        );
        brush.text(
            pos2(left, r.bottom() - 25.),
            Align2::LEFT_BOTTOM,
            description,
            ctl::semibold(15.),
            p.text,
        );
        if let Some(i) = pick.filter(|i| *i != current) {
            self.apply_theme(ui.ctx(), ctl::THEMES[i].0);
        }
    }

    fn finish_onboarding(&mut self) {
        self.onboarding = None;
        self.preferences.onboarded = true;
        let _ = self.save_preferences();
        self.page = Page::Home;
    }

    pub(super) fn onboarding_ui(&mut self, ctx: &Context) {
        let Some(step) = self.onboarding else {
            return;
        };
        // A connection added from the last step completes the welcome.
        if step == STEPS - 1 && self.sources.active.is_some() && !self.source_editor.open {
            self.finish_onboarding();
            return;
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(ctl::cinema()))
            .show(ctx, |ui| {
                let viewport = ui.max_rect();
                let width = (viewport.width() - 64.0).min(680.0);
                let column = Rect::from_min_size(
                    pos2(
                        viewport.center().x - width / 2.0,
                        viewport.top() + (viewport.height() * 0.12).clamp(40.0, 120.0),
                    ),
                    vec2(width, viewport.height()),
                );
                ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                    // Progress: four short segments.
                    let (bar, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
                    let segment = (width - 3.0 * 8.0) / STEPS as f32;
                    for i in 0..STEPS {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                bar.min + vec2(i as f32 * (segment + 8.0), 0.0),
                                vec2(segment, 4.0),
                            ),
                            2,
                            if i <= step {
                                ctl::text_color()
                            } else {
                                Color32::from_white_alpha(28)
                            },
                        );
                    }
                    ui.add_space(40.0);
                    match step {
                        0 => self.welcome_step(ui),
                        1 => self.profile_step(ui),
                        2 => self.theme_step(ui),
                        _ => self.library_step(ui),
                    }
                });
            });
    }

    fn step_actions(&mut self, ui: &mut Ui, back: bool, next: &str, enabled: bool) -> bool {
        ui.add_space(32.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        if back {
            let r = Rect::from_min_size(row.min, vec2(120.0, 48.0));
            if ctl::button(ui, r, "Atrás", Some(Icon::Back), ButtonStyle::Quiet).clicked() {
                self.onboarding = self.onboarding.map(|s| s.saturating_sub(1));
            }
        }
        let width = (next.chars().count() as f32 * 8.5 + 56.0).max(160.0);
        let r = Rect::from_min_size(pos2(row.right() - width, row.top()), vec2(width, 48.0));
        let mut cell = ui.new_child(
            UiBuilder::new()
                .id_salt(("onboarding-next", next))
                .max_rect(r),
        );
        if !enabled {
            cell.disable();
        }
        ctl::button(&mut cell, r, next, None, ButtonStyle::Primary).clicked()
    }

    fn welcome_step(&mut self, ui: &mut Ui) {
        let (mark, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        ui.put(
            Rect::from_min_size(mark.min, Vec2::splat(96.0)),
            Image::new(&self.brand).fit_to_exact_size(Vec2::splat(96.0)),
        );
        ui.add_space(28.0);
        ui.label(RichText::new("Te damos la bienvenida a Megalodon").size(34.0));
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "Tus películas y series, con carteles, fondos y logotipos que se completan solos, perfiles para cada persona y Seguir viendo donde lo dejaste.",
            )
            .size(17.0)
            .color(ctl::muted()),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new("Tres pasos y listo. Todo se puede cambiar después en Ajustes.")
                .size(14.0)
                .color(ctl::muted()),
        );
        if self.step_actions(ui, false, "Empezar", true) {
            let name = self.current_user().name;
            self.onboarding_name = if name == "Mi perfil" {
                String::new()
            } else {
                name
            };
            self.onboarding = Some(1);
        }
    }

    fn profile_step(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("¿Quién va a ver?").size(30.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new("Tu nombre para el perfil. Su color se asigna solo; podrás poner tu foto cuando conectes tu biblioteca.")
                .size(15.0)
                .color(ctl::muted()),
        );
        ui.add_space(28.0);
        let user = self.current_user();
        let auto = self.auto_avatar(&user.id);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        let name = if self.onboarding_name.trim().is_empty() {
            "?".to_owned()
        } else {
            self.onboarding_name.clone()
        };
        paint_avatar(
            ui,
            Some(&auto),
            None,
            &name,
            Rect::from_min_size(row.min, Vec2::splat(96.0)),
            1.0,
        );
        let field = Rect::from_min_size(
            row.min + vec2(120.0, 26.0),
            vec2((row.width() - 120.0).max(160.0), 48.0),
        );
        let response = ui.put(
            field,
            TextEdit::singleline(&mut self.onboarding_name)
                .hint_text("Tu nombre")
                .font(FontId::proportional(20.0))
                .margin(vec2(14.0, 12.0)),
        );
        if self.onboarding_name.is_empty() && !response.has_focus() {
            response.request_focus();
        }
        let ready = !self.onboarding_name.trim().is_empty();
        let enter = ready && ui.input(|i| i.key_pressed(Key::Enter));
        if self.step_actions(ui, true, "Continuar", ready) || enter {
            let name: String = self.onboarding_name.trim().chars().take(40).collect();
            let profile = self.preferences.local_profile.clone();
            self.preferences.local_profiles.insert(profile, name);
            let _ = self.save_preferences();
            self.load_local_portrait(ui.ctx());
            self.onboarding = Some(2);
        }
    }

    fn theme_step(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Elige cómo quieres verlo").size(30.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new("Elige un tema para tu perfil. Podrás cambiarlo en Ajustes.")
                .size(15.)
                .color(ctl::muted()),
        );
        ui.add_space(18.);
        let current = ctl::theme_index(&self.preferences.theme);
        if let Some(i) = swatches(ui, current).1 {
            self.apply_theme(ui.ctx(), ctl::THEMES[i].0);
        }
        if self.step_actions(ui, true, "Continuar", true) {
            self.onboarding = Some(3);
        }
    }

    fn library_step(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Conecta tu biblioteca").size(30.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Megalodon lee tus vídeos donde ya estén. No mueve ni modifica tus archivos.",
            )
            .size(15.0)
            .color(ctl::muted()),
        );
        ui.add_space(24.0);
        let options = [
            (
                0,
                Icon::Folder,
                "Carpeta de este equipo",
                "Un disco o carpeta con tus películas y series",
            ),
            (
                1,
                Icon::Cloud,
                "Google Drive",
                "Inicia sesión en el navegador; acceso de solo lectura",
            ),
            (
                3,
                Icon::Cloud,
                "NAS o WebDAV",
                "Nextcloud, Synology u otro servidor de archivos",
            ),
            (
                2,
                Icon::Server,
                "Servidor Jellyfin",
                "Si ya tienes uno, usa su biblioteca",
            ),
        ];
        for (kind, icon, title, detail) in options {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
            let tile = row.shrink2(vec2(0.0, 4.0));
            let response = ui
                .interact(tile, Id::new(("onboarding-source", kind)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
            let hover = ctl::motion(
                ui.ctx(),
                response.id.with("hover"),
                response.hovered() || response.has_focus(),
                0.14,
            );
            ui.painter().rect_filled(
                tile,
                12,
                Color32::from_white_alpha((10.0 + 10.0 * hover) as u8),
            );
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(tile.left_center() + vec2(30.0, 0.0), Vec2::splat(24.0)),
                icon,
                ctl::focus(),
            );
            ui.painter().text(
                tile.left_top() + vec2(62.0, 13.0),
                Align2::LEFT_TOP,
                title,
                FontId::proportional(16.0),
                ctl::text_color(),
            );
            ui.painter().text(
                tile.left_top() + vec2(62.0, 37.0),
                Align2::LEFT_TOP,
                detail,
                FontId::proportional(13.0),
                ctl::muted(),
            );
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(tile.right_center() - vec2(26.0, 0.0), Vec2::splat(18.0)),
                Icon::Forward,
                ctl::muted(),
            );
            if response.has_focus() {
                ui.painter().rect_stroke(
                    tile,
                    12,
                    Stroke::new(2.0_f32, ctl::focus()),
                    StrokeKind::Inside,
                );
            }
            if response.clicked() {
                self.open_source_editor();
                self.source_editor.kind = kind;
            }
        }
        ui.add_space(12.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        if ctl::button(
            ui,
            Rect::from_min_size(row.min, vec2(120.0, 48.0)),
            "Atrás",
            Some(Icon::Back),
            ButtonStyle::Quiet,
        )
        .clicked()
        {
            self.onboarding = Some(2);
        }
        if ctl::button(
            ui,
            Rect::from_min_size(row.right_top() - vec2(180.0, 0.0), vec2(180.0, 48.0)),
            "Lo haré después",
            None,
            ButtonStyle::Quiet,
        )
        .clicked()
        {
            self.finish_onboarding();
        }
    }
}
