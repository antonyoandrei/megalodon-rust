use super::*;
use controls::{self as ctl, ButtonStyle, muted, text_color};
use updates::Mode;

impl Megalodon {
    fn update_repository(&self) -> &str {
        match self.preferences.update_repository.trim() {
            "" => updates::CHANNEL,
            saved => saved,
        }
    }

    fn update_mode(&self) -> Mode {
        Mode::from_preferences(
            self.preferences.automatic_updates,
            self.preferences.install_updates_on_exit && self.can_automate(),
        )
    }

    fn can_automate(&self) -> bool {
        self.updates.installed
            && !updates::CHANNEL.is_empty()
            && self
                .update_repository()
                .eq_ignore_ascii_case(updates::CHANNEL)
    }

    fn watching(&self) -> bool {
        self.playback.is_some()
            || self.preparing
            || self.casting.connecting
            || self.casting.remote.is_some()
            || self.casting.handoff.is_some()
    }

    pub(super) fn previous_update_error() -> Option<String> {
        let failure = data::data_dir().join("update-failed.json");
        let bytes = std::fs::read(&failure).ok()?;
        let _ = std::fs::remove_file(failure);
        let reason = serde_json::from_slice::<String>(&bytes).ok()?;
        Some(format!("No se completó la actualización. {reason}"))
    }

    pub(super) fn poll_updates(&mut self, ctx: &Context) {
        let mode = self.update_mode();
        let watching = self.watching();
        if self.updates.due(mode, watching) && !self.update_repository().is_empty() {
            self.check_updates(ctx);
        }
        if mode != Mode::Manual
            && !watching
            && self.updates.ready.is_none()
            && let Some(checked) = self.updates.last_check
            && let Some(remaining) = updates::INTERVAL.checked_sub(checked.elapsed())
        {
            ctx.request_repaint_after(remaining);
        }
        if !watching
            && self.updates.should_automate(mode, updates::CHANNEL)
            && self.updates.error.is_none()
            && !self.updates.checking
            && !self.updates.downloading
            && self.updates.ready.is_none()
        {
            self.download_update(ctx);
        }
    }

    fn check_updates(&mut self, ctx: &Context) {
        let repo = self.update_repository().to_owned();
        if repo.is_empty() || self.updates.checking || self.updates.downloading {
            return;
        }
        self.updates.last_check = Some(Instant::now());
        self.updates.checking = true;
        self.updates.error = None;
        self.updates.request = self.updates.request.wrapping_add(1);
        let request = self.updates.request;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        // Network timeouts must never hold up closing the player.
        std::thread::spawn(move || {
            let result = updates::check(&repo);
            let _ = tx.send(Message::UpdateChecked(request, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn finish_update_check(&mut self, result: Result<Option<updates::Release>, String>) {
        self.updates.checking = false;
        self.updates.checked = true;
        match result {
            Ok(release) => {
                if self.updates.release.as_ref().map(|r| &r.tag) != release.as_ref().map(|r| &r.tag)
                {
                    self.updates.dismissed = false;
                    self.updates.ready = None;
                }
                self.updates.release = release;
            }
            Err(e) => self.updates.error = Some(e),
        }
    }

    fn download_update(&mut self, ctx: &Context) {
        let Some(release) = self.updates.release.clone() else {
            return;
        };
        if self.updates.downloading || self.updates.checking {
            return;
        }
        self.updates.downloading = true;
        self.updates.progress = (0, 0);
        self.updates.error = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let request = self.updates.request;
        let cancel = self.updates.cancel.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let result = updates::download(
                &release,
                &data::data_dir().join("updates"),
                &cancel,
                |done, total| {
                    if last.elapsed() >= Duration::from_millis(200) || done == total {
                        let _ = tx.send(Message::UpdateProgress(request, done, total));
                        ctx.request_repaint();
                        last = Instant::now();
                    }
                },
            );
            let _ = tx.send(Message::UpdateDownloaded(request, result));
            ctx.request_repaint();
        });
    }

    fn launch_update(&mut self, restart: bool) -> Result<(), String> {
        if self.updates.installing {
            return Ok(());
        }
        let package = self
            .updates
            .ready
            .as_ref()
            .ok_or("Descarga la actualización primero.")?;
        self.metadata.settings.preserve_provider_access()?;
        #[cfg(target_os = "linux")]
        {
            let release = self
                .updates
                .release
                .as_ref()
                .ok_or("Falta la versión de destino.")?;
            if !self.can_automate()
                || !release.automatic(updates::CHANNEL)
                || release.digest.as_ref() != Some(&package.hash)
            {
                return Err("Descarga esta versión desde su página de publicación.".into());
            }
            self.install_tx
                .send(updates::linux::Install {
                    release: release.clone(),
                    package: package.clone(),
                    restart,
                })
                .map_err(|_| "No se pudo preparar la instalación.")?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _verified = package.verified_file()?;
            let mut command = std::process::Command::new(&package.path);
            // The Windows shortcut starts us in Programs/Megalodon. Passing that
            // directory to the updater would keep it locked even after we exit.
            if let Some(folder) = package.path.parent() {
                command.current_dir(folder);
            }
            command.args(["--update", "--wait-pid", &std::process::id().to_string()]);
            if !restart {
                command.arg("--no-restart");
            }
            command
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|_| "No se pudo abrir el instalador. Vuelve a intentarlo.")?;
        }
        self.updates.installing = true;
        Ok(())
    }

    pub(super) fn install_on_exit(&mut self) {
        if self
            .updates
            .can_install_on_exit(self.update_mode(), updates::CHANNEL)
            && let Err(error) = self.launch_update(false)
        {
            let _ = data::save_json("update-failed.json", &error);
        }
    }

    fn set_update_mode(&mut self, mode: Mode) {
        let old = (
            self.preferences.automatic_updates,
            self.preferences.install_updates_on_exit,
        );
        self.preferences.automatic_updates = mode != Mode::Manual;
        self.preferences.install_updates_on_exit = mode == Mode::OnExit;
        if let Err(e) = self.save_preferences() {
            (
                self.preferences.automatic_updates,
                self.preferences.install_updates_on_exit,
            ) = old;
            self.updates.error = Some(e);
            return;
        }
        self.updates.reset();
    }

    pub(super) fn update_summary(&self) -> String {
        if self.updates.ready.is_some() {
            if self
                .updates
                .can_install_on_exit(self.update_mode(), updates::CHANNEL)
            {
                return "Se instalará al cerrar Megalodon".into();
            }
            return "Lista para instalar".into();
        }
        if self.updates.downloading {
            return "Descargando actualización…".into();
        }
        if self.updates.release.is_some() {
            return "Nueva versión disponible".into();
        }
        format!(
            "{} · Versión {}",
            self.update_mode().label(),
            env!("CARGO_PKG_VERSION")
        )
    }

    fn update_repo_editor(&mut self, ui: &mut Ui) {
        let expanded = self.updates.repo_input.is_some();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        if ctl::button(
            ui,
            r,
            "Origen de las versiones",
            Some(if expanded {
                ctl::Icon::Up
            } else {
                ctl::Icon::Down
            }),
            ButtonStyle::Quiet,
        )
        .clicked()
        {
            self.updates.repo_input = (!expanded).then(|| self.update_repository().to_owned());
        }
        let Some(input) = &mut self.updates.repo_input else {
            return;
        };
        ui.label(
            RichText::new("Los repositorios alternativos requieren instalación manual.")
                .size(14.)
                .color(muted()),
        );
        ui.add_sized(
            vec2(ui.available_width(), 44.),
            TextEdit::singleline(input)
                .hint_text("usuario/repositorio")
                .margin(vec2(12., 12.)),
        );
        let mut save = false;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(116., 44.), Sense::hover());
            save = ctl::button(ui, r, "Guardar", None, ButtonStyle::Soft).clicked();
            if !updates::CHANNEL.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(180., 44.), Sense::hover());
                if ctl::button(ui, r, "Restablecer origen", None, ButtonStyle::Quiet).clicked() {
                    *input = updates::CHANNEL.to_owned();
                    save = true;
                }
            }
        });
        if !save {
            return;
        }
        let repo = match updates::repository(input) {
            Ok(repo) if repo.eq_ignore_ascii_case(updates::CHANNEL) => String::new(),
            Ok(repo) => repo,
            Err(e) => {
                self.updates.error = Some(e);
                return;
            }
        };
        let old = std::mem::replace(&mut self.preferences.update_repository, repo);
        let old_auto = self.preferences.install_updates_on_exit;
        if !self.can_automate() {
            self.preferences.install_updates_on_exit = false;
        }
        if let Err(e) = self.save_preferences() {
            self.preferences.update_repository = old;
            self.preferences.install_updates_on_exit = old_auto;
            self.updates.error = Some(e);
            return;
        }
        self.updates.reset();
        if self.update_mode() != Mode::Manual {
            self.check_updates(ui.ctx());
        }
    }
    pub(super) fn updates_settings(&mut self, ui: &mut Ui) {
        let version = env!("CARGO_PKG_VERSION");
        let build = updates::BUILD.and_then(|s| s.get(..7)).unwrap_or("local");
        let mode = self.update_mode();
        let state = if self.update_repository().is_empty() {
            "Sin origen configurado"
        } else if self.updates.checking {
            "Buscando actualizaciones…"
        } else if self.updates.ready.is_some() {
            if self.updates.can_install_on_exit(mode, updates::CHANNEL) {
                "Se instalará al cerrar la app"
            } else {
                "Lista para instalar"
            }
        } else if self.updates.release.is_some() {
            "Actualización disponible"
        } else if self.updates.checked && self.updates.error.is_none() {
            "Estás al día"
        } else {
            "Versión instalada"
        };

        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
        let mark = Rect::from_center_size(top.left_center() + vec2(23., 0.), Vec2::splat(40.));
        ui.painter().image(
            self.brand.id(),
            mark,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            text_color(),
        );
        ui::text(
            ui.painter(),
            top.left_top() + vec2(60., 7.),
            state,
            17.,
            text_color(),
        );
        ui::text(
            ui.painter(),
            top.left_top() + vec2(60., 32.),
            format!("Megalodon {version} · {build}"),
            14.,
            muted(),
        );
        if self.updates.release.is_none() && !self.update_repository().is_empty() {
            let r = Rect::from_min_size(top.right_center() - vec2(142., 22.), vec2(142., 44.));
            if self.updates.checking {
                ctl::loading(ui, r.center(), 10.);
            } else if ctl::button(ui, r, "Buscar ahora", None, ButtonStyle::Soft).clicked() {
                self.check_updates(ui.ctx());
            }
        }
        if let Some(release) = &self.updates.release {
            ui.label(
                RichText::new(format!("{} · {}", release.name, release.version))
                    .size(14.)
                    .color(muted()),
            );
            self.update_action(ui);
        }
        if let Some(error) = &self.updates.error {
            ui.label(RichText::new(error).color(ctl::focus()).size(14.));
        }
        ui.add_space(10.);
        ui.separator();
        ui.add_space(6.);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            for (choice, detail) in [
                (Mode::Manual, "Buscar solo cuando pulses «Buscar ahora»."),
                (Mode::Notify, "Te avisaremos cuando haya una versión nueva."),
                (
                    Mode::OnExit,
                    "Descargar en segundo plano e instalar cuando salgas.",
                ),
            ] {
                if choice == Mode::OnExit && !self.can_automate() {
                    continue;
                }
                if ctl::menu_row(ui, choice.label(), detail, mode == choice).clicked()
                    && mode != choice
                {
                    self.set_update_mode(choice);
                }
            }
        });
        #[cfg(target_os = "linux")]
        if !self.updates.installed {
            ui.label(RichText::new("Para instalar desde la app, usa el paquete .deb o el portátil en una carpeta con permisos de escritura.").size(13.).color(muted()));
        } else if updates::Package::current() == updates::Package::Debian {
            ui.label(
                RichText::new("Linux te pedirá autorización para instalar el paquete .deb.")
                    .size(13.)
                    .color(muted()),
            );
        } else {
            ui.label(
                RichText::new("La edición portátil actualiza el ejecutable en esta carpeta.")
                    .size(13.)
                    .color(muted()),
            );
        }
        #[cfg(windows)]
        if !self.updates.installed {
            ui.label(
                RichText::new(
                    "La instalación automática está disponible en la app instalada en Windows.",
                )
                .size(13.)
                .color(muted()),
            );
        }
        ui.add_space(8.);
        self.update_repo_editor(ui);
    }

    fn update_action(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "linux")]
        if let Some(release) = &self.updates.release
            && (!self.can_automate() || !release.automatic(updates::CHANNEL))
        {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            if ctl::button(
                ui,
                r,
                "Ver publicación en GitHub",
                None,
                ButtonStyle::Primary,
            )
            .clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(format!(
                    "https://github.com/{}/releases/tag/{}",
                    release.repository, release.tag
                )));
            }
            return;
        }
        if self.updates.downloading {
            let (done, total) = self.updates.progress;
            let progress = done.saturating_mul(100).checked_div(total);
            ui.label(
                RichText::new(
                    progress
                        .map_or_else(|| "Descargando…".into(), |p| format!("Descargando · {p} %")),
                )
                .size(14.),
            );
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.), Sense::hover());
            ui.painter()
                .rect_filled(r, 2, Color32::from_white_alpha(30));
            if total > 0 {
                let w = r.width() * (done as f32 / total as f32).clamp(0., 1.);
                ui.painter().rect_filled(
                    Rect::from_min_size(r.min, vec2(w, 4.)),
                    2,
                    ctl::palette().primary,
                );
            }
            return;
        }
        let ready = self.updates.ready.is_some();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        if ctl::button(
            ui,
            r,
            if ready {
                "Reiniciar y actualizar"
            } else {
                "Descargar actualización"
            },
            None,
            ButtonStyle::Primary,
        )
        .clicked()
        {
            if !ready {
                self.download_update(ui.ctx());
            } else if !self.watching() {
                match self.launch_update(true) {
                    Ok(()) => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                    Err(e) => {
                        self.updates.ready = None;
                        self.updates.error = Some(e);
                    }
                }
            }
        }
    }

    pub(super) fn update_notice(&mut self, ctx: &Context) {
        if self.update_mode() == Mode::Manual
            || self.watching()
            || self.updates.release.is_none()
            || self.onboarding.is_some()
        {
            return;
        }
        let automatic = self
            .updates
            .should_automate(self.update_mode(), updates::CHANNEL);
        let visible = self.page != Page::Settings
            && !self.updates.dismissed
            && self.addons.target.is_none()
            && self.settings_dialog.is_none()
            && self.metadata.picker.is_none()
            && !self.casting.open
            && (!automatic || self.updates.error.is_some());
        let opacity = ctl::motion(ctx, Id::new("update-notice-opacity"), visible, 0.18);
        if opacity <= 0.001 {
            return;
        }
        Area::new(Id::new("update-notice"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-24., -24. + 6. * (1. - opacity)))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                if !visible {
                    ui.disable();
                }
                ctl::menu_frame().inner_margin(20).show(ui, |ui| {
                    ui.set_width(320.0_f32.min(ctx.content_rect().width() - 88.));
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                    ui.painter().text(
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        if self.updates.ready.is_some() {
                            "Actualización lista"
                        } else {
                            "Nueva actualización"
                        },
                        FontId::proportional(18.),
                        text_color(),
                    );
                    if ctl::icon_button(
                        ui,
                        Rect::from_min_size(r.right_top() - vec2(38., 0.), Vec2::splat(38.)),
                        ctl::Icon::Close,
                        "Más tarde",
                        false,
                    )
                    .clicked()
                    {
                        self.updates.dismissed = true;
                    }
                    if let Some(release) = &self.updates.release {
                        ui.label(
                            RichText::new(format!("{} · {}", release.name, release.version))
                                .color(muted())
                                .size(14.),
                        );
                    }
                    ui.add_space(6.);
                    self.update_action(ui);
                    if let Some(error) = &self.updates.error {
                        ui.label(RichText::new(error).color(ctl::focus()).size(13.));
                    }
                });
            });
    }
}
