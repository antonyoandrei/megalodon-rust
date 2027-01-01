use super::controls::{self as ctl, ButtonStyle, Icon, cinema, focus, muted, screen, text_color};
use super::*;
use egui::emath::GuiRounding;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) enum SceneKey {
    Library(Page, String),
    Avatars,
    ProfileCreate,
    Onboarding(usize),
    Preparing,
    Player,
    Remote,
}

/// Settings open over the page instead of growing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialog {
    Addons,
    Appearance,
    Experience,
    Metadata,
    Updates,
    Advanced,
}

fn scene_opacities(elapsed: f32, reduced: bool) -> (f32, f32) {
    if reduced {
        return (0.0, 1.0);
    }
    // Let the old words leave before the new ones arrive; simultaneous fades
    // superimpose two unrelated headings and two sets of profile portraits.
    let outgoing = (1.0 - (elapsed / 0.09).clamp(0.0, 1.0)).powi(2);
    let incoming = 1.0 - (1.0 - ((elapsed - 0.06) / 0.18).clamp(0.0, 1.0)).powi(3);
    (outgoing, incoming)
}

fn page_gutter(width: f32) -> f32 {
    (width * 0.047).clamp(28., 100.).round()
}

fn resume_height(width: f32) -> f32 {
    (width * 0.525).clamp(150., 218.)
}

/// A new hover can choose any cached scene except the one just shown.
fn preview_pick(ready: &[usize], previous: Option<usize>, seed: usize) -> Option<usize> {
    let count = ready.iter().filter(|&&slot| Some(slot) != previous).count();
    if count == 0 {
        return ready.first().copied();
    }
    ready
        .iter()
        .copied()
        .filter(|&slot| Some(slot) != previous)
        .nth(seed % count)
}
fn rail_columns(usable: f32, poster: bool) -> f32 {
    let scale = smooth((usable - 1250.) / 950.);
    let target = if poster {
        180. + scale * 20.
    } else {
        362. + scale * 28.
    };
    ((usable + 20.) / target)
        .round()
        .max(if poster { 3.0 } else { 2.0 })
}
/// Reserve space for the first shelf even when the window spans a large display.
fn hero_height(viewport: f32, width: f32) -> f32 {
    (viewport * 0.59).clamp(
        if width < 860.0 { 462.0 } else { 404.0 },
        (width / 3.15).clamp(565.0, 735.0),
    )
}

/// Shared anchors keep the titles, controls and placeholders on the same baseline.
struct HeroLayout {
    wide: f32,
    stacked: bool,
    controls_offset: f32,
    copy_top: f32,
}

impl HeroLayout {
    fn new(width: f32, height: f32) -> Self {
        let wide = smooth((width - 1300.) / 800.) * smooth((height - 465.) / 145.);
        let stacked = width < 860.;
        let controls_offset = if stacked { 56. } else { wide * 32. };
        let copy_top = height - 326. - controls_offset - wide * 30.;
        Self {
            wide,
            stacked,
            controls_offset,
            copy_top,
        }
    }
}
/// Panoramic art (backdrops, thumbs and provider banners) fills the hero.
/// Anything narrower is shown intact as a poster, never stretched.
fn panoramic(size: Vec2) -> bool {
    size.x >= 960.0 && (1.3..=5.2).contains(&(size.x / size.y))
}
/// Whether an item can lead the hero with a full-bleed image.
fn has_wide_art(item: &Item) -> bool {
    !item.backdrop_image_tags.is_empty() || item.image_tags.contains_key("Thumb")
}
/// Newest titles with panoramic art lead. Poster-only titles are used only when
/// the library has no panoramic art at all, so one composition holds per rotation.
fn featured_items(latest: &[&Item]) -> Vec<Item> {
    let wide: Vec<_> = latest
        .iter()
        .filter(|i| has_wide_art(i))
        .take(4)
        .copied()
        .cloned()
        .collect();
    if !wide.is_empty() {
        return wide;
    }
    latest
        .iter()
        .filter(|i| i.image_tags.contains_key("Primary"))
        .take(4)
        .copied()
        .cloned()
        .collect()
}
/// A Weak reference is invalidated even by an in-place Arc::make_mut, so
/// profile switches, new artwork and favourite edits invalidate the same cache.
#[derive(Default)]
pub(super) struct LibraryIndex {
    source: std::sync::Weak<Catalog>,
    featured: Arc<[Item]>,
    movies: Arc<[Item]>,
    series: Arc<[Item]>,
    by_id: HashMap<String, usize>,
    genres: Vec<String>,
    search_keys: Vec<String>,
    filter: Option<(Page, String, String, usize)>,
    matches: Arc<[usize]>,
}

impl LibraryIndex {
    fn sync(&mut self, catalog: &Arc<Catalog>) {
        let source = Arc::downgrade(catalog);
        if self.source.ptr_eq(&source) {
            return;
        }
        let mut latest: Vec<_> = catalog.items.iter().collect();
        latest.sort_by(|a, b| {
            b.date_created
                .cmp(&a.date_created)
                .then_with(|| a.name.cmp(&b.name))
        });
        let rail = |kind: &str| {
            catalog
                .items
                .iter()
                .filter(|i| i.kind == kind)
                .take(50)
                .cloned()
                .collect::<Arc<[Item]>>()
        };
        *self = Self {
            source,
            featured: featured_items(&latest).into(),
            movies: rail("Movie"),
            series: rail("Series"),
            by_id: catalog
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| (item.id.clone(), index))
                .collect(),
            genres: catalog.genres().into_keys().collect(),
            ..Default::default()
        };
    }

    /// Only the background belongs to the series. Playback and the hover
    /// preview must always use the exact episode from the user's history.
    fn resume_cover<'a>(&mut self, catalog: &'a Arc<Catalog>, item: &'a Item) -> &'a Item {
        self.sync(catalog);
        let id = if item.kind == "Episode" {
            let Some(series) = item.series_id.as_deref().filter(|id| !id.is_empty()) else {
                return item;
            };
            series
        } else {
            &item.id
        };
        self.by_id
            .get(id)
            .and_then(|&i| catalog.items.get(i))
            .filter(|entry| {
                if item.kind == "Episode" {
                    entry.kind == "Series"
                } else {
                    entry.kind == item.kind
                }
            })
            .unwrap_or(item)
    }

    fn results(
        &mut self,
        catalog: &Arc<Catalog>,
        page: Page,
        query: &str,
        genre: &str,
        sort: usize,
    ) -> Arc<[usize]> {
        self.sync(catalog);
        if self
            .filter
            .as_ref()
            .is_some_and(|(p, q, g, s)| *p == page && q == query && g == genre && *s == sort)
        {
            return self.matches.clone();
        }
        let search = jellyfin::search_key(query);
        let items = &catalog.items;
        if !search.is_empty() && self.search_keys.is_empty() {
            self.search_keys = items
                .iter()
                .map(|item| {
                    jellyfin::search_key(&format!(
                        "{} {} {}",
                        item.name,
                        item.year(),
                        item.display_genres().join(" ")
                    ))
                })
                .collect();
        }
        let mut indices: Vec<_> = (0..items.len())
            .filter(|&i| {
                let item = &items[i];
                let in_page = match page {
                    Page::Favorites => item.user_data.as_ref().is_some_and(|d| d.is_favorite),
                    Page::Movies => item.kind == "Movie",
                    Page::Series => item.kind == "Series",
                    _ => true,
                };
                in_page
                    && (genre.is_empty() || item.display_genres().contains(&genre))
                    && (search.is_empty() || self.search_keys[i].contains(&search))
            })
            .collect();
        indices.sort_by(|&i, &j| {
            let (a, b) = (&items[i], &items[j]);
            match sort {
                1 => b.date_created.cmp(&a.date_created),
                2 => b.production_year.cmp(&a.production_year),
                3 => b
                    .community_rating
                    .unwrap_or(0.0)
                    .total_cmp(&a.community_rating.unwrap_or(0.0)),
                _ => a.name.cmp(&b.name),
            }
        });
        self.filter = Some((page, query.to_owned(), genre.to_owned(), sort));
        self.matches = indices.into();
        self.matches.clone()
    }
}

/// A 12×18 average of portrait art. Linear sampling turns it into a soft colour
/// field behind the poster, in the title's own palette, without a blur shader.
pub(super) fn ambient_image(image: &ColorImage) -> Option<ColorImage> {
    let [w, h] = image.size;
    if w < 24 || (h as f32) < w as f32 * 1.15 {
        return None;
    }
    let (cols, rows) = (12, 18);
    let mut pixels = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let (x0, x1) = (
                col * w / cols,
                ((col + 1) * w / cols).max(col * w / cols + 1),
            );
            let (y0, y1) = (
                row * h / rows,
                ((row + 1) * h / rows).max(row * h / rows + 1),
            );
            let mut sum = [0u32; 3];
            let mut n = 0;
            for y in (y0..y1).step_by(((y1 - y0) / 8).max(1)) {
                for x in (x0..x1).step_by(((x1 - x0) / 8).max(1)) {
                    let p = image.pixels[y * w + x];
                    sum[0] += p.r() as u32;
                    sum[1] += p.g() as u32;
                    sum[2] += p.b() as u32;
                    n += 1;
                }
            }
            let n = n.max(1);
            pixels.push(Color32::from_rgb(
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
            ));
        }
    }
    Some(ColorImage::new([cols, rows], pixels))
}

/// Cards name the title; artwork already says what it is. Only episodes need
/// a second line, so a resumed chapter is identifiable.
fn featured_action(item: &Item, resume: &[Item]) -> (String, Option<String>) {
    if item.kind == "Series" {
        if let Some(ep) = resume
            .iter()
            .find(|e| e.series_id.as_deref() == Some(&item.id))
        {
            let code = match (ep.parent_index_number, ep.index_number) {
                (Some(0), Some(n)) => format!(" · Especial {n}"),
                (Some(s), Some(n)) => format!(" T{s} · E{n}"),
                _ => String::new(),
            };
            let verb = if history::resumable(ep) {
                "Continuar"
            } else {
                "Siguiente"
            };
            return (format!("▶ {verb}{code}"), Some(ep.id.clone()));
        }
        return ("Ver episodios".into(), None);
    }
    let label = if history::resumable(item) {
        "▶ Continuar"
    } else {
        "▶ Reproducir"
    };
    (label.into(), Some(item.id.clone()))
}

fn remaining(item: &Item) -> Option<String> {
    let pos = item.user_data.as_ref()?.playback_position_ticks;
    let total = item.run_time_ticks?;
    if pos == 0 || pos >= total {
        return None;
    }
    let minutes = (total - pos).div_ceil(600_000_000);
    Some(if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    })
}

fn card_copy(item: &Item) -> (&str, String) {
    if item.kind != "Episode" {
        return (&item.name, String::new());
    }
    let series = item.series_name.as_deref().filter(|s| !s.trim().is_empty());
    let mut context = Vec::new();
    if let Some(season) = item.parent_index_number {
        context.push(if season == 0 {
            "Especiales".into()
        } else {
            format!("T{season}")
        });
    }
    if let Some(episode) = item.index_number {
        context.push(format!("E{episode}"));
    }
    if series.is_some() {
        context.push(item.name.clone());
    }
    (series.unwrap_or(&item.name), context.join(" · "))
}

pub fn theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    let [base, symbols, semi, bold] = platform::FONTS;
    for (name, file, first) in [("UI", base, true), ("Symbols", symbols, false)] {
        if let Ok(bytes) = std::fs::read(file) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            if first {
                regular.insert(0, name.into());
            } else {
                regular.push(name.into());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Proportional, regular.clone());
    for (weight, file) in [("Semibold", semi), ("Bold", bold)] {
        let mut family = regular.clone();
        if weight == "Bold" && bold == semi && fonts.font_data.contains_key("Semibold") {
            family.insert(0, "Semibold".into());
        } else if let Ok(bytes) = std::fs::read(file) {
            fonts
                .font_data
                .insert(weight.into(), Arc::new(FontData::from_owned(bytes)));
            family.insert(0, weight.into());
        }
        fonts
            .families
            .insert(FontFamily::Name(weight.into()), family);
    }
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = Visuals::dark();
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(10);
    style.visuals.widgets.open.corner_radius = CornerRadius::same(10);
    style.visuals.text_edit_bg_color = Some(screen());
    style.visuals.window_corner_radius = CornerRadius::same(16);
    style.visuals.interact_cursor = Some(CursorIcon::PointingHand);
    style.spacing.item_spacing = vec2(12.0, 12.0);
    style.spacing.button_padding = vec2(18.0, 12.0);
    style.spacing.interact_size = vec2(44.0, 44.0);
    style.animation_time = 0.15;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Button, ctl::semibold(15.0));
    style
        .text_styles
        .insert(TextStyle::Heading, ctl::bold(30.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(13.0));
    ctx.set_style(style);
    theme_colors(ctx);
}

pub(super) fn theme_colors(ctx: &Context) {
    let c = ctl::palette();
    ctx.style_mut(|style| {
        let v = &mut style.visuals;
        v.panel_fill = c.cinema;
        v.window_fill = c.screen;
        v.extreme_bg_color = c.cinema;
        v.override_text_color = Some(c.text);
        v.selection.bg_fill = c.screen.lerp_to_gamma(c.focus, 0.28);
        v.selection.stroke.color = c.focus;
        v.widgets.inactive.bg_fill = c.screen;
        v.widgets.inactive.weak_bg_fill = c.screen;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_fill = c.screen.lerp_to_gamma(c.text, 0.1);
        v.widgets.active.bg_fill = c.screen.lerp_to_gamma(c.text, 0.17);
        v.text_edit_bg_color = Some(c.screen);
        v.hyperlink_color = c.focus;
        v.weak_text_color = Some(c.muted);
    });
}

pub(super) fn text(
    painter: &Painter,
    pos: Pos2,
    value: impl Into<String>,
    size: f32,
    color: Color32,
) {
    painter.text(
        pos,
        Align2::LEFT_TOP,
        value.into(),
        if size >= 22. {
            ctl::bold(size)
        } else if size >= 17. {
            ctl::semibold(size)
        } else {
            FontId::proportional(size)
        },
        color,
    );
}
pub(super) fn gradient(
    painter: &Painter,
    rect: Rect,
    start: Color32,
    end: Color32,
    vertical: bool,
) {
    let mut mesh = egui::Mesh::default();
    let colors = if vertical {
        [start, start, end, end]
    } else {
        [start, end, end, start]
    };
    for (pos, color) in [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
    .into_iter()
    .zip(colors)
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}
/// Eased veil in the background colour. Horizontal: opaque on the left.
/// Vertical: opaque at the bottom.
fn shade(painter: &Painter, rect: Rect, strength: f32, vertical: bool) {
    const STEPS: u32 = 24;
    let mut mesh = egui::Mesh::default();
    for step in 0..=STEPS {
        let t = step as f32 / STEPS as f32;
        let amount = strength * smooth(if vertical { t } else { 1.0 - t });
        let color = cinema().gamma_multiply(amount);
        let (a, b) = if vertical {
            let y = rect.top() + rect.height() * t;
            (pos2(rect.left(), y), pos2(rect.right(), y))
        } else {
            let x = rect.left() + rect.width() * t;
            (pos2(x, rect.top()), pos2(x, rect.bottom()))
        };
        mesh.colored_vertex(a, color);
        mesh.colored_vertex(b, color);
        if step > 0 {
            let i = step * 2;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}
fn image_cover(ui: &mut Ui, texture: &TextureHandle, rect: Rect, radius: u8, opacity: f32) {
    image_cover_at(ui, texture, rect, radius, opacity, vec2(0.5, 0.5));
}
/// Cover crop around a focal point (0..1 in each axis).
fn image_cover_at(
    ui: &mut Ui,
    texture: &TextureHandle,
    rect: Rect,
    radius: u8,
    opacity: f32,
    focus: Vec2,
) {
    paint_cover(ui.painter(), texture, rect, radius, opacity, focus);
}
pub(super) fn paint_cover(
    painter: &Painter,
    texture: &TextureHandle,
    rect: Rect,
    radius: u8,
    opacity: f32,
    focus: Vec2,
) {
    let source = texture.size_vec2();
    let scale = (rect.width() / source.x).max(rect.height() / source.y);
    let fraction = rect.size() / (source * scale);
    let uv = Rect::from_min_size(
        pos2((1.0 - fraction.x) * focus.x, (1.0 - fraction.y) * focus.y),
        fraction,
    );
    painter.add(
        egui::epaint::RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(opacity))
            .with_texture(texture.id(), uv),
    );
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Round the finished image once. Rounding the texture and its shadow along
/// separate paths can leave a one-pixel sliver of bright artwork between them.
pub(super) fn mask_corners(painter: &Painter, rect: Rect, radius: u8, outside: Color32) {
    let cover =
        f32::from(radius) * (std::f32::consts::SQRT_2 - 1.) + 2. / painter.pixels_per_point();
    painter.with_clip_rect(rect).rect_stroke(
        rect,
        radius,
        Stroke::new(cover, outside),
        StrokeKind::Outside,
    );
}

/// A single curved mask holds contrast behind the words and lets the centre
/// of the still breathe. Its bottom edge matches the next row exactly.
pub(super) fn stage_light(painter: &Painter, r: Rect, base: Color32) {
    let mut mesh = Mesh::default();
    const COLS: u32 = 32;
    const ROWS: u32 = 24;
    mesh.vertices.reserve(((COLS + 1) * (ROWS + 1)) as usize);
    mesh.indices.reserve((6 * COLS * ROWS) as usize);
    for row in 0..=ROWS {
        let v = row as f32 / ROWS as f32;
        let y = 0.5 - 0.5 * (v * std::f32::consts::PI).cos();
        let bottom = smooth((y - 0.57) / 0.43);
        let strength = 0.78 + 0.22 * smooth(y * 2.8);
        let tint = base.lerp_to_gamma(Color32::BLACK, 0.2 * (1. - bottom));
        for col in 0..=COLS {
            let x = col as f32 / COLS as f32;
            let pos = r.min + vec2(r.width() * x, r.height() * y);
            let side = 1. - smooth((x - 0.03) / (0.57 + 0.12 * y));
            let shade = (0.91 * side + 0.06) * strength;
            mesh.colored_vertex(pos, tint.gamma_multiply(shade + (1. - shade) * bottom));
            if row != 0 && col != 0 {
                let k = row * (COLS + 1) + col;
                mesh.add_triangle(k - COLS - 2, k - 1, k);
                mesh.add_triangle(k - COLS - 2, k - COLS - 1, k);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}
/// Leave faces and highlights clear above the captions.
fn resume_shade(painter: &Painter, rect: Rect) {
    const STEPS: u32 = 28;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve((2 * (STEPS + 1)) as usize);
    mesh.indices.reserve((6 * STEPS) as usize);
    let extent = (rect.height() - 12.).min(146.);
    for i in 0..=STEPS {
        let v = i as f32 / STEPS as f32;
        let distance = extent * (1. - v).powi(2);
        let y = rect.bottom() - distance;
        let opacity = smooth((extent - distance) / (extent - 24.));
        let color = Color32::from_black_alpha((opacity * 233.) as u8);
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
        if i > 0 {
            let k = 2 * i;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn resume_time(item: &Item) -> Option<String> {
    remaining(item).map(|time| {
        if time == "1 min" {
            "Queda 1 min".into()
        } else {
            format!("Quedan {time}")
        }
    })
}

fn resume_caption(ui: &Ui, r: Rect, item: &Item, title: &str, episode: &str) {
    let brush = ui.painter();
    resume_shade(brush, r);
    mask_corners(brush, r, 12, cinema());
    let pad = (r.width() * 0.045).clamp(14., 19.);
    let width = r.width() - 2. * pad;
    let x = r.left() + pad;
    let time = resume_time(item);
    let secondary = if episode.is_empty() {
        time.as_deref().unwrap_or("")
    } else {
        episode
    };
    let has_line = !secondary.is_empty();
    let title_bottom = r.bottom() - if has_line { 44. } else { 23. };
    let right = if !episode.is_empty()
        && let Some(label) = time.as_deref()
    {
        let bounds = brush.text(
            pos2(r.right() - pad, title_bottom - 2.),
            Align2::RIGHT_BOTTOM,
            label,
            FontId::proportional(13.),
            Color32::from_gray(232),
        );
        bounds.width() + 10.
    } else {
        0.
    };
    let name = paragraph(ui, title, width - right, 19.5, Color32::WHITE, 1);
    brush.galley(pos2(x, title_bottom - name.size().y), name, Color32::WHITE);
    if has_line {
        let ink = Color32::from_gray(230);
        let line = paragraph(ui, secondary, width, 14., ink, 1);
        brush.galley(pos2(x, r.bottom() - 23. - line.size().y), line, ink);
    }
    if time.is_some()
        && let (Some(data), Some(total)) = (&item.user_data, item.run_time_ticks)
    {
        let track = Rect::from_min_size(pos2(x, r.bottom() - 15.), vec2(width, 3.));
        let fraction = (data.playback_position_ticks as f32 / total as f32).clamp(0., 1.);
        brush.rect_filled(track, 2, Color32::from_white_alpha(70));
        brush.rect_filled(
            Rect::from_min_size(track.min, vec2((width * fraction).max(3.), 3.)),
            2,
            ctl::palette().primary,
        );
    }
}
fn backdrop(ui: &mut Ui, texture: &TextureHandle, rect: Rect, opacity: f32) {
    let mut canvas = ui.new_child(UiBuilder::new().max_rect(rect));
    canvas.set_clip_rect(ui.clip_rect().intersect(rect));
    // Faces and titles sit in the upper part of most backdrops: when the stage
    // is wider than the image, keep the top third rather than the middle.
    image_cover_at(&mut canvas, texture, rect, 0, opacity, vec2(0.5, 0.28));
}
fn title_logo(ui: &Ui, texture: &TextureHandle, rect: Rect, alpha: f32) {
    let points = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let quad = |offset: Vec2, color: Color32| {
        let mut mesh = egui::Mesh::with_texture(texture.id());
        for (pos, uv) in points.into_iter().zip([
            pos2(0.0, 0.0),
            pos2(1.0, 0.0),
            pos2(1.0, 1.0),
            pos2(0.0, 1.0),
        ]) {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos + offset,
                uv,
                color,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(Shape::mesh(mesh));
    };
    for (offset, opacity) in [
        (vec2(0.0, 7.0), 0.24),
        (vec2(0.0, 10.0), 0.10),
        (vec2(0.0, 13.0), 0.04),
    ] {
        quad(
            offset,
            Color32::from_black_alpha((255.0 * opacity * alpha) as u8),
        );
    }
    quad(Vec2::ZERO, Color32::WHITE.gamma_multiply(alpha));
}
fn skeleton(ui: &Ui, rect: Rect, round: u8, animate: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let pulse = if animate && ui.input(|i| i.focused) {
        ((ui.input(|i| i.time) as f32 * 2.2).sin() + 1.0) * 0.5
    } else {
        0.0
    };
    ui.painter().rect_filled(
        rect,
        round,
        screen().lerp_to_gamma(Color32::WHITE, pulse * 0.02),
    );
    if animate && ui.input(|i| i.focused) {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }
}
fn action(ui: &mut Ui, rect: Rect, label: &str, primary: bool) -> Response {
    let (label, glyph) = if let Some(rest) = label.strip_prefix('▶') {
        (rest.trim(), Some(Icon::Play))
    } else if let Some(rest) = label.strip_prefix('‹') {
        (rest.trim(), Some(Icon::Back))
    } else if label == "›" {
        ("", Some(Icon::Forward))
    } else {
        (label, None)
    };
    ctl::button(
        ui,
        rect,
        label,
        glyph,
        if primary {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Soft
        },
    )
}
pub(super) fn paragraph(
    ui: &Ui,
    value: &str,
    width: f32,
    size: f32,
    color: Color32,
    rows: usize,
) -> Arc<egui::Galley> {
    let font = if size >= 24. {
        ctl::bold(size)
    } else if size >= 18.5 {
        ctl::semibold(size)
    } else {
        FontId::proportional(size)
    };
    let mut job = egui::text::LayoutJob::simple(value.into(), font, color, width);
    if size >= 24. {
        job.sections[0].format.extra_letter_spacing = -0.024 * size;
    }
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}
pub(super) fn time_label(value: f64) -> String {
    let value = value.max(0.0) as u64;
    if value >= 3600 {
        format!("{}:{:02}:{:02}", value / 3600, value / 60 % 60, value % 60)
    } else {
        format!("{}:{:02}", value / 60, value % 60)
    }
}

const EPISODES_PER_PAGE: usize = 24;

/// Shelf geometry, shared by the page and its loading state.
const EPISODE_RAIL: &str = "episodes";
const EPISODE_GAP: f32 = 20.0;
const EPISODE_TEXT: f32 = 78.0;
fn episode_columns(width: f32) -> (f32, f32) {
    let usable = width - 2.0 * page_gutter(width);
    let columns = ((usable + EPISODE_GAP) / 285.0).round().clamp(1.0, 8.0);
    (columns, (usable - EPISODE_GAP * (columns - 1.0)) / columns)
}
/// Series: the stage leaves exactly the room one shelf needs, so the episode
/// to watch is on screen without scrolling.
fn series_stage(viewport: f32, width: f32) -> f32 {
    let shelf = 8.0 + 44.0 + 18.0 + episode_columns(width).1 * 9.0 / 16.0 + EPISODE_TEXT + 66.0;
    (viewport - shelf).clamp(430.0, (viewport * 0.74).max(430.0))
}
/// «Episodio 57 · 22 min», with only what is really known.
fn episode_caption(episode: &Item) -> String {
    let mut parts = vec![
        episode
            .index_number
            .map_or_else(|| "Episodio".to_owned(), |n| format!("Episodio {n}")),
    ];
    parts.push(episode.runtime());
    parts.retain(|p| !p.is_empty());
    parts.join("  ·  ")
}
fn season_name(season: u32) -> String {
    if season == 0 {
        "Especiales".into()
    } else {
        format!("Temporada {season}")
    }
}
/// The real episode numbers a part of a season holds, such as "49–72".
fn page_range(numbers: &[Option<u32>], page: usize) -> String {
    let start = page * EPISODES_PER_PAGE;
    let end = (start + EPISODES_PER_PAGE).min(numbers.len());
    let number = |index: usize| {
        numbers
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(index as u32 + 1)
    };
    let (first, last) = (number(start), number(end.saturating_sub(1)));
    if first == last {
        first.to_string()
    } else {
        format!("{first}–{last}")
    }
}
/// Watched, in progress or next: one clear sign on the still, in full colour.
fn episode_state(ui: &Ui, episode: &Item, picture: Rect, next: bool) {
    let data = episode.user_data.as_ref();
    if data.is_some_and(|d| d.played) {
        let center = picture.right_top() + vec2(-20.0, 20.0);
        ui.painter().circle_filled(center, 11.0, text_color());
        ctl::icon(
            ui.painter(),
            Rect::from_center_size(center, Vec2::splat(15.0)),
            Icon::Check,
            cinema(),
        );
        return;
    }
    let done = data
        .filter(|d| d.playback_position_ticks > 0)
        .zip(episode.run_time_ticks.filter(|n| *n > 0))
        .map(|(d, total)| (d.playback_position_ticks as f32 / total as f32).clamp(0.0, 1.0));
    if let Some(done) = done {
        let rail = Rect::from_min_max(
            picture.left_bottom() + vec2(12.0, -10.0),
            picture.right_bottom() + vec2(-12.0, -6.0),
        );
        ui.painter()
            .rect_filled(rail, 2, Color32::from_black_alpha(150));
        ui.painter().rect_filled(
            Rect::from_min_size(rail.min, vec2(rail.width() * done, rail.height())),
            2,
            text_color(),
        );
    }
    if next {
        let label = ui.painter().layout_no_wrap(
            if done.is_some() {
                "Continuar"
            } else {
                "Siguiente"
            }
            .into(),
            ctl::semibold(13.0),
            cinema(),
        );
        let pill = Rect::from_min_size(
            picture.left_top() + vec2(12.0, 12.0),
            label.size() + vec2(20.0, 10.0),
        );
        ui.painter().rect_filled(pill, 8, text_color());
        ui.painter()
            .galley(pill.min + vec2(10.0, 5.0), label, cinema());
    }
}

pub(super) fn episode_location(episodes: &[Item], id: &str) -> Option<(u32, usize)> {
    let season = episodes
        .iter()
        .find(|e| e.id == id)?
        .parent_index_number
        .unwrap_or(0);
    let offset = episodes
        .iter()
        .filter(|e| e.parent_index_number.unwrap_or(0) == season)
        .position(|e| e.id == id)?;
    Some((season, offset))
}

fn detail_facts(item: &Item, episodes: &[Item]) -> String {
    let date = item
        .premiere_date
        .as_deref()
        .and_then(|d| d.get(..10))
        .and_then(|d| {
            let mut parts = d.split('-');
            let year = parts.next()?.parse::<u32>().ok()?;
            let month = parts.next()?.parse::<u32>().ok()?;
            let day = parts.next()?.parse::<u32>().ok()?;
            ((1..=12).contains(&month) && (1..=31).contains(&day))
                .then(|| format!("{day:02}/{month:02}/{year}"))
        })
        .filter(|_| item.kind != "Series")
        .unwrap_or_else(|| item.year());
    let mut facts = vec![item.label().to_owned(), date];
    if item.kind == "Series" {
        let seasons = episodes
            .iter()
            .filter_map(|e| e.parent_index_number)
            .filter(|s| *s > 0)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if seasons > 0 {
            facts.push(if seasons == 1 {
                "1 temporada".into()
            } else {
                format!("{seasons} temporadas")
            });
        }
        if !episodes.is_empty() {
            facts.push(if episodes.len() == 1 {
                "1 episodio".into()
            } else {
                format!("{} episodios", episodes.len())
            });
        }
    } else {
        facts.push(item.runtime());
    }
    if let Some(rating) = item.community_rating.filter(|v| *v > 0. && *v <= 10.) {
        facts.push(format!("★ {rating:.1}"));
    }
    if let Some(rating) = &item.official_rating {
        facts.push(rating.clone());
    }
    facts.retain(|s| !s.trim().is_empty());
    facts.join("   ·   ")
}

fn episode_heading(item: &Item) -> String {
    let mut parts = Vec::new();
    if let Some(show) = item.series_name.as_deref().filter(|s| !s.is_empty()) {
        parts.push(show.to_owned());
    }
    if let Some(s) = item.parent_index_number {
        parts.push(if s == 0 {
            "Especiales".into()
        } else {
            format!("Temporada {s}")
        });
    }
    if let Some(n) = item.index_number {
        parts.push(format!("Episodio {n}"));
    }
    parts.join("  ·  ")
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn series_art_stays_independent_of_the_playable_episode() {
        let mut catalog = Arc::new(Catalog {
            items: vec![Item {
                id: "series".into(),
                kind: "Series".into(),
                backdrop_image_tags: vec!["wide".into()],
                ..Default::default()
            }],
            user: Default::default(),
            server_name: String::new(),
            loaded: Instant::now(),
        });
        let episode = Item {
            kind: "Episode".into(),
            id: "episode".into(),
            series_id: Some("series".into()),
            image_tags: HashMap::from([("Primary".into(), "still".into())]),
            ..Default::default()
        };
        let mut index = LibraryIndex::default();
        let art = index.resume_cover(&catalog, &episode);
        assert_eq!(art.id, "series");
        assert_eq!(art.art_kind(), "Backdrop");
        assert_eq!(episode.id, "episode");
        Arc::make_mut(&mut catalog).items.clear();
        assert_eq!(index.resume_cover(&catalog, &episode).id, "episode");
    }

    #[test]
    fn hover_varies_available_frames_and_handles_an_empty_cache() {
        assert_eq!(preview_pick(&[], None, 1), None);
        assert_eq!(preview_pick(&[2], Some(2), 3), Some(2));
        let picks: Vec<_> = (0..4)
            .map(|i| preview_pick(&[0, 2, 3], Some(2), i))
            .collect();
        assert_eq!(picks, vec![Some(0), Some(3), Some(0), Some(3)]);
    }

    #[test]
    fn start_screen_keeps_room_for_readable_cards_and_controls() {
        for w in 640..=3440 {
            let width = w as f32;
            let usable = width - 2. * page_gutter(width);
            let card = (usable + 20.) / rail_columns(usable, false) - 20.;
            let poster = (usable + 20.) / rail_columns(usable, true) - 20.;
            assert!((275.0..=435.0).contains(&card), "{w}: {card}");
            assert!((135.0..=195.0).contains(&poster), "{w}: {poster}");
            for viewport in [540., 800., 1080., 1392., 2160.] {
                let height = hero_height(viewport, width);
                let layout = HeroLayout::new(width, height);
                let buttons = height - 74. - layout.controls_offset;
                let synopsis_end =
                    layout.copy_top + 179. + if layout.wide > 0.8 { 75. } else { 50. };
                assert!(layout.copy_top >= 76.);
                assert!(synopsis_end < buttons - 12.);
                assert!(height <= 735.);
            }
        }
        assert_eq!(rail_columns(1160., false), 3.);
        assert_eq!(rail_columns(2360., true), 12.);
    }

    #[test]
    fn library_index_reuses_rows_and_tracks_profile_and_favorite_changes() {
        let mut catalog = Arc::new(Catalog {
            items: (0..5_000)
                .map(|i| Item {
                    name: format!("Película {i:04}"),
                    kind: if i == 0 { "Series" } else { "Movie" }.into(),
                    ..Default::default()
                })
                .collect(),
            user: Default::default(),
            server_name: String::new(),
            loaded: Instant::now(),
        });
        let mut index = LibraryIndex::default();
        let movies = index.results(&catalog, Page::Movies, "", "", 0);
        assert_eq!(movies.len(), 4999);
        assert_eq!(index.movies.len(), 50);
        assert!(Arc::ptr_eq(
            &movies,
            &index.results(&catalog, Page::Movies, "", "", 0)
        ));
        assert_eq!(
            &*index.results(&catalog, Page::Search, "pelicula 1032", "", 0),
            &[1032]
        );
        assert!(
            index
                .results(&catalog, Page::Favorites, "", "", 0)
                .is_empty()
        );
        Arc::make_mut(&mut catalog).items[42]
            .user_data
            .get_or_insert_default()
            .is_favorite = true;
        assert_eq!(&*index.results(&catalog, Page::Favorites, "", "", 0), &[42]);
        let mut other = (*catalog).clone();
        other.items.truncate(1);
        let other = Arc::new(other);
        assert!(index.results(&other, Page::Favorites, "", "", 0).is_empty());
        assert!(index.movies.is_empty());
        assert_eq!(index.series.len(), 1);
    }
    #[test]
    fn link_to_series_selects_the_exact_season_and_episode() {
        let mut list = vec![Item {
            id: "other".into(),
            parent_index_number: Some(1),
            ..Default::default()
        }];
        list.extend((1..=57).map(|n| Item {
            id: n.to_string(),
            parent_index_number: Some(3),
            index_number: Some(n),
            ..Default::default()
        }));
        assert_eq!(episode_location(&list, "57"), Some((3, 56)));
        assert_eq!(episode_location(&list, "24"), Some((3, 23)));
        assert_eq!(episode_location(&list, "missing"), None);
        assert!(
            detail_facts(
                &Item {
                    kind: "Series".into(),
                    ..Default::default()
                },
                &list
            )
            .contains("2 temporadas")
        );
        assert_eq!(episode_heading(&list[1]), "Temporada 3  ·  Episodio 1");
    }

    #[test]
    fn resume_cards_identify_real_episodes_without_inventing_missing_numbers() {
        let mut episode: Item = serde_json::from_value(serde_json::json!({
            "Type": "Episode", "Name": "El comienzo", "SeriesName": "Una serie",
            "ParentIndexNumber": 3, "IndexNumber": 12
        }))
        .unwrap();
        assert_eq!(
            card_copy(&episode),
            ("Una serie", "T3 · E12 · El comienzo".into())
        );
        episode.parent_index_number = Some(0);
        assert_eq!(card_copy(&episode).1, "Especiales · E12 · El comienzo");
        episode.parent_index_number = None;
        episode.index_number = None;
        episode.series_name = None;
        assert_eq!(card_copy(&episode), ("El comienzo", String::new()));
    }
    #[test]
    fn resume_actions_follow_the_right_series_and_require_real_times() {
        let series = Item {
            id: "show".into(),
            kind: "Series".into(),
            ..Default::default()
        };
        let mut ep = Item {
            id: "ep".into(),
            series_id: Some("other".into()),
            kind: "Episode".into(),
            parent_index_number: Some(2),
            index_number: Some(5),
            ..Default::default()
        };
        assert_eq!(featured_action(&series, std::slice::from_ref(&ep)).1, None);
        ep.series_id = Some(series.id.clone());
        assert_eq!(remaining(&ep), None);
        assert!(
            featured_action(&series, std::slice::from_ref(&ep))
                .0
                .contains("Siguiente")
        );
        let watch = history::Watch::new(ep, 60., 661., false);
        assert_eq!(remaining(&watch.item).as_deref(), Some("11 min"));
        assert_eq!(
            featured_action(&series, &[watch.item]),
            ("▶ Continuar T2 · E5".into(), Some("ep".into()))
        );
    }
    #[test]
    fn cards_name_titles_without_year_or_kind() {
        let movie: Item = serde_json::from_value(serde_json::json!({
            "Type": "Movie", "Name": "Dragon Ball Z - Dead Zone", "ProductionYear": 1989
        }))
        .unwrap();
        assert_eq!(
            card_copy(&movie),
            ("Dragon Ball Z - Dead Zone", String::new())
        );
    }
    #[test]
    fn hero_prefers_panoramic_art_and_keeps_one_composition() {
        let item = |id: &str, backdrop: bool| -> Item {
            let mut value = serde_json::json!({"Id": id, "Type": "Movie", "Name": id,
                "ImageTags": {"Primary": "p"}});
            if backdrop {
                value["BackdropImageTags"] = serde_json::json!(["b"]);
            }
            serde_json::from_value(value).unwrap()
        };
        let latest = [
            item("a", false),
            item("b", true),
            item("c", false),
            item("d", true),
        ];
        let ids: Vec<_> = featured_items(&latest.iter().collect::<Vec<_>>())
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(ids, ["b", "d"]);
        let posters = [item("a", false), item("c", false)];
        assert_eq!(featured_items(&posters.iter().collect::<Vec<_>>()).len(), 2);
        assert!(panoramic(vec2(1900.0, 400.0)));
        assert!(panoramic(vec2(1920.0, 1080.0)));
        assert!(!panoramic(vec2(1000.0, 1500.0)));
        assert!(!panoramic(vec2(640.0, 360.0)));
    }
    #[test]
    fn ambient_field_only_for_portrait_art() {
        let poster = ColorImage::filled([200, 300], Color32::from_rgb(200, 40, 10));
        let ambient = ambient_image(&poster).unwrap();
        assert_eq!(ambient.size, [12, 18]);
        assert_eq!(ambient.pixels[0], Color32::from_rgb(200, 40, 10));
        assert!(ambient_image(&ColorImage::filled([300, 200], Color32::BLACK)).is_none());
    }
    #[test]
    fn absolute_controls_preserve_space_before_following_content() {
        let ctx = Context::default();
        theme(&ctx);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let (hero, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 560.0), Sense::hover());
                    let texture = ctx.load_texture(
                        "test",
                        ColorImage::filled([2, 2], Color32::BLACK),
                        TextureOptions::LINEAR,
                    );
                    image_cover(ui, &texture, hero, 0, 1.0);
                    let _ = action(
                        ui,
                        Rect::from_min_size(hero.min + vec2(48.0, 105.0), vec2(110.0, 40.0)),
                        "Volver",
                        false,
                    );
                    let episodes = ui.label("Episodios");
                    assert!(
                        episodes.rect.top() >= hero.bottom(),
                        "El contenido no puede ocupar el espacio del hero"
                    );
                });
            },
        );
    }
}

impl Megalodon {
    fn unavailable(&mut self, ui: &mut Ui) {
        let disconnected = self.sources.active.is_none();
        ui.add_space(160.0);
        ui.vertical_centered(|ui| {
            ui.heading(if disconnected {
                "Añade tu biblioteca"
            } else {
                "No se pudo cargar tu biblioteca"
            });
            ui.label(
                RichText::new(if disconnected {
                    "Conecta Google Drive, una carpeta local o un servidor Jellyfin."
                } else {
                    "Comprueba que esta conexión esté disponible e inténtalo de nuevo."
                })
                .color(muted()),
            );
            ui.add_space(20.0);
            let r = Rect::from_center_size(
                ui.cursor().min + vec2(ui.available_width() / 2.0, 24.0),
                vec2(180.0, 48.0),
            );
            if action(
                ui,
                r,
                if disconnected {
                    "Añadir conexión"
                } else {
                    "Volver a intentar"
                },
                true,
            )
            .clicked()
            {
                if disconnected {
                    self.open_source_editor();
                } else {
                    self.refresh(ui.ctx(), true);
                }
            }
            ui.add_space(56.0);
        });
    }
    fn library_skeleton(&self, ui: &mut Ui) {
        let width = ui.available_width();
        let gutter = page_gutter(width);
        let height = hero_height(ui.ctx().content_rect().height(), width);
        let layout = HeroLayout::new(width, height);
        let (hero, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        gradient(ui.painter(), hero, screen(), cinema(), true);
        let animated = self.busy && !self.preferences.reduced_motion;
        for (x, y, w, h) in [
            (gutter, layout.copy_top + 40., 280., 80.),
            (gutter, layout.copy_top + 146., 180., 14.),
            (gutter, layout.copy_top + 183., 340., 14.),
            (gutter, layout.copy_top + 209., 260., 14.),
            (gutter, height - 74. - layout.controls_offset, 172., 48.),
        ] {
            skeleton(
                ui,
                Rect::from_min_size(hero.min + vec2(x, y), vec2(w, h)),
                8,
                animated,
            );
        }
        let (heading, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
        skeleton(
            ui,
            Rect::from_min_size(heading.min + vec2(gutter, 10.0), vec2(185.0, 24.0)),
            6,
            animated,
        );
        let columns = rail_columns(width - 2.0 * gutter, false) as usize;
        let card = (width - 2.0 * gutter - 20.0 * (columns - 1) as f32) / columns as f32;
        let h = resume_height(card);
        let (row, _) = ui.allocate_exact_size(vec2(width, h + 8.), Sense::hover());
        for i in 0..columns {
            let pos = row.min + vec2(gutter + i as f32 * (card + 20.0), 4.0);
            skeleton(ui, Rect::from_min_size(pos, vec2(card, h)), 14, animated);
        }
    }
    pub(super) fn image_alpha(&self, ctx: &Context, texture: &TextureHandle) -> f32 {
        let duration = if self.preferences.reduced_motion {
            0.08
        } else {
            0.24
        };
        let alpha = self
            .images
            .get(&texture.name())
            .and_then(|s| s.loaded_at)
            .map_or(1.0, |since| {
                (since.elapsed().as_secs_f32() / duration).min(1.0)
            });
        if alpha < 1.0 {
            ctx.request_repaint();
        }
        alpha
    }
    fn placeholder(&self, ui: &Ui, item: &Item, kind: &str, width: u32, rect: Rect, round: u8) {
        // Still loading from the library, Jellyfin or a provider: pulse, no icon.
        let _ = width;
        let marker = format!("/Items/{}/Images/{kind}?", item.id);
        let provider = self
            .metadata
            .patches
            .get(&item.id)
            .and_then(|p| p.images.get(kind));
        let waiting = self.images.iter().any(|(key, slot)| {
            !slot.failed
                && slot.texture.is_none()
                && (key.contains(&marker)
                    || provider.is_some_and(|url| key.ends_with(url.as_str())))
        });
        skeleton(ui, rect, round, waiting && !self.preferences.reduced_motion);
        // Large stages (hero, detail) stay a calm surface: no icon in the middle.
        if !waiting && rect.width() < 900.0 {
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), vec2(28.0, 28.0)),
                Icon::Picture,
                muted(),
            );
        }
    }
    pub(super) fn library_ui(&mut self, ctx: &Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if Popup::is_any_open(ctx) {
                Popup::close_all(ctx);
            } else if self.addons.target.is_some() {
                self.addons.reset();
            } else if self.metadata.picker.is_some() {
                self.metadata.picker = None;
            } else if self.source_editor.remove.is_some() {
                self.source_editor.remove = None;
            } else if self.source_editor.open {
                self.close_source_editor();
            } else if self.settings_dialog.is_some() {
                self.close_settings_dialog(ctx);
            } else if self.page == Page::Detail {
                self.page = self.previous;
            } else if self.avatar_picker {
                self.avatar_picker = false;
            } else if self.page == Page::Search {
                self.page = Page::Home;
            } else if self.page == Page::Profiles {
                if self.avatar_picker {
                    self.avatar_picker = false;
                } else if self.close_profile_editor() {
                } else if self.profiles.managing {
                    self.profiles.managing = false;
                } else if self.profiles.creating {
                    self.cancel_profile_form();
                } else {
                    self.page = Page::Home;
                }
            }
        }
        if self.addons.target.is_none()
            && self.settings_dialog.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F))
        {
            self.page = Page::Search;
            self.avatar_picker = false;
            self.genre.clear();
            ctx.data_mut(|d| d.insert_temp(Id::new("focus-search"), true));
        }
        let key = match self.page {
            _ if self.avatar_picker => SceneKey::Avatars,
            Page::Profiles if self.profiles.creating => SceneKey::ProfileCreate,
            Page::Detail => SceneKey::Library(self.page, self.requested_detail.clone()),
            _ => SceneKey::Library(self.page, String::new()),
        };
        // Dialogs float above the page; opening one never restarts the page transition.
        self.begin_scene(ctx, key);
        let scroll_key = self
            .scene_key
            .clone()
            .unwrap_or(SceneKey::Library(self.page, String::new()));
        let mut scroll_top = 0.0;
        CentralPanel::default()
            .frame(Frame::NONE.fill(cinema()))
            .show(ctx, |ui| {
                if self.avatar_picker {
                    self.avatar_carousel(ui);
                    return;
                }
                let scroll = ScrollArea::vertical()
                    .id_salt(("page", scroll_key))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match self.page {
                            Page::Home => self.home(ui),
                            Page::Movies | Page::Series | Page::Search | Page::Favorites => {
                                self.browse(ui)
                            }
                            Page::Detail => self.detail_ui(ui),
                            Page::Settings if self.avatar_picker => self.avatar_carousel(ui),
                            Page::Settings => self.settings(ui),
                            Page::Profiles => self.profiles_ui(ui),
                        }
                        let series = self.page == Page::Detail
                            && self.detail.as_ref().is_some_and(|i| i.kind == "Series");
                        ui.add_space(if series { 12.0 } else { 50.0 });
                    });
                scroll_top = scroll.state.offset.y;
            });
        self.header(ctx, scroll_top);
        self.dialogs(ctx);
    }
    pub(super) fn open_source_editor(&mut self) {
        self.settings_dialog = None;
        self.source_editor.open = true;
        self.source_editor.existing = false;
        self.source_editor.error = None;
    }
    fn close_settings_dialog(&mut self, ctx: &Context) {
        if self.settings_dialog == Some(Dialog::Addons) {
            self.addons.reset();
        }
        if self.settings_dialog == Some(Dialog::Metadata) {
            self.apply_metadata_changes(ctx);
        }
        self.settings_dialog = None;
    }
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        self.sources_picker(ctx);
        if self.source_editor.open
            && ctl::dialog(ctx, "connection", "Añadir conexión", 620.0, |ui| {
                self.connection_editor(ui)
            })
        {
            self.close_source_editor();
        }
        if let Some(id) = self.source_editor.remove.clone() {
            self.remove_source_dialog(ctx, &id);
        }
        self.artwork_picker(ctx);
        let Some(dialog) = self.settings_dialog else {
            return;
        };
        let (title, width) = match dialog {
            Dialog::Addons => ("Complementos", 520.0),
            Dialog::Appearance => ("Apariencia", 640.0),
            Dialog::Experience => ("Reproducción y movimiento", 520.0),
            Dialog::Metadata => ("Imágenes y fichas", 640.0),
            Dialog::Updates => ("Actualizaciones", 560.0),
            Dialog::Advanced => ("Más opciones", 560.0),
        };
        let close = ctl::dialog(ctx, title, title, width, |ui| match dialog {
            Dialog::Addons => self.addons_settings(ui),
            Dialog::Appearance => self.appearance(ui),
            Dialog::Experience => {
                if ctl::toggle(
                    ui,
                    &mut self.preferences.reduced_motion,
                    "Reducir movimiento",
                )
                .changed()
                {
                    let _ = self.save_preferences();
                }
                if ctl::toggle(
                    ui,
                    &mut self.auto_next,
                    "Continuar con el siguiente episodio",
                )
                .changed()
                {
                    self.preferences.auto_next = self.auto_next;
                    let _ = self.save_preferences();
                }
            }
            Dialog::Metadata => self.metadata_settings(ui),
            Dialog::Updates => self.updates_settings(ui),
            Dialog::Advanced => self.advanced_settings(ui),
        });
        if close {
            self.close_settings_dialog(ctx);
        }
    }
    fn advanced_settings(&mut self, ui: &mut Ui) {
        #[cfg(windows)]
        if self.library.is_some() && services::local_server(&self.server) {
            ui.label(
                RichText::new(&self.services_status)
                    .size(14.0)
                    .color(muted()),
            );
            let (r, _) = ui.allocate_exact_size(vec2(184.0, 44.0), Sense::hover());
            if !self.busy
                && ctl::button(ui, r, "Preparar servicios", None, ButtonStyle::Quiet).clicked()
            {
                self.busy = true;
                let tx = self.tx.clone();
                let ctx = ui.ctx().clone();
                self.rt.spawn_blocking(move || {
                    let _ = tx.send(Message::ServicesPrepared(
                        services::prepare(&data::data_dir()).map(|_| ()),
                    ));
                    ctx.request_repaint();
                });
            }
            ui.add_space(12.0);
        }
        ui.label(RichText::new("Abrir un vídeo").size(13.0).color(muted()));
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2((ui.available_width() - 100.0).max(180.0), 44.0),
                TextEdit::singleline(&mut self.local_path)
                    .margin(vec2(12.0, 12.0))
                    .hint_text("Ruta del archivo"),
            );
            let (r, _) = ui.allocate_exact_size(vec2(88.0, 44.0), Sense::hover());
            if action(ui, r, "Abrir", true).clicked() {
                self.settings_dialog = None;
                self.open_local(self.local_path.clone());
            }
        });
        ui.label(
            RichText::new("También puedes arrastrarlo sobre Megalodon.")
                .size(13.0)
                .color(muted()),
        );
    }

    pub(super) fn begin_scene(&mut self, ctx: &Context, key: SceneKey) {
        if self.scene_key.as_ref() != Some(&key) {
            if matches!(key, SceneKey::Library(Page::Home, _)) {
                self.hero_cycle_at = Instant::now();
            }
            #[cfg(feature = "motion-capture")]
            self.motion_capture
                .begin(ctx, &key, self.preferences.reduced_motion);
            // A video callback is live GPU work, never a reusable scene snapshot.
            // Enter and leave playback over opaque black so letterboxing stays clean.
            self.outgoing_scene = if self.scene_key.is_some()
                && (matches!(
                    key,
                    SceneKey::Player | SceneKey::Preparing | SceneKey::Remote
                ) || self.scene_key == Some(SceneKey::Player))
            {
                vec![egui::epaint::ClippedShape {
                    clip_rect: ctx.content_rect(),
                    shape: Shape::rect_filled(ctx.content_rect(), 0, Color32::BLACK),
                }]
            } else {
                std::mem::take(&mut self.scene)
            };
            if !self.preferences.reduced_motion && !self.outgoing_scene.is_empty() {
                self.outgoing_textures
                    .extend(self.images.values().filter_map(|s| s.texture.clone()));
            }
            self.scene_changed = Instant::now();
            self.scene_key = Some(key);
        }
        if self.scene_size != ctx.content_rect().size() || self.preferences.reduced_motion {
            self.outgoing_scene.clear();
            self.outgoing_textures.clear();
        }
        self.scene_size = ctx.content_rect().size();
    }

    pub(super) fn finish_scene(&mut self, ctx: &Context) {
        if self.scene_key.is_none() {
            return; // The session changed during this frame; its textures are gone.
        }
        let scene_layer = LayerId::background();
        let (alpha, incoming) = scene_opacities(
            self.scene_changed.elapsed().as_secs_f32(),
            self.preferences.reduced_motion,
        );
        if incoming < 1.0 && !self.outgoing_scene.is_empty() {
            ctx.layer_painter(scene_layer).rect_filled(
                ctx.content_rect(),
                0,
                cinema().gamma_multiply(1.0 - incoming),
            );
            for entry in &self.outgoing_scene {
                let mut painter = ctx
                    .layer_painter(scene_layer)
                    .with_clip_rect(entry.clip_rect);
                painter.set_opacity(alpha);
                painter.add(entry.shape.clone());
            }
            ctx.request_repaint();
        } else {
            self.outgoing_scene.clear();
            self.outgoing_textures.clear();
        }
        // Keep the visible composition, including an unfinished dissolve: a rapid
        // second navigation starts from this frame rather than an older destination.
        if self.scene_key != Some(SceneKey::Player) && !self.preferences.reduced_motion {
            self.scene = ctx.graphics(|g| {
                g.get(scene_layer)
                    .map(|list| list.all_entries().cloned().collect())
                    .unwrap_or_default()
            });
        } else {
            self.scene.clear();
        }
    }
    fn header(&mut self, ctx: &Context, scroll_top: f32) {
        let width = ctx.content_rect().width();
        Area::new(Id::new("header"))
            .fixed_pos(pos2(0.0, 0.0))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.set_min_size(vec2(width, 84.0));
                let edge = Color32::from_black_alpha(125);
                gradient(
                    ui.painter(),
                    Rect::from_min_size(Pos2::ZERO, vec2(width, 60.)),
                    Color32::from_black_alpha(210),
                    edge,
                    true,
                );
                gradient(
                    ui.painter(),
                    Rect::from_min_size(pos2(0., 60.), vec2(width, 66.)),
                    edge,
                    Color32::TRANSPARENT,
                    true,
                );
                let cover = ctl::motion(ctx, Id::new("header-cover"), scroll_top > 16.0, 0.16);
                let backing = cinema().gamma_multiply(0.86 * cover);
                ui.painter().rect_filled(
                    Rect::from_min_size(Pos2::ZERO, vec2(width, 76.0)),
                    0,
                    backing,
                );
                gradient(
                    ui.painter(),
                    Rect::from_min_size(pos2(0.0, 76.0), vec2(width, 44.0)),
                    backing,
                    Color32::TRANSPARENT,
                    true,
                );
                let gutter = page_gutter(width) - 2.;
                let brand_rect = Rect::from_min_size(pos2(gutter, 20.0), Vec2::splat(48.0));
                ui.place(
                    brand_rect,
                    Image::new(&self.brand).fit_to_exact_size(Vec2::splat(48.0)),
                );
                let brand_link = ui
                    .interact(brand_rect, Id::new("brand-home"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                brand_link.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Inicio"));
                if brand_link.has_focus() {
                    ui.painter().rect_stroke(
                        brand_rect.expand(3.0),
                        14,
                        Stroke::new(2.0_f32, focus()),
                        StrokeKind::Outside,
                    );
                }
                if brand_link.clicked() {
                    self.page = Page::Home;
                    self.avatar_picker = false;
                }
                let stride = if width < 850.0 { 84.0 } else { 107.0 };
                let start = ((width - stride * 4.0) / 2.0)
                    .min(width - gutter - 160.0 - stride * 4.0)
                    .max(80.0);
                let destinations = [
                    (Page::Home, "Inicio"),
                    (Page::Movies, "Películas"),
                    (Page::Series, "Series"),
                    (Page::Favorites, "Favoritos"),
                ];
                let destination = if self.page == Page::Detail {
                    self.previous
                } else {
                    self.page
                };
                let active = destinations
                    .iter()
                    .position(|(page, _)| *page == destination);
                for (index, (page, label)) in destinations.into_iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(start + index as f32 * stride, 22.),
                        vec2(stride, 44.),
                    );
                    let selected = active == Some(index);
                    let response = ui
                        .interact(r, Id::new(("destination", page)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    response.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Button, true, selected, label)
                    });
                    let strength = ctl::motion(
                        ctx,
                        response.id.with("ink"),
                        selected || response.hovered() || response.has_focus(),
                        0.18,
                    );
                    let ink = text_color().gamma_multiply(0.79 + 0.21 * strength);
                    let font = ctl::semibold(if width < 850. { 15. } else { 16. });
                    ui.painter().text(
                        r.center() + vec2(0., 1.),
                        Align2::CENTER_CENTER,
                        label,
                        font,
                        ink,
                    );
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            r.shrink(2.),
                            12,
                            Stroke::new(1.5_f32, focus()),
                            StrokeKind::Inside,
                        );
                    }
                    if response.clicked() {
                        self.page = page;
                        self.avatar_picker = false;
                        self.search.clear();
                        self.genre.clear();
                    }
                }
                if let Some(index) = active {
                    let offset = if ctl::reduced(ctx) {
                        index as f32
                    } else {
                        ctx.animate_value_with_time(Id::new("tab-index"), index as f32, 0.22)
                    };
                    let marker = pos2(start + stride * (offset + 0.5), 64.);
                    ui.painter().rect_filled(
                        Rect::from_center_size(marker, vec2(24., 3.)),
                        2,
                        ctl::palette().primary,
                    );
                }
                for (offset, icon, label, page) in [
                    (
                        148.0,
                        Icon::Search,
                        "Buscar en todo el contenido",
                        Page::Search,
                    ),
                    (96.0, Icon::Settings, "Ajustes", Page::Settings),
                ] {
                    let r =
                        Rect::from_min_size(pos2(width - gutter - offset, 22.0), Vec2::splat(44.0));
                    if ctl::icon_button(ui, r, icon, label, self.page == page).clicked() {
                        self.page = page;
                        self.avatar_picker = false;
                        if page == Page::Search {
                            self.genre.clear();
                            ctx.data_mut(|d| d.insert_temp(Id::new("focus-search"), true));
                        }
                    }
                }
                let r = Rect::from_min_size(pos2(width - gutter - 44.0, 22.0), vec2(44.0, 44.0));
                let user = self.current_user();
                let shown = self.displayed_avatar(
                    &user.id,
                    self.profile_id.as_deref(),
                    self.profile.is_some(),
                );
                super::profile_ui::paint_avatar(
                    ui,
                    Some(&shown),
                    self.profile.as_ref(),
                    &user.name,
                    r,
                    1.0,
                );
                let profile_response = ui
                    .interact(r, Id::new("profile"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                profile_response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Cambiar perfil")
                });
                if profile_response.clicked() {
                    self.open_profiles(ctx);
                }
                let hover = ctl::motion(
                    ctx,
                    Id::new("profile-hover"),
                    profile_response.hovered() || profile_response.has_focus(),
                    0.12,
                );
                ui.painter().circle_stroke(
                    r.center(),
                    24.0,
                    Stroke::new(
                        1.5_f32,
                        if profile_response.has_focus() {
                            focus()
                        } else {
                            Color32::from_white_alpha((150.0 * hover) as u8)
                        },
                    ),
                );
            });
    }
    fn home(&mut self, ui: &mut Ui) {
        let Some(catalog) = self.catalog.clone() else {
            if self.busy {
                self.library_skeleton(ui);
            } else {
                self.unavailable(ui);
            }
            return;
        };
        if catalog.items.is_empty() {
            ui.add_space(170.0);
            ui.vertical_centered(|ui| {
                ui.heading("Tu biblioteca está vacía");
                ui.label(
                    RichText::new("Aquí aparecerán las películas y series de esta conexión.")
                        .color(muted()),
                );
            });
            return;
        }
        self.library_index.sync(&catalog);
        let featured = self.library_index.featured.clone();
        if !featured.is_empty() {
            let ids: Vec<_> = featured.iter().map(|i| i.id.clone()).collect();
            if self.hero_catalog_ids != ids {
                self.hero_catalog_ids = ids;
                self.hero = 0;
                self.hero_old = None;
                self.hero_requested = None;
                self.hero_ready_at = None;
                self.hero_cycle_at = Instant::now();
            }
            self.hero = self.hero.min(featured.len() - 1);
            self.hero_ui(ui, &featured);
        } else {
            ui.add_space(124.0);
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                ui.heading(&catalog.server_name);
            });
            ui.add_space(16.0);
        }
        let resume = self.visible_resume();
        if !resume.is_empty() {
            self.rail(ui, "Seguir viendo", &resume, false, Page::Favorites);
        }
        let movies = self.library_index.movies.clone();
        self.rail(ui, "Tus películas", &movies, true, Page::Movies);
        let series = self.library_index.series.clone();
        self.rail(ui, "Tus series", &series, false, Page::Series);
    }
    pub(super) fn hero_artwork(
        &mut self,
        ctx: &Context,
        item: &Item,
    ) -> Option<(TextureHandle, bool)> {
        let mut fallback = None;
        for kind in ["Backdrop", "Thumb"] {
            let present = if kind == "Backdrop" {
                !item.backdrop_image_tags.is_empty()
            } else {
                item.image_tags.contains_key(kind)
            };
            if !present {
                continue;
            }
            // Request the full stage width in physical pixels (4K on large screens).
            let stage = ((ctx.content_rect().width().max(1280.0) / 320.0).ceil() * 320.0) as u32;
            if let Some(texture) = self.artwork(ctx, item, kind, stage) {
                if panoramic(texture.size_vec2()) {
                    return Some((texture, true));
                }
                fallback = Some(texture);
            } else if !self.artwork_failed(item, kind) {
                return None;
            }
        }
        self.artwork(ctx, item, "Primary", 1920)
            .or(fallback)
            .map(|texture| (texture, false))
    }
    pub(super) fn preview_artwork(&mut self, ctx: &Context) -> Option<(TextureHandle, bool)> {
        let catalog = self.catalog.as_ref()?;
        self.library_index.sync(catalog);
        let f = self.library_index.featured.clone();
        let item = f.get(self.hero).or_else(|| f.first())?;
        self.hero_artwork(ctx, item)
    }

    fn hero_ui(&mut self, ui: &mut Ui, featured: &[Item]) {
        let width = ui.available_width();
        // Keep one height and one full-width composition throughout the rotation.
        // Poster-only libraries get a slightly shorter stage with the poster's own
        // colour field behind it, never a narrow centred block or an enlarged poster.
        let portrait_collection = featured.iter().all(|item| !has_wide_art(item));
        let height = if portrait_collection {
            hero_height(ui.ctx().content_rect().height(), width).min(560.0)
        } else {
            hero_height(ui.ctx().content_rect().height(), width)
        };
        let HeroLayout {
            wide,
            stacked,
            controls_offset,
            copy_top,
        } = HeroLayout::new(width, height);
        let gutter = page_gutter(width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let interacting = ui.input(|i| {
            !i.focused
                || i.pointer.any_down()
                || i.pointer
                    .hover_pos()
                    .is_some_and(|p| rect.contains(p) && p.y > rect.bottom() - 100.0)
        });
        if self.busy
            || Popup::is_any_open(ui.ctx())
            || interacting
            || self.hero_paused
            || self.preferences.reduced_motion
            || rect.bottom() < ui.clip_rect().top() + 180.0
        {
            self.hero_cycle_at = Instant::now();
        } else if featured.len() > 1 && self.hero_requested.is_none() {
            let interval = Duration::from_secs(9);
            if self.hero_cycle_at.elapsed() >= interval {
                self.hero_requested = Some((self.hero + 1) % featured.len());
                self.hero_cycle_at = Instant::now();
            } else {
                ui.ctx()
                    .request_repaint_after(interval.saturating_sub(self.hero_cycle_at.elapsed()));
            }
        }
        // The four featured scenes are bounded and prefetched; switching never waits
        // for a separate logo request or starts a second image entrance animation.
        for item in featured {
            self.hero_artwork(ui.ctx(), item);
            self.artwork(ui.ctx(), item, "Logo", 800);
        }
        let current = featured[self.hero].clone();
        let texture = self.hero_artwork(ui.ctx(), &current);
        if let Some(requested) = self.hero_requested.filter(|_| {
            self.hero_old.is_none() || self.hero_changed.elapsed().as_secs_f32() >= 0.48
        }) {
            let target = &featured[requested];
            let art_ready = self.hero_artwork(ui.ctx(), target).is_some();
            let logo_ready = self.artwork(ui.ctx(), target, "Logo", 800).is_some()
                || !target.image_tags.contains_key("Logo")
                || self.artwork_failed(target, "Logo");
            if art_ready && logo_ready {
                self.hero_old = Some(self.hero);
                self.hero = requested;
                self.hero_requested = None;
                self.hero_changed = Instant::now();
                ui.ctx().request_repaint();
            } else if self.artwork_failed(target, target.art_kind()) {
                self.hero_requested = None;
                self.error = Some("No se pudo cargar esta escena. Puedes volver a seleccionarla después de actualizar la biblioteca.".into());
            }
        }
        let t = if self.preferences.reduced_motion {
            1.0
        } else {
            (self.hero_changed.elapsed().as_secs_f32() / 0.48).min(1.0)
        };
        let eased = smooth(t);
        let previous_art = self
            .hero_old
            .filter(|_| t < 1.0)
            .and_then(|old| self.hero_artwork(ui.ctx(), &featured[old]));
        let current = featured[self.hero].clone();
        let texture = if self.hero_old.is_some() {
            self.hero_artwork(ui.ctx(), &current)
        } else {
            texture
        };
        let logo_ready = !current.image_tags.contains_key("Logo")
            || self.artwork(ui.ctx(), &current, "Logo", 800).is_some()
            || self.artwork_failed(&current, "Logo");
        let entrance = if (texture.is_some() || self.artwork_failed(&current, current.art_kind()))
            && logo_ready
        {
            let since = self.hero_ready_at.get_or_insert_with(Instant::now);
            let progress = (since.elapsed().as_secs_f32()
                / if self.preferences.reduced_motion {
                    0.08
                } else {
                    0.24
                })
            .min(1.0);
            if progress < 1.0 {
                ui.ctx().request_repaint();
            }
            1.0 - (1.0 - progress).powi(3)
        } else {
            0.0
        };
        let artwork_alpha = if self.hero_old.is_some() {
            eased
        } else {
            entrance
        };
        let field = |this: &Self, texture: &TextureHandle| {
            this.images
                .get(&texture.name())
                .and_then(|slot| slot.ambient.clone())
        };
        if let Some((old, false)) = &previous_art
            && let Some(old_field) = field(self, old)
        {
            let stays = texture.as_ref().is_some_and(|(_, wide)| !*wide);
            backdrop(
                ui,
                &old_field,
                rect,
                0.8 * if stays { 1.0 } else { 1.0 - eased },
            );
        }
        if let Some((poster, false)) = &texture
            && let Some(current_field) = field(self, poster)
        {
            backdrop(ui, &current_field, rect, 0.8 * artwork_alpha);
        }
        if let Some((old, true)) = &previous_art {
            backdrop(
                ui,
                old,
                rect,
                if texture.as_ref().is_some_and(|(_, wide)| *wide) {
                    1.0
                } else {
                    1.0 - eased
                },
            );
        }
        if let Some((texture, true)) = &texture {
            backdrop(ui, texture, rect, artwork_alpha);
        } else if texture.is_none() {
            self.placeholder(ui, &current, current.art_kind(), 1920, rect, 0);
        }
        stage_light(ui.painter(), rect, cinema());
        // Portrait artwork stays intact; it never becomes an enlarged panorama.
        let paint_poster = |ui: &mut Ui, texture: &TextureHandle, alpha: f32| {
            let source = texture.size_vec2();
            let max_width = if stacked {
                width * 0.26
            } else {
                (width * 0.28).min(320.0)
            };
            let scale = (max_width / source.x).min((height - 200.0).clamp(180.0, 420.0) / source.y);
            let poster = Rect::from_center_size(
                pos2(
                    if portrait_collection {
                        rect.right() - gutter - (width * 0.05).min(96.0) - source.x * scale / 2.0
                    } else {
                        rect.left() + (width * 0.73).min(1450.0)
                    },
                    rect.top() + height * 0.48 + 30.0,
                ),
                source * scale,
            );
            ui.painter().add(
                egui::epaint::Shadow {
                    offset: [0, 18],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha((150.0 * alpha) as u8),
                }
                .as_shape(poster, 12),
            );
            image_cover(ui, texture, poster, 12, alpha);
        };
        if let Some((old, false)) = &previous_art {
            paint_poster(ui, old, 1.0 - eased);
        }
        if let Some((texture, false)) = &texture {
            paint_poster(ui, texture, artwork_alpha);
        }
        let content_width = (width * 0.435).clamp(310.0, 530.0 + wide * 70.);
        let mut copy_rect = Rect::from_min_size(
            pos2(rect.left() + gutter, rect.top() + copy_top),
            vec2(content_width, 212.0),
        );
        let (copy_item, alpha) = if let Some(old) = self.hero_old.filter(|_| t < 0.24) {
            (&featured[old], (1.0 - t / 0.24).powi(2))
        } else {
            (
                &current,
                if self.hero_old.is_some() {
                    1.0 - (1.0 - ((t - 0.24) / 0.64).clamp(0.0, 1.0)).powi(3)
                } else {
                    entrance
                },
            )
        };
        if copy_item
            .overview
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            copy_rect = copy_rect.translate(vec2(0., 62. + wide * 30.));
        }
        if let Some(logo) = self.artwork(ui.ctx(), copy_item, "Logo", 800) {
            let size = logo.size_vec2();
            let logo_h = (height - controls_offset - 304.0).clamp(92.0, 144.0 + wide * 24.);
            let scale =
                ((width * 0.34).clamp(250., 462. + wide * 90.) / size.x).min(logo_h / size.y);
            let r = Rect::from_min_size(
                copy_rect.min + vec2(0.0, 120.0 - size.y * scale),
                size * scale,
            );
            title_logo(ui, &logo, r, alpha);
        } else if copy_item.image_tags.contains_key("Logo")
            && !self.artwork_failed(copy_item, "Logo")
        {
            skeleton(
                ui,
                Rect::from_min_size(
                    copy_rect.min + vec2(0.0, 56.0),
                    vec2(content_width * 0.7, 56.0),
                ),
                8,
                !self.preferences.reduced_motion,
            );
        } else {
            // Without a logo, the title sits on the metadata line; long names
            // step down a size rather than collide with the year.
            let mut galley = paragraph(
                ui,
                &copy_item.name,
                content_width,
                44.0,
                text_color().gamma_multiply(alpha),
                3,
            );
            if galley.rows.len() > 1 {
                galley = paragraph(
                    ui,
                    &copy_item.name,
                    content_width,
                    34.0,
                    text_color().gamma_multiply(alpha),
                    2,
                );
            }
            ui.painter().galley(
                copy_rect.min + vec2(0.0, 128.0 - galley.size().y),
                galley,
                text_color().gamma_multiply(alpha),
            );
        }
        let mut meta = vec![
            copy_item.year(),
            remaining(copy_item).map_or_else(
                || copy_item.runtime(),
                |t| {
                    if t == "1 min" {
                        "1 min restante".into()
                    } else {
                        format!("{t} restantes")
                    }
                },
            ),
        ];
        if let Some(genre) = copy_item.display_genres().first() {
            meta.push((*genre).to_owned());
        }
        let mut origin = copy_rect.min + vec2(0., 142.);
        let detail_size = 14.5 + wide * 1.5;
        if let Some(score) = copy_item.community_rating.filter(|v| *v > 0.) {
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(origin + vec2(8., 10.), Vec2::splat(16.)),
                Icon::Star,
                ctl::palette().primary.gamma_multiply(alpha),
            );
            let bounds = ui.painter().text(
                origin + vec2(22., 0.),
                Align2::LEFT_TOP,
                format!("{score:.1}"),
                ctl::semibold(detail_size),
                text_color().gamma_multiply(alpha),
            );
            origin.x = bounds.right() + 13.;
        }
        let line = meta
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("   ·   ");
        let info = paragraph(
            ui,
            &line,
            copy_rect.right() - origin.x,
            detail_size,
            text_color().gamma_multiply(alpha),
            1,
        );
        ui.painter().galley(origin, info, text_color());
        let overview = paragraph(
            ui,
            copy_item.overview.as_deref().unwrap_or(""),
            content_width,
            16.0 + wide * 2.,
            text_color()
                .lerp_to_gamma(muted(), 0.18)
                .gamma_multiply(alpha),
            if wide > 0.8 { 3 } else { 2 },
        );
        ui.painter().galley(
            copy_rect.min + vec2(0.0, 179.0),
            overview,
            text_color().gamma_multiply(alpha),
        );
        // Keep both the label and its target tied to the visible title during a dissolve.
        let (play_label, target) = featured_action(copy_item, &self.resume_items);
        let button_width = (ui
            .painter()
            .layout_no_wrap(
                play_label.trim_start_matches('▶').trim().into(),
                ctl::semibold(16.0),
                text_color(),
            )
            .size()
            .x
            + 64.0)
            .max(162.0);
        let button = Rect::from_min_size(
            pos2(rect.left() + gutter, rect.bottom() - 74.0 - controls_offset),
            vec2(button_width, 48.0),
        );
        let play = action(ui, button, &play_label, true);
        let info = target.is_some().then(|| {
            ctl::button(
                ui,
                Rect::from_min_size(button.right_top() + vec2(12., 0.), vec2(188., 48.)),
                "Más información",
                Some(Icon::Info),
                ButtonStyle::Soft,
            )
        });
        if play.clicked() {
            if let Some(id) = target {
                self.play(ui.ctx(), &id, true);
            } else {
                self.open_detail(ui.ctx(), &copy_item.id);
            }
        }
        if info.as_ref().is_some_and(Response::clicked) {
            self.open_detail(ui.ctx(), &copy_item.id);
        }
        if play.has_focus()
            || play.hovered()
            || info.as_ref().is_some_and(|r| r.has_focus() || r.hovered())
        {
            self.hero_cycle_at = Instant::now();
        }
        let thumb_width = if width < 1020.0 {
            52.0
        } else {
            74.0 + wide * 14.
        };
        let thumb_y = if stacked {
            rect.bottom() - 50.
        } else {
            button.center().y
        };
        if featured.len() > 1 && !self.preferences.reduced_motion {
            let x = if stacked {
                rect.left() + gutter + featured.len() as f32 * (thumb_width + 10.) + 6.
            } else {
                rect.right() - gutter - featured.len() as f32 * (thumb_width + 10.) - 56.
            };
            let (icon, label) = if self.hero_paused {
                (Icon::Play, "Reanudar destacados")
            } else {
                (Icon::Pause, "Pausar destacados")
            };
            let pause = ctl::icon_button(
                ui,
                Rect::from_min_size(pos2(x, thumb_y - 22.), Vec2::splat(44.)),
                icon,
                label,
                false,
            );
            if pause.clicked() {
                self.hero_paused = !self.hero_paused;
                self.hero_cycle_at = Instant::now();
            }
        }
        for (index, item) in featured.iter().enumerate() {
            if featured.len() == 1 {
                break;
            }
            let selected = ctl::motion(
                ui.ctx(),
                Id::new(("active-preview", index)),
                self.hero == index,
                0.28,
            );
            let r = Rect::from_min_size(
                pos2(
                    if stacked {
                        rect.left() + gutter + index as f32 * (thumb_width + 10.0)
                    } else {
                        rect.right()
                            - gutter
                            - (featured.len() - index) as f32 * (thumb_width + 10.0)
                    },
                    thumb_y - 21.,
                ),
                vec2(thumb_width, 42.0),
            );
            if let Some((tex, wide)) = self.hero_artwork(ui.ctx(), item) {
                let target = if wide {
                    r
                } else {
                    let source = tex.size_vec2();
                    Rect::from_center_size(
                        r.center(),
                        source * (r.width() / source.x).min(r.height() / source.y),
                    )
                };
                image_cover(ui, &tex, target, 6, 0.50 + selected * 0.50);
            } else {
                skeleton(ui, r, 6, !self.preferences.reduced_motion);
            }
            if selected > 0.0 {
                ui.painter().rect_stroke(
                    r.expand(3.0),
                    8,
                    Stroke::new(2.0_f32, ctl::palette().primary.gamma_multiply(selected)),
                    StrokeKind::Outside,
                );
            }
            let response = ui
                .interact(
                    r.expand2(vec2(0.0, 2.0)),
                    Id::new(("feature", index)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&item.name);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    true,
                    index == self.hero,
                    format!("Destacado: {}", item.name),
                )
            });
            if response.has_focus() {
                ui.painter().rect_stroke(
                    r.expand(5.0),
                    10,
                    Stroke::new(2.0_f32, focus()),
                    StrokeKind::Outside,
                );
            }
            if response.has_focus() {
                self.hero_cycle_at = Instant::now();
            }
            if response.clicked() {
                self.hero_cycle_at = Instant::now();
                self.hero_requested = if index == self.hero {
                    None
                } else {
                    Some(index)
                };
            }
            if self.hero_requested == Some(index)
                && (self
                    .artwork(ui.ctx(), item, item.art_kind(), 1920)
                    .is_none()
                    || (item.image_tags.contains_key("Logo")
                        && !self.artwork_failed(item, "Logo")
                        && self.artwork(ui.ctx(), item, "Logo", 800).is_none()))
            {
                ctl::loading(ui, r.center(), 9.0);
            }
        }
        if t < 1.0 {
            ui.ctx().request_repaint();
        } else {
            self.hero_old = None;
        }
    }
    fn rail(&mut self, ui: &mut Ui, label: &str, items: &[Item], poster: bool, destination: Page) {
        if items.is_empty() {
            return;
        }
        let width = ui.available_width();
        let gutter = page_gutter(width);
        let usable = width - 2. * gutter;
        let columns = rail_columns(usable, poster);
        let card_width = (usable - 20. * (columns - 1.)) / columns;
        let stride = columns * (card_width + 20.);
        let (heading, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
        let origin = heading.left_center() + vec2(gutter, 0.);
        let size = 22. + 3. * smooth((width - 800.) / 400.) + 2. * smooth((width - 1400.) / 900.);
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), ctl::bold(size), text_color());
        let end = origin.x + galley.size().x;
        ui.painter().galley(
            origin - vec2(0., galley.size().y * 0.5),
            galley,
            text_color(),
        );
        if self.page != destination {
            let r = Rect::from_min_max(
                pos2(origin.x, heading.top()),
                pos2(end + 38., heading.bottom()),
            );
            let link = ui
                .interact(r, Id::new(("all", label)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            link.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("Ver todo · {label}"))
            });
            let hover = ctl::motion(
                ui.ctx(),
                link.id.with("more"),
                link.hovered() || link.has_focus(),
                0.18,
            );
            let shift = if ctl::reduced(ui.ctx()) {
                0.
            } else {
                hover * 3.
            };
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(pos2(end + 16. + shift, origin.y + 2.), Vec2::splat(22.)),
                Icon::Forward,
                muted().lerp_to_gamma(text_color(), hover),
            );
            if link.has_focus() {
                ui.painter().rect_stroke(
                    r.expand(2.),
                    10,
                    Stroke::new(1.5_f32, focus()),
                    StrokeKind::Inside,
                );
            }
            if link.clicked() {
                self.page = destination;
                self.search.clear();
                self.genre.clear();
            }
        }
        let limit = self.rail_limits.get(label).copied().unwrap_or(f32::MAX);
        if items.len().min(50) > columns as usize {
            for (direction, x, glyph) in [
                (-1.0, heading.right() - gutter - 84., Icon::Back),
                (1.0, heading.right() - gutter - 38., Icon::Forward),
            ] {
                let offset = self
                    .rail_targets
                    .get(label)
                    .or_else(|| self.rail_offsets.get(label))
                    .copied()
                    .unwrap_or(0.0)
                    .min(limit);
                let enabled = if direction < 0.0 {
                    offset > 0.5
                } else {
                    offset < limit - 0.5
                };
                let rect = Rect::from_min_size(pos2(x, heading.top()), Vec2::splat(44.0));
                let mut arrow_ui = ui.new_child(
                    UiBuilder::new()
                        .id_salt((label, direction as i32))
                        .max_rect(rect),
                );
                if !enabled {
                    arrow_ui.disable();
                }
                if ctl::icon_button(
                    &mut arrow_ui,
                    rect,
                    glyph,
                    if direction < 0.0 {
                        "Anteriores"
                    } else {
                        "Siguientes"
                    },
                    false,
                )
                .clicked()
                {
                    self.rail_targets.insert(
                        label.into(),
                        (offset + direction * stride).clamp(0.0, limit),
                    );
                }
            }
        }
        if let Some(target) = self.rail_targets.get(label).copied() {
            let offset = self.rail_offsets.entry(label.into()).or_default();
            *offset = if self.preferences.reduced_motion {
                target
            } else {
                *offset
                    + (target - *offset)
                        * (1.0 - (-ui.input(|i| i.stable_dt).min(0.05) * 16.0).exp())
            };
            if (target - *offset).abs() < 0.5 {
                *offset = target;
                self.rail_targets.remove(label);
            } else {
                ui.ctx().request_repaint();
            }
        }
        let output = ScrollArea::horizontal()
            .id_salt(label)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .horizontal_scroll_offset(*self.rail_offsets.get(label).unwrap_or(&0.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    ui.add_space(gutter);
                    for item in items.iter().take(50) {
                        self.card(ui, item, card_width, poster, label);
                    }
                    ui.add_space(gutter);
                });
            });
        self.rail_limits.insert(
            label.into(),
            (output.content_size.x - output.inner_rect.width()).max(0.0),
        );
        self.rail_offsets
            .insert(label.into(), output.state.offset.x);
        if let Some(target) = self.rail_targets.get_mut(label) {
            *target = target.min((output.content_size.x - output.inner_rect.width()).max(0.0));
        }
        let r = output.inner_rect;
        if output.state.offset.x > 1.0 {
            gradient(
                ui.painter(),
                Rect::from_min_size(r.min, vec2(gutter, r.height())),
                cinema(),
                Color32::TRANSPARENT,
                false,
            );
        }
        if output.state.offset.x + output.inner_rect.width() + 1.0 < output.content_size.x {
            gradient(
                ui.painter(),
                Rect::from_min_size(pos2(r.right() - gutter, r.top()), vec2(gutter, r.height())),
                Color32::TRANSPARENT,
                cinema(),
                false,
            );
        }
        ui.add_space(10.0);
    }
    fn resume_preview(
        &mut self,
        ui: &mut Ui,
        item: &Item,
        response: &Response,
        art: Rect,
        hover: f32,
    ) {
        let hovered = response.hovered() || response.has_focus();
        let key = response.id.with(("video-preview", self.session_epoch));
        let slot_id = key.with("slot");
        let request = key.with("request");
        let prior = ui.data(|d| d.get_temp::<u64>(request));
        let revision = self.metadata.frame_revision;
        // Avoid opening a video stream when the pointer just crosses the row.
        let active = hovered && hover >= 0.75;
        if !hovered {
            if prior.is_some() {
                ui.data_mut(|d| d.remove::<u64>(request));
            }
        } else if active
            && (prior.is_none()
                || (prior != Some(revision) && ui.data(|d| d.get_temp::<usize>(slot_id)).is_none()))
        {
            let ready = self.ready_frames(ui.ctx(), item);
            let last = ui.data(|d| d.get_temp::<usize>(slot_id));
            let seed = getrandom::u32().unwrap_or(self.frame as u32) as usize;
            ui.data_mut(|d| {
                d.insert_temp(request, revision);
                if let Some(slot) = preview_pick(&ready, last, seed) {
                    d.insert_temp(slot_id, slot);
                } else {
                    d.remove::<usize>(slot_id);
                }
            });
        }
        let frame = if hover > 0.0 || hovered {
            ui.data(|d| d.get_temp::<usize>(slot_id))
                .and_then(|slot| self.frame_texture(ui.ctx(), item, slot))
        } else {
            None
        };
        let reveal = ctl::motion(ui.ctx(), key.with("fade"), active && frame.is_some(), 0.15);
        if let Some(frame) = frame
            && reveal > 0.0
        {
            image_cover_at(ui, &frame, art, 0, reveal, vec2(0.5, 0.35));
        }
    }

    fn card(&mut self, ui: &mut Ui, item: &Item, width: f32, poster: bool, row: &str) {
        let resume = row == "Seguir viendo";
        let height = if resume {
            resume_height(width)
        } else if poster {
            width * 1.5
        } else {
            width * 9. / 16.
        };
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, height + if resume { 8. } else { 56. }),
            Sense::hover(),
        );
        if !ui
            .clip_rect()
            .expand2(rect.size() + Vec2::splat(24.))
            .intersects(rect)
        {
            return;
        }
        let (title, metadata) = card_copy(item);
        let title_galley = (!resume).then(|| {
            paragraph(
                ui,
                title,
                width,
                16.,
                text_color(),
                if poster { 2 } else { 1 },
            )
        });
        let hit = Rect::from_min_size(
            rect.min,
            vec2(
                width,
                title_galley
                    .as_ref()
                    .map_or(height + 4., |g| height + 18. + g.size().y),
            ),
        );
        let menu_was_open = Popup::is_any_open(ui.ctx());
        let response = ui
            .interact(hit, ui.id().with(("card", row, &item.id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                if resume {
                    let time = resume_time(item).unwrap_or_default();
                    format!(
                        "Reproducir {}",
                        [title, metadata.as_str(), time.as_str()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                } else if metadata.is_empty() {
                    title.to_owned()
                } else {
                    format!("{title}, {metadata}")
                },
            )
        });
        if ui.is_rect_visible(rect) {
            let hover = ctl::motion(
                ui.ctx(),
                response.id.with("art-hover"),
                response.hovered() || response.has_focus(),
                0.15,
            );
            let lift = if resume || ctl::reduced(ui.ctx()) {
                0.0
            } else {
                hover * 3.0
            };
            let image_rect =
                Rect::from_min_size(rect.min + vec2(0.0, 4.0 - lift), vec2(width, height));
            let image_rect = image_rect.round_to_pixels(ui.painter().pixels_per_point());
            let radius = if resume { 0 } else { 12 };
            let catalog = if resume { self.catalog.clone() } else { None };
            let cover = catalog
                .as_ref()
                .map_or(item, |lib| self.library_index.resume_cover(lib, item));
            let kind = if poster {
                "Primary"
            } else if resume && cover.kind == "Episode" {
                "Backdrop"
            } else {
                cover.art_kind()
            };
            let width_px = width.ceil() as u32;
            let mut active_kind = kind;
            let mut texture = self.artwork(ui.ctx(), cover, kind, width_px);
            if resume
                && cover.kind != "Episode"
                && texture.is_none()
                && self.artwork_failed(cover, kind)
            {
                for fallback in ["Thumb", "Primary"] {
                    if fallback == kind || !cover.image_tags.contains_key(fallback) {
                        continue;
                    }
                    active_kind = fallback;
                    texture = self.artwork(ui.ctx(), cover, fallback, width_px);
                    if texture.is_some() || !self.artwork_failed(cover, fallback) {
                        break;
                    }
                }
            }
            if let Some(texture) = texture {
                let alpha = self.image_alpha(ui.ctx(), &texture);
                if alpha < 1. {
                    skeleton(ui, image_rect, radius, false);
                }
                let focus_y = if resume { 0.32 } else { 0.5 };
                paint_cover(
                    ui.painter(),
                    &texture,
                    image_rect,
                    radius,
                    alpha,
                    vec2(0.5, focus_y),
                );
            } else {
                self.placeholder(ui, cover, active_kind, width_px, image_rect, radius);
            }
            if resume {
                self.resume_preview(ui, item, &response, image_rect, hover);
                resume_caption(ui, image_rect, item, title, &metadata);
                if hover > 0. {
                    let center = image_rect.left_top() + vec2(28., 26.);
                    ui.painter().circle_filled(
                        center,
                        16.,
                        Color32::from_black_alpha((155. * hover) as u8),
                    );
                    ctl::icon(
                        ui.painter(),
                        Rect::from_center_size(center, Vec2::splat(18.)),
                        Icon::Play,
                        Color32::WHITE.gamma_multiply(hover),
                    );
                }
                // Artwork arriving asynchronously changes layout auto-ids. Anchor the
                // menu to its source row and item for the whole interaction.
                let mut menu_ui = ui.new_child(UiBuilder::new().id(response.id.with("menu")));
                let center = image_rect.right_top() + vec2(-26., 26.);
                ui.painter()
                    .circle_filled(center, 15., Color32::from_black_alpha(138));
                let more = ctl::icon_button(
                    &mut menu_ui,
                    Rect::from_center_size(center, Vec2::splat(42.)),
                    Icon::More,
                    &format!("Opciones de {title}"),
                    false,
                );
                Popup::menu(&more)
                    .id(response.id.with("resume-options"))
                    .width(264.)
                    .frame(ctl::menu_frame())
                    .show(|ui| {
                        let options = [
                            ("Ver ficha".into(), false),
                            ("Quitar de Seguir viendo".into(), false),
                        ];
                        if let Some(index) = ctl::menu_choices(ui, "resume-actions", &options) {
                            ui.close();
                            if index == 0 {
                                self.open_detail(ui.ctx(), &item.id);
                            } else {
                                self.hide_resume(item);
                            }
                        }
                    });
            }
            if hover > 0.0 {
                ui.painter().rect_stroke(
                    image_rect.expand(2.0),
                    11,
                    Stroke::new(
                        1.5_f32,
                        if response.has_focus() {
                            focus()
                        } else {
                            Color32::from_white_alpha((125.0 * hover) as u8)
                        },
                    ),
                    StrokeKind::Outside,
                );
            }
            if let Some(title_galley) = title_galley {
                ui.painter().galley(
                    pos2(rect.left(), image_rect.bottom() + 10.),
                    title_galley,
                    text_color(),
                );
                if item.user_data.as_ref().is_some_and(|d| d.played) {
                    ui.painter().circle_filled(
                        image_rect.right_top() + vec2(-17.0, 17.0),
                        10.0,
                        text_color(),
                    );
                    ctl::icon(
                        ui.painter(),
                        Rect::from_center_size(
                            image_rect.right_top() + vec2(-17.0, 17.0),
                            vec2(15.0, 15.0),
                        ),
                        Icon::Check,
                        cinema(),
                    );
                } else if let Some(data) = &item.user_data
                    && data.playback_position_ticks > 0
                    && let Some(total) = item.run_time_ticks.filter(|n| *n > 0)
                {
                    let rail = Rect::from_min_size(
                        image_rect.left_bottom() + vec2(10.0, -10.0),
                        vec2(width - 20.0, 3.0),
                    );
                    ui.painter()
                        .rect_filled(rail, 2, Color32::from_black_alpha(100));
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            rail.min,
                            vec2(
                                rail.width()
                                    * (data.playback_position_ticks as f32 / total as f32)
                                        .clamp(0.0, 1.0),
                                3.0,
                            ),
                        ),
                        2,
                        ctl::palette().primary,
                    );
                }
            }
        }
        if response.clicked() && !menu_was_open {
            if resume {
                self.play(ui.ctx(), &item.id, true);
            } else {
                self.open_detail(ui.ctx(), &item.id);
            }
        }
    }
    fn browse(&mut self, ui: &mut Ui) {
        ui.add_space(122.0);
        if self.page == Page::Favorites {
            let resume = self.visible_resume();
            self.rail(ui, "Seguir viendo", &resume, false, Page::Favorites);
            if !resume.is_empty() {
                ui.add_space(26.0);
            }
        }
        let width = ui.available_width();
        let gutter = page_gutter(width);
        ui.scope_builder(
            UiBuilder::new().max_rect(Rect::from_min_max(
                ui.cursor().min + vec2(gutter, 0.0),
                pos2(ui.max_rect().right() - gutter, ui.max_rect().bottom()),
            )),
            |ui| {
                ui.heading(match self.page {
                    Page::Favorites => "Favoritos",
                    Page::Movies => "Películas",
                    Page::Series => "Series",
                    _ => "Buscar",
                });
                ui.add_space(16.0);
                let compact = width < 900.0;
                let draw_search = |this: &mut Self, ui: &mut Ui, w: f32| {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
                    let edit = ui.place(
                        r,
                        TextEdit::singleline(&mut this.search)
                            .id(Id::new("library-search"))
                            .margin(Margin {
                                left: 42,
                                right: 40,
                                top: 13,
                                bottom: 13,
                            })
                            .hint_text("Películas, series…"),
                    );
                    ctl::icon(
                        ui.painter(),
                        Rect::from_center_size(r.left_center() + vec2(22.0, 0.0), vec2(19.0, 19.0)),
                        Icon::Search,
                        muted(),
                    );
                    if ui
                        .ctx()
                        .data_mut(|d| d.remove_temp::<bool>(Id::new("focus-search")))
                        .unwrap_or(false)
                    {
                        edit.request_focus();
                    }
                    if !this.search.is_empty()
                        && ctl::icon_button(
                            ui,
                            Rect::from_center_size(
                                r.right_center() - vec2(21.0, 0.0),
                                vec2(40.0, 40.0),
                            ),
                            Icon::Close,
                            "Borrar búsqueda",
                            false,
                        )
                        .clicked()
                    {
                        this.search.clear();
                        edit.request_focus();
                    }
                };
                if compact && self.page == Page::Search {
                    draw_search(self, ui, ui.available_width());
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    if !compact && self.page == Page::Search {
                        draw_search(self, ui, (ui.available_width() - 420.0).clamp(220.0, 500.0));
                    }
                    let mut genres = vec![("Todos los géneros".into(), self.genre.is_empty())];
                    if let Some(catalog) = &self.catalog {
                        self.library_index.sync(catalog);
                        genres.extend(self.library_index.genres.iter().cloned().map(|g| {
                            let selected = self.genre == g;
                            (g, selected)
                        }));
                    }
                    let label = if self.genre.is_empty() {
                        "Todos los géneros"
                    } else {
                        &self.genre
                    };
                    if let Some(index) = ctl::picker(ui, "genre", label, 218.0, &genres) {
                        self.genre = if index == 0 {
                            String::new()
                        } else {
                            genres[index].0.clone()
                        };
                    }
                    let labels = ["Título", "Añadidas", "Año", "Valoración"];
                    let sorts = labels
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.to_string(), i == self.sort))
                        .collect::<Vec<_>>();
                    if let Some(index) = ctl::picker(ui, "sort", labels[self.sort], 160.0, &sorts) {
                        self.sort = index;
                    }
                });
                ui.add_space(22.0);
                let Some(catalog) = self.catalog.clone() else {
                    if !self.busy {
                        self.unavailable(ui);
                        return;
                    }
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 240.0), Sense::hover());
                    skeleton(ui, r, 12, !self.preferences.reduced_motion);
                    return;
                };
                let items = self.library_index.results(
                    &catalog,
                    self.page,
                    &self.search,
                    &self.genre,
                    self.sort,
                );
                if items.is_empty() {
                    ui.add_space(50.0);
                    ui.heading(
                        if self.page == Page::Favorites
                            && self.search.is_empty()
                            && self.genre.is_empty()
                        {
                            "Tus favoritos, aquí"
                        } else {
                            "No hay coincidencias"
                        },
                    );
                    ui.label(
                        if self.page == Page::Favorites
                            && self.search.is_empty()
                            && self.genre.is_empty()
                        {
                            "Guarda películas y series desde su ficha para encontrarlas fácilmente."
                        } else {
                            "Prueba otro título o elimina un filtro."
                        },
                    );
                    if !self.search.is_empty() || !self.genre.is_empty() {
                        ui.add_space(12.0);
                        let (r, _) = ui.allocate_exact_size(vec2(180.0, 44.0), Sense::hover());
                        if action(ui, r, "Quitar filtros", false).clicked() {
                            self.search.clear();
                            self.genre.clear();
                        }
                    }
                }
                let columns = ((ui.available_width() + 20.0) / 180.0).floor().max(2.0) as usize;
                let card_width =
                    (ui.available_width() - 20.0 * (columns - 1) as f32) / columns as f32;
                let row_height = card_width * 1.5 + 56.0;
                let visible = ui.clip_rect().expand(row_height + 24.0);
                for row in items.chunks(columns) {
                    if ui.cursor().top() + row_height < visible.top()
                        || ui.cursor().top() > visible.bottom()
                    {
                        ui.allocate_space(vec2(ui.available_width(), row_height));
                        ui.add_space(22.0);
                        continue;
                    }
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 20.0;
                        for &i in row {
                            self.card(ui, &catalog.items[i], card_width, true, "grid");
                        }
                    });
                    ui.add_space(22.0);
                }
            },
        );
    }
    /// One shelf per season, opened at the episode the person continues with:
    /// what is already watched waits to the left, what follows to the right.
    fn episodes_ui(&mut self, ui: &mut Ui) {
        // Season -> (watched, total)
        let mut seasons = BTreeMap::<u32, (usize, usize)>::new();
        for episode in &self.episodes {
            let count = seasons
                .entry(episode.parent_index_number.unwrap_or(0))
                .or_default();
            count.0 += usize::from(episode.user_data.as_ref().is_some_and(|d| d.played));
            count.1 += 1;
        }
        let progress = |(watched, total): (usize, usize)| match (watched, total) {
            (0, 1) => "1 episodio".to_owned(),
            (0, total) => format!("{total} episodios"),
            (watched, total) if watched == total => "Vista".to_owned(),
            (watched, total) => format!("{watched} de {total} vistos"),
        };
        let current = seasons.get(&self.season).copied().unwrap_or_default();
        let next_season = seasons
            .keys()
            .copied()
            .find(|s| *s > self.season && self.season > 0);
        let width = ui.available_width();
        let gutter = page_gutter(width);
        let (columns, card) = episode_columns(width);
        let stride = card + EPISODE_GAP;
        let picture_height = card * 9.0 / 16.0;
        let cards = current.1 + usize::from(next_season.is_some());
        let limit = (2.0 * gutter + cards as f32 * stride - EPISODE_GAP - width.round()).max(0.0);
        // Resizing the window keeps the same episode at the edge.
        let stride_id = Id::new("episode-stride");
        let before = ui.ctx().data(|d| d.get_temp::<f32>(stride_id));
        if before != Some(stride) {
            ui.ctx().data_mut(|d| d.insert_temp(stride_id, stride));
            if let Some(before) = before {
                self.rail_targets.remove(EPISODE_RAIL);
                if let Some(offset) = self.rail_offsets.get_mut(EPISODE_RAIL) {
                    *offset = (*offset / before).round() * stride;
                }
            }
        }
        if let Some(index) = self.episode_jump.take() {
            self.rail_targets.remove(EPISODE_RAIL);
            self.rail_offsets
                .insert(EPISODE_RAIL.into(), (index as f32 * stride).min(limit));
        }
        let heading_target = self
            .rail_targets
            .get(EPISODE_RAIL)
            .or_else(|| self.rail_offsets.get(EPISODE_RAIL))
            .copied()
            .unwrap_or(0.0)
            .min(limit);

        let (heading, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
        let heading = Rect::from_min_max(
            heading.min + vec2(gutter, 0.0),
            heading.max - vec2(gutter, 0.0),
        );
        let arrows = !self.busy && limit > 0.5;
        ui.scope_builder(UiBuilder::new().max_rect(heading), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if seasons.len() > 1 {
                    let options: Vec<_> = seasons
                        .iter()
                        .map(|(season, count)| {
                            (
                                season_name(*season),
                                progress(*count),
                                *season == self.season,
                            )
                        })
                        .collect();
                    if let Some(index) = ctl::picker_detailed(
                        ui,
                        "season",
                        &season_name(self.season),
                        196.0,
                        &options,
                    ) && let Some(season) = seasons.keys().nth(index)
                    {
                        self.open_season(*season);
                    }
                } else {
                    let (rect, _) = ui.allocate_exact_size(vec2(122.0, 44.0), Sense::hover());
                    ui.painter().text(
                        rect.left_center(),
                        Align2::LEFT_CENTER,
                        "Episodios",
                        ctl::bold(24.0),
                        text_color(),
                    );
                }
                if self.busy {
                    return;
                }
                let (rect, _) = ui.allocate_exact_size(vec2(136.0, 44.0), Sense::hover());
                ui.painter().text(
                    rect.left_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    progress(current),
                    FontId::proportional(15.0),
                    muted(),
                );
                // Long seasons: jump straight to a stretch of real episode numbers.
                let pages = current.1.div_ceil(EPISODES_PER_PAGE);
                if pages < 2 {
                    return;
                }
                let numbers = self.season_numbers();
                // The stretch in view; at the very end, the last one.
                let page = if heading_target >= limit - 0.5 {
                    pages - 1
                } else {
                    ((heading_target / stride).round() as usize / EPISODES_PER_PAGE).min(pages - 1)
                };
                let mut chosen = None;
                if pages <= 6 && heading.width() >= 460.0 + 84.0 * pages as f32 {
                    for index in 0..pages {
                        let (rect, _) = ui.allocate_exact_size(vec2(76.0, 44.0), Sense::hover());
                        let selected = index == page;
                        let label = page_range(&numbers, index);
                        let style = if selected {
                            ButtonStyle::Soft
                        } else {
                            ButtonStyle::Quiet
                        };
                        let response = ctl::button(ui, rect, &label, None, style);
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                selected,
                                format!("Ir a los episodios {label}"),
                            )
                        });
                        if response.clicked() {
                            chosen = Some(index);
                        }
                    }
                } else if heading.width() >= 620.0 {
                    let options: Vec<_> = (0..pages)
                        .map(|index| (page_range(&numbers, index), index == page))
                        .collect();
                    let label = page_range(&numbers, page);
                    chosen = ctl::picker(ui, "episode-range", &label, 120.0, &options);
                }
                if let Some(index) = chosen {
                    let target = ((index * EPISODES_PER_PAGE) as f32 * stride).min(limit);
                    // Arrive from one screen away: no covers are requested for
                    // the dozens of episodes in between.
                    let near = heading_target.clamp(target - width, target + width);
                    self.rail_offsets
                        .insert(EPISODE_RAIL.into(), near.clamp(0.0, limit));
                    self.rail_targets.insert(EPISODE_RAIL.into(), target);
                }
            });
        });
        if arrows {
            for (direction, x, glyph, label) in [
                (-1.0, heading.right() - 90.0, Icon::Back, "Anteriores"),
                (1.0, heading.right() - 44.0, Icon::Forward, "Siguientes"),
            ] {
                let enabled = if direction < 0.0 {
                    heading_target > 0.5
                } else {
                    heading_target < limit - 0.5
                };
                let rect = Rect::from_min_size(pos2(x, heading.top()), Vec2::splat(44.0));
                let mut arrow_ui = ui.new_child(
                    UiBuilder::new()
                        .id_salt((EPISODE_RAIL, direction as i32))
                        .max_rect(rect),
                );
                if !enabled {
                    arrow_ui.disable();
                }
                if ctl::icon_button(&mut arrow_ui, rect, glyph, label, false).clicked() {
                    // Always land on a whole card.
                    let index = (heading_target / stride).round() + direction * columns;
                    self.rail_targets
                        .insert(EPISODE_RAIL.into(), (index * stride).clamp(0.0, limit));
                }
            }
        }
        ui.add_space(18.0);

        if self.busy {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = EPISODE_GAP;
                ui.add_space(gutter - EPISODE_GAP);
                for _ in 0..columns as usize {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(card, picture_height + EPISODE_TEXT),
                        Sense::hover(),
                    );
                    let still = !self.preferences.reduced_motion;
                    skeleton(
                        ui,
                        Rect::from_min_size(r.min, vec2(card, picture_height)),
                        12,
                        still,
                    );
                    skeleton(
                        ui,
                        Rect::from_min_size(
                            r.min + vec2(0.0, picture_height + 16.0),
                            vec2(card * 0.7, 18.0),
                        ),
                        5,
                        still,
                    );
                }
            });
            return;
        }

        if let Some(target) = self.rail_targets.get(EPISODE_RAIL).copied() {
            let offset = self.rail_offsets.entry(EPISODE_RAIL.into()).or_default();
            *offset = if self.preferences.reduced_motion {
                target
            } else {
                let step = ui.input(|i| i.stable_dt).min(0.05);
                *offset + (target - *offset) * (1.0 - (-step * 14.0).exp())
            };
            if (target - *offset).abs() < 0.5 {
                *offset = target;
                self.rail_targets.remove(EPISODE_RAIL);
            } else {
                ui.ctx().request_repaint();
            }
        }
        let episodes: Vec<Item> = self
            .episodes
            .iter()
            .filter(|e| e.parent_index_number.unwrap_or(0) == self.season)
            .cloned()
            .collect();
        // Nothing is «next» in a series nobody has started.
        let next = self
            .next_episode_for_series()
            .filter(|(_, started)| *started)
            .map(|(e, _)| e.id);
        let offset = *self.rail_offsets.get(EPISODE_RAIL).unwrap_or(&0.0);
        let output = ScrollArea::horizontal()
            .id_salt((EPISODE_RAIL, &self.requested_detail))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .horizontal_scroll_offset(offset.min(limit))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(gutter);
                    for (index, episode) in episodes.iter().enumerate() {
                        let is_next = next.as_ref() == Some(&episode.id);
                        let focused = self.episode_card(ui, episode, card, is_next, &episodes);
                        // Keyboard focus brings its card into view.
                        let left = index as f32 * stride;
                        if focused && (left < offset - 1.0 || left + stride > offset + width) {
                            let target = (left - stride).clamp(0.0, limit);
                            self.rail_targets.insert(EPISODE_RAIL.into(), target);
                        }
                        if index + 1 < cards {
                            ui.add_space(EPISODE_GAP);
                        }
                    }
                    if let Some(season) = next_season {
                        let (r, _) = ui.allocate_exact_size(
                            vec2(card, picture_height + EPISODE_TEXT),
                            Sense::hover(),
                        );
                        let tile = Rect::from_min_size(r.min, vec2(card, picture_height));
                        if ctl::button(
                            ui,
                            tile,
                            &season_name(season),
                            Some(Icon::Forward),
                            ButtonStyle::Soft,
                        )
                        .clicked()
                        {
                            self.open_season(season);
                        }
                    }
                    ui.add_space(gutter);
                });
            });
        if !self.rail_targets.contains_key(EPISODE_RAIL) && self.episode_jump.is_none() {
            self.rail_offsets
                .insert(EPISODE_RAIL.into(), output.state.offset.x);
        }
        // The shelf runs to both edges of the window and melts into them.
        let r = output.inner_rect;
        if output.state.offset.x > 1.0 {
            gradient(
                ui.painter(),
                Rect::from_min_size(r.min, vec2(gutter, r.height())),
                cinema(),
                Color32::TRANSPARENT,
                false,
            );
        }
        if output.state.offset.x + 1.0 < limit {
            gradient(
                ui.painter(),
                Rect::from_min_size(pos2(r.right() - gutter, r.top()), vec2(gutter, r.height())),
                Color32::TRANSPARENT,
                cinema(),
                false,
            );
        }
    }
    /// Changes season and lands on its first episode still to watch.
    fn open_season(&mut self, season: u32) {
        self.season = season;
        self.episode_jump = Some(
            self.episodes
                .iter()
                .filter(|e| e.parent_index_number.unwrap_or(0) == season)
                .position(|e| !e.user_data.as_ref().is_some_and(|d| d.played))
                .unwrap_or(0),
        );
    }
    /// The still plays, the text opens the details. Returns whether the card
    /// has just received keyboard focus.
    fn episode_card(
        &mut self,
        ui: &mut Ui,
        episode: &Item,
        width: f32,
        next: bool,
        season: &[Item],
    ) -> bool {
        let picture_height = width * 9.0 / 16.0;
        let (r, _) =
            ui.allocate_exact_size(vec2(width, picture_height + EPISODE_TEXT), Sense::hover());
        let picture = Rect::from_min_size(r.min, vec2(width, picture_height));
        let visible = ui.is_rect_visible(r);
        let response = ui
            .interact(
                picture,
                Id::new(("play-episode", &episode.id)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                format!("Reproducir {}", episode.name),
            )
        });
        let info = Rect::from_min_max(
            picture.left_bottom() + vec2(0.0, 6.0),
            r.max - vec2(40.0, 0.0),
        );
        let link = ui
            .interact(info, Id::new(("episode-info", &episode.id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        link.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                format!("Ver ficha de {}", episode.name),
            )
        });
        let focused = response.gained_focus() || link.gained_focus();
        if !visible {
            // The next screenful gets its covers ready before it is asked for.
            let near = ui.clip_rect().expand2(vec2(ui.clip_rect().width(), 0.0));
            if near.intersects(r) && !self.rail_targets.contains_key(EPISODE_RAIL) {
                self.artwork(ui.ctx(), episode, "Primary", width.ceil() as u32);
            }
            return focused;
        }
        if let Some(texture) = self.artwork(ui.ctx(), episode, "Primary", width.ceil() as u32) {
            let alpha = self.image_alpha(ui.ctx(), &texture);
            image_cover(ui, &texture, picture, 12, alpha);
        } else {
            self.placeholder(ui, episode, "Primary", width.ceil() as u32, picture, 12);
        }
        let hover = ctl::motion(
            ui.ctx(),
            response.id.with("episode-hover"),
            response.hovered() || response.has_focus(),
            0.12,
        );
        if hover > 0.0 {
            let ring = if response.has_focus() {
                focus()
            } else {
                Color32::from_white_alpha((200.0 * hover) as u8)
            };
            ui.painter().rect_stroke(
                picture.expand(3.0),
                15,
                Stroke::new(2.0_f32, ring),
                StrokeKind::Inside,
            );
            ui.painter().circle_filled(
                picture.center(),
                24.0,
                Color32::from_black_alpha((175.0 * hover) as u8),
            );
            ctl::icon(
                ui.painter(),
                Rect::from_center_size(picture.center(), Vec2::splat(24.0)),
                Icon::Play,
                text_color().gamma_multiply(hover),
            );
        }
        episode_state(ui, episode, picture, next);
        let watched = episode.user_data.as_ref().is_some_and(|d| d.played);
        let top = picture.left_bottom() + vec2(0.0, 12.0);
        text(ui.painter(), top, episode_caption(episode), 13.0, muted());
        let over = ctl::motion(ui.ctx(), link.id.with("hover"), link.hovered(), 0.12);
        let color = if watched { muted() } else { text_color() }.lerp_to_gamma(text_color(), over);
        let name = paragraph(ui, &episode.name, width - 16.0, 16.0, color, 2);
        ui.painter().galley(top + vec2(0.0, 20.0), name, color);
        if link.has_focus() {
            ui.painter()
                .rect_stroke(info, 8, Stroke::new(1.5_f32, focus()), StrokeKind::Inside);
        }
        if self.episode_menu(ui, episode, picture, season) {
            return focused;
        }
        if link.clicked() {
            self.open_detail(ui.ctx(), &episode.id);
        } else if response.clicked() {
            self.play(ui.ctx(), &episode.id, true);
        }
        focused
    }
    fn season_numbers(&self) -> Vec<Option<u32>> {
        self.episodes
            .iter()
            .filter(|e| e.parent_index_number.unwrap_or(0) == self.season)
            .map(|e| e.index_number)
            .collect()
    }
    /// The card's secondary actions. Returns whether the menu is open, so the
    /// click that closes it never plays or opens what lies underneath.
    fn episode_menu(
        &mut self,
        ui: &mut Ui,
        episode: &Item,
        picture: Rect,
        season: &[Item],
    ) -> bool {
        let id = Id::new(("episode-menu", &episode.id));
        let popup = id.with("options");
        let was_open = Popup::is_id_open(ui.ctx(), popup);
        let mut menu_ui = ui.new_child(UiBuilder::new().id(id));
        let more = ctl::icon_button(
            &mut menu_ui,
            Rect::from_center_size(
                picture.right_bottom() + vec2(-16.0, 20.0),
                Vec2::splat(36.0),
            ),
            Icon::More,
            &format!("Opciones de {}", episode.name),
            false,
        );
        let watched = episode.user_data.as_ref().is_some_and(|d| d.played);
        let position = season.iter().position(|e| e.id == episode.id).unwrap_or(0);
        let pending: Vec<Item> = season[..=position]
            .iter()
            .filter(|e| !e.user_data.as_ref().is_some_and(|d| d.played))
            .cloned()
            .collect();
        Popup::menu(&more)
            .id(popup)
            .width(290.)
            .frame(ctl::menu_frame())
            .show(|ui| {
                let mut options = vec![
                    ("Ver ficha".to_owned(), false),
                    (
                        if watched {
                            "Marcar como no visto"
                        } else {
                            "Marcar como visto"
                        }
                        .to_owned(),
                        false,
                    ),
                ];
                if pending.iter().any(|e| e.id != episode.id) {
                    options.push(("Marcar vistos hasta este".to_owned(), false));
                }
                if let Some(index) = ctl::menu_choices(ui, "episode-actions", &options) {
                    ui.close();
                    match index {
                        0 => self.open_detail(ui.ctx(), &episode.id),
                        1 => self.set_watched(std::slice::from_ref(episode), !watched),
                        _ => self.set_watched(&pending, true),
                    }
                }
            });
        was_open || more.clicked()
    }

    fn detail_ui(&mut self, ui: &mut Ui) {
        let Some(item) = self.detail.clone() else {
            self.library_skeleton(ui);
            return;
        };
        let width = ui.available_width();
        let viewport = ui.ctx().content_rect().height();
        let series = item.kind == "Series";
        let episode = item.kind == "Episode";
        let wide_art = episode || has_wide_art(&item);
        // The stage takes most of the screen; everything sits on it, bottom-left.
        let height = if series {
            series_stage(viewport, width)
        } else {
            (viewport * 0.88).clamp(520.0, (width / 1.55).max(560.0))
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let stage_width =
            ((ui.ctx().content_rect().width().max(1280.0) / 320.0).ceil() * 320.0) as u32;
        let gutter = page_gutter(width);
        if wide_art {
            if let Some(texture) = self.artwork(ui.ctx(), &item, item.art_kind(), stage_width) {
                backdrop(ui, &texture, rect, self.image_alpha(ui.ctx(), &texture));
            } else {
                self.placeholder(ui, &item, item.art_kind(), stage_width, rect, 0);
            }
        } else if let Some(poster) = self.artwork(ui.ctx(), &item, "Primary", 700) {
            // Poster-only titles: the poster's own colour field fills the stage
            // and the poster stands intact on the right.
            if let Some(field) = self
                .images
                .get(&poster.name())
                .and_then(|slot| slot.ambient.clone())
            {
                backdrop(ui, &field, rect, 0.8);
            }
            let size = poster.size_vec2();
            let scale = (height * 0.62 / size.y).min(width * 0.26 / size.x);
            let frame = Rect::from_min_size(
                pos2(
                    rect.right() - gutter - (width * 0.06).min(110.0) - size.x * scale,
                    rect.top() + height * 0.2,
                ),
                size * scale,
            );
            ui.painter().add(
                egui::epaint::Shadow {
                    offset: [0, 18],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(150),
                }
                .as_shape(frame, 12),
            );
            image_cover(ui, &poster, frame, 12, self.image_alpha(ui.ctx(), &poster));
        }
        // Solid behind the copy, then a soft fall-off: a straight ramp turns
        // bright artwork into a flat grey veil.
        shade(
            ui.painter(),
            Rect::from_min_size(rect.min, vec2(width * 0.74, height)),
            0.94,
            false,
        );
        shade(
            ui.painter(),
            Rect::from_min_max(rect.min + vec2(0.0, height * 0.5), rect.max),
            1.0,
            true,
        );
        if action(
            ui,
            Rect::from_min_size(rect.min + vec2(gutter, 100.0), vec2(110.0, 40.0)),
            "‹  Volver",
            false,
        )
        .clicked()
        {
            self.page = self.previous;
        }

        if episode
            && let Some(id) = item.series_id.as_deref().filter(|s| !s.is_empty())
            && action(
                ui,
                Rect::from_min_size(rect.min + vec2(gutter + 122., 100.), vec2(150., 40.)),
                "Ir a la serie",
                false,
            )
            .clicked()
        {
            self.open_detail(ui.ctx(), id);
            return;
        }

        // Layout from the bottom up, so long or short texts never overlap.
        let content_width = (width * 0.46).clamp(340.0, 640.0);
        let mut y = rect.bottom() - if series { 24.0 } else { 56.0 };
        let actions_top = y - 52.0;
        y = actions_top - 22.0;
        let user_data = item.user_data.clone().unwrap_or_default();
        let resume = !series && user_data.playback_position_ticks > 0 && !user_data.played;
        let progress = item
            .run_time_ticks
            .filter(|t| *t > 0 && resume)
            .map(|total| {
                let done = user_data.playback_position_ticks as f64 / total as f64;
                let left =
                    (total.saturating_sub(user_data.playback_position_ticks)) as f64 / 1e7 / 60.0;
                (done.clamp(0.0, 1.0) as f32, left.ceil() as u64)
            });
        if let Some((done, left)) = progress {
            let bar = Rect::from_min_size(pos2(rect.left() + gutter, y - 4.0), vec2(220.0, 4.0));
            ui.painter()
                .rect_filled(bar, 2, Color32::from_white_alpha(46));
            ui.painter().rect_filled(
                Rect::from_min_size(bar.min, vec2(bar.width() * done, 4.0)),
                2,
                ctl::palette().primary,
            );
            text(
                ui.painter(),
                bar.right_top() + vec2(14.0, -8.0),
                if left >= 60 {
                    format!("Quedan {} h {:02} min", left / 60, left % 60)
                } else if left == 1 {
                    "Queda 1 min".into()
                } else {
                    format!("Quedan {left} min")
                },
                13.0,
                text_color(),
            );
            y -= 30.0;
        }
        let overview = item.overview.clone().unwrap_or_default();
        let synopsis = paragraph(
            ui,
            overview.trim(),
            content_width,
            17.0,
            text_color().gamma_multiply(0.92),
            if height < if series { 500.0 } else { 590.0 } {
                2
            } else if height < 660.0 {
                3
            } else {
                4
            },
        );
        let truncated = synopsis.elided;
        // A series keeps it beside the other actions, to leave room for the art.
        if truncated && !series {
            let more = Rect::from_min_size(
                pos2(rect.left() + gutter - 10.0, y - 30.0),
                vec2(110.0, 32.0),
            );
            if ctl::button(ui, more, "Leer más", None, ButtonStyle::Quiet).clicked() {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new(("synopsis", &item.id)), true));
            }
            y -= 38.0;
        }
        if !overview.trim().is_empty() {
            y -= synopsis.size().y;
            ui.painter()
                .galley(pos2(rect.left() + gutter, y), synopsis, text_color());
            y -= 18.0;
        }
        let genres = item.display_genres();
        if !genres.is_empty() && !episode && !(series && height < 500.0) {
            y -= 23.;
            let labels = genres
                .into_iter()
                .take(3)
                .collect::<Vec<_>>()
                .join("   ·   ");
            let line = paragraph(ui, &labels, content_width, 14., muted(), 1);
            ui.painter()
                .galley(pos2(rect.left() + gutter, y), line, muted());
        }
        let facts = detail_facts(&item, &self.episodes);
        let facts = paragraph(ui, &facts, content_width, 14., text_color(), 2);
        y -= facts.size().y + 4.;
        ui.painter()
            .galley(pos2(rect.left() + gutter, y), facts, text_color());
        y -= 18.;
        if !episode && let Some(logo) = self.artwork(ui.ctx(), &item, "Logo", 800) {
            let size = logo.size_vec2();
            // Never reach the back button: shrink the logo into the free space.
            let room = (y - (rect.top() + 100.0 + 40.0 + 28.0)).clamp(48.0, 130.0);
            let scale = ((if series { 380.0_f32 } else { 460.0 }).min(content_width) / size.x)
                .min(room / size.y);
            let r =
                Rect::from_min_size(pos2(rect.left() + gutter, y - size.y * scale), size * scale);
            title_logo(ui, &logo, r, self.image_alpha(ui.ctx(), &logo));
        } else {
            let room = y - rect.top() - 150. - if episode { 30. } else { 0. };
            let size = if room < 86. {
                27.
            } else if episode {
                36.
            } else {
                42.
            };
            let galley = paragraph(
                ui,
                &item.name,
                content_width,
                size,
                text_color(),
                if room < 64. { 1 } else { 2 },
            );
            y -= galley.size().y;
            ui.painter()
                .galley(pos2(rect.left() + gutter, y), galley, text_color());
            if episode {
                let context = paragraph(
                    ui,
                    &episode_heading(&item),
                    content_width,
                    16.,
                    ctl::palette().primary,
                    1,
                );
                ui.painter().galley(
                    pos2(rect.left() + gutter, y - context.size().y - 10.),
                    context,
                    ctl::palette().primary,
                );
            }
        }

        // Actions: play (or the next episode of a series), restart, favourite, images.
        let mut x = rect.left() + gutter;
        let next_episode = series.then(|| self.next_episode_for_series()).flatten();
        self.other_sources_button(
            ui,
            Rect::from_min_size(
                pos2(rect.right() - gutter - 164., rect.top() + 100.),
                vec2(164., 40.),
            ),
            &item,
            next_episode.as_ref().map(|(ep, _)| ep),
        );
        let primary_label = if series {
            next_episode.as_ref().map(|(episode, started)| {
                let number = episode.index_number.unwrap_or(0);
                let code = match episode.parent_index_number.unwrap_or(0) {
                    0 => format!("especial {number}"),
                    season => format!("T{season} · E{number}"),
                };
                if *started {
                    format!("▶  Continuar {code}")
                } else {
                    format!("▶  Empezar {code}")
                }
            })
        } else {
            Some(if resume {
                "▶  Continuar".to_owned()
            } else {
                "▶  Reproducir".to_owned()
            })
        };
        if let Some(label) = primary_label {
            let w = (label.chars().count() as f32 * 9.0 + 56.0).max(200.0);
            if action(
                ui,
                Rect::from_min_size(pos2(x, actions_top), vec2(w, 52.0)),
                &label,
                true,
            )
            .clicked()
            {
                match &next_episode {
                    Some((episode, _)) => self.play(ui.ctx(), &episode.id, true),
                    None => self.play(ui.ctx(), &item.id, true),
                }
            }
            x += w + 14.0;
        }
        if resume {
            if action(
                ui,
                Rect::from_min_size(pos2(x, actions_top), vec2(190.0, 52.0)),
                "Desde el principio",
                false,
            )
            .clicked()
            {
                self.play(ui.ctx(), &item.id, false);
            }
            x += 204.0;
        }
        let favorite = user_data.is_favorite;
        if series && truncated {
            if ctl::icon_button(
                ui,
                Rect::from_min_size(pos2(x, actions_top), Vec2::splat(52.0)),
                Icon::Info,
                "Leer la sinopsis completa",
                false,
            )
            .clicked()
            {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new(("synopsis", &item.id)), true));
            }
            x += 64.0;
        }
        ui.scope(|ui| {
            if ctl::icon_button(
                ui,
                Rect::from_min_size(pos2(x, actions_top), Vec2::splat(52.0)),
                Icon::Heart,
                if favorite {
                    "Quitar de favoritos"
                } else {
                    "Añadir a favoritos"
                },
                favorite,
            )
            .clicked()
            {
                self.toggle_favorite(ui.ctx(), item.clone());
            }
            if self.has_artwork_choices(&item.id)
                && ctl::icon_button(
                    ui,
                    Rect::from_min_size(pos2(x + 64.0, actions_top), Vec2::splat(52.0)),
                    Icon::Picture,
                    "Cambiar imágenes",
                    false,
                )
                .clicked()
            {
                self.open_artwork_picker(&item.id, 0);
            }
        });

        // Full synopsis in a dialog, only when it does not fit on the stage.
        let open_id = Id::new(("synopsis", &item.id));
        if ui
            .ctx()
            .data(|d| d.get_temp::<bool>(open_id))
            .unwrap_or(false)
        {
            let close = ctl::dialog(ui.ctx(), "synopsis", &item.name, 640.0, |ui| {
                ui.label(RichText::new(overview.trim()).size(16.0));
            });
            if close {
                ui.ctx().data_mut(|d| d.remove::<bool>(open_id));
            }
        }

        if series {
            ui.add_space(8.0);
            ui.scope_builder(
                UiBuilder::new().max_rect(Rect::from_min_max(
                    ui.cursor().min,
                    ui.max_rect().right_bottom(),
                )),
                |ui| self.episodes_ui(ui),
            );
        }
    }
    /// The episode a series continues with, else its first one. `true` when the
    /// series was started. `None` once everything has been watched.
    pub(super) fn next_episode_for_series(&self) -> Option<(Item, bool)> {
        let all: Vec<&Item> = self.episodes.iter().collect();
        let scope = self.profile_key(&self.preferences.local_profile);
        if let Some((next, _)) = history::next_up(&all, &self.preferences, &scope) {
            return Some((next.clone(), true));
        }
        let first = all
            .iter()
            .find(|e| e.parent_index_number.unwrap_or(0) > 0)
            .or(all.first())?;
        let started = all
            .iter()
            .any(|e| e.user_data.as_ref().is_some_and(|d| d.played));
        (!started).then(|| ((*first).clone(), false))
    }
    fn settings(&mut self, ui: &mut Ui) {
        ui.add_space(100.0);
        let width = ui.available_width();
        let inset = ((width - 800.0) / 2.0).max(32.0);
        let area = Rect::from_min_max(
            ui.cursor().min + vec2(inset, 0.0),
            pos2(ui.max_rect().right() - inset, ui.max_rect().bottom()),
        );
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.heading("Ajustes");
            ui.add_space(14.0);
            self.profile_settings_ui(ui);
            self.connections_ui(ui);
            let providers: Vec<_> = self
                .metadata
                .settings
                .providers
                .iter()
                .filter(|e| self.metadata.settings.active(e.provider))
                .map(|e| e.provider.name())
                .collect();
            let theme_name = ctl::THEMES
                .iter()
                .find(|t| t.0 == ctl::theme_id())
                .map_or("Cine", |t| t.1);
            let rows = [
                (
                    Dialog::Appearance,
                    "Apariencia",
                    format!("Tema {theme_name}"),
                ),
                (
                    Dialog::Experience,
                    "Reproducción y movimiento",
                    format!(
                        "Movimiento {} · avance {}",
                        if self.preferences.reduced_motion {
                            "reducido"
                        } else {
                            "completo"
                        },
                        if self.auto_next {
                            "automático"
                        } else {
                            "manual"
                        }
                    ),
                ),
                (
                    Dialog::Metadata,
                    "Imágenes y fichas",
                    if providers.is_empty() {
                        "Sin proveedores activos".into()
                    } else {
                        providers.join(" · ")
                    },
                ),
                (Dialog::Addons, "Complementos", self.addons_summary()),
                (Dialog::Updates, "Actualizaciones", self.update_summary()),
                (
                    Dialog::Advanced,
                    "Más opciones",
                    "Abrir un vídeo y servicios locales".into(),
                ),
            ];
            let columns = if ui.available_width() >= 700.0 { 2 } else { 1 };
            ui.spacing_mut().item_spacing.x = 16.;
            for row in rows.chunks(columns) {
                ui.columns(columns, |cols| {
                    for (col, (dialog, title, summary)) in cols.iter_mut().zip(row) {
                        if settings_row(col, title, summary, self.settings_dialog == Some(*dialog))
                        {
                            self.settings_dialog = Some(*dialog);
                        }
                    }
                });
            }
        });
    }
}

fn settings_row(ui: &mut Ui, title: &str, summary: &str, open: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let row = r.shrink2(vec2(0.0, 3.0));
    let response = ui
        .interact(row, Id::new(("settings-row", title)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, format!("{title}. {summary}"))
    });
    let hover = ctl::motion(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() || response.has_focus() || open,
        0.16,
    );
    ui.painter().rect_filled(
        row,
        14,
        Color32::from_white_alpha((7.0 + hover * 9.0) as u8),
    );
    text(
        ui.painter(),
        row.left_top() + vec2(20.0, 13.0),
        title,
        17.0,
        text_color(),
    );
    let summary = paragraph(ui, summary, row.width() - 90.0, 13.0, muted(), 1);
    ui.painter()
        .galley(row.left_top() + vec2(20.0, 39.0), summary, muted());
    ctl::icon(
        ui.painter(),
        Rect::from_center_size(row.right_center() - vec2(28.0, 0.0), Vec2::splat(20.0)),
        Icon::Forward,
        muted(),
    );
    if response.has_focus() {
        ui.painter()
            .rect_stroke(row, 14, Stroke::new(2.0_f32, focus()), StrokeKind::Inside);
    }
    response.clicked()
}
