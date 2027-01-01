//! Small, dynamically loaded libmpv boundary. Video renders directly into the application's GL target.
use eframe::{
    egui,
    glow::{self, HasContext},
};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr,
};

type Handle = *mut c_void;
#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}
#[repr(C)]
struct GlInit {
    get_proc: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    context: *mut c_void,
}
#[repr(C)]
struct Fbo {
    id: c_int,
    width: c_int,
    height: c_int,
    format: c_int,
}
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}

struct Api {
    _library: libloading::Library,
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    get: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    command_async: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    destroy: unsafe extern "C" fn(Handle),
    render_create: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int,
    render_callback:
        unsafe extern "C" fn(Handle, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render: unsafe extern "C" fn(Handle, *mut Param) -> c_int,
    render_free: unsafe extern "C" fn(Handle),
}

impl Api {
    fn load() -> Result<Self, String> {
        let mut error = crate::platform::MPV_ERROR.to_owned();
        for path in crate::platform::mpv_candidates() {
            match Self::open(&path) {
                Ok(api) => return Ok(api),
                Err(message) => error = message,
            }
        }
        Err(error)
    }

    fn open(path: &Path) -> Result<Self, String> {
        // Resolve every symbol before creating a handle, and keep the library alive longer than all handles.
        unsafe {
            let dll = libloading::Library::new(path).map_err(|_| crate::platform::MPV_ERROR)?;
            macro_rules! symbol {
                ($name:literal) => {
                    *dll.get(concat!($name, "\0").as_bytes())
                        .map_err(|_| "La versión del motor de vídeo no es compatible.")?
                };
            }
            Ok(Self {
                create: symbol!("mpv_create"),
                initialize: symbol!("mpv_initialize"),
                option: symbol!("mpv_set_option_string"),
                set: symbol!("mpv_set_property_string"),
                get: symbol!("mpv_get_property_string"),
                free: symbol!("mpv_free"),
                command: symbol!("mpv_command"),
                command_async: symbol!("mpv_command_async"),
                wait: symbol!("mpv_wait_event"),
                destroy: symbol!("mpv_terminate_destroy"),
                render_create: symbol!("mpv_render_context_create"),
                render_callback: symbol!("mpv_render_context_set_update_callback"),
                render: symbol!("mpv_render_context_render"),
                render_free: symbol!("mpv_render_context_free"),
                _library: dll,
            })
        }
    }
}

#[derive(Clone)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub language: String,
    pub codec: String,
    pub channels: usize,
    pub selected: bool,
    /// Location of a subtitle stored apart from the video.
    pub file: Option<String>,
    /// Number of the track inside the file.
    pub number: u64,
}

pub struct Player {
    api: Api,
    handle: Handle,
    render: Handle,
    repaint: Box<egui::Context>,
    pub loaded: bool,
    pub error: Option<String>,
    pub ended: bool,
    /// Set when an external subtitle finishes loading, so an open menu refreshes.
    pub subtitles_changed: bool,
    pending_subtitles: VecDeque<(String, String, String)>,
    /// Identifies the current video in asynchronous replies.
    generation: u64,
}

// libmpv's client API is thread-safe. A Mutex protects access; GL operations are called only by eframe's render thread.
unsafe impl Send for Player {}

unsafe extern "C" fn request_frame(data: *mut c_void) {
    if !data.is_null() {
        unsafe {
            (&*data.cast::<egui::Context>()).request_repaint();
        }
    }
}
unsafe extern "C" fn resolve_gl(context: *mut c_void, name: *const c_char) -> *mut c_void {
    let resolver = unsafe { &*context.cast::<&dyn Fn(&CStr) -> *const c_void>() };
    resolver(unsafe { CStr::from_ptr(name) }).cast_mut()
}

impl Player {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        let api = Api::load()?;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("No se pudo iniciar el reproductor.".into());
        }
        let mut player = Self {
            api,
            handle,
            render: ptr::null_mut(),
            repaint: Box::new(cc.egui_ctx.clone()),
            loaded: false,
            error: None,
            ended: false,
            subtitles_changed: false,
            pending_subtitles: VecDeque::new(),
            generation: 0,
        };
        for (key, value) in [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("config", "no"),
            ("terminal", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("audio-display", "no"),
            ("background-color", "#000000"),
            ("demuxer-max-bytes", "134217728"),
            ("demuxer-max-back-bytes", "33554432"),
            ("cache", "yes"),
            ("network-timeout", "20"),
            // Megalodon pairs subtitle files itself, for local and remote videos.
            ("sub-auto", "no"),
        ] {
            let key = CString::new(key).unwrap();
            let value = CString::new(value).unwrap();
            unsafe {
                (player.api.option)(handle, key.as_ptr(), value.as_ptr());
            }
        }
        #[cfg(target_os = "linux")]
        if cc.gl.as_ref().is_some_and(|gl| {
            // SAFETY: eframe makes the GL context current for creation.
            let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
            crate::platform::software_renderer(&renderer)
        }) {
            // Mesa's software renderer can corrupt the intermediate FBO on
            // Wayland. A single pass keeps the same GL target and avoids it.
            unsafe {
                (player.api.option)(handle, c"gpu-dumb-mode".as_ptr(), c"yes".as_ptr());
            }
        }
        if unsafe { (player.api.initialize)(handle) } < 0 {
            return Err("No se pudo inicializar el motor de vídeo.".into());
        }
        let resolver = cc
            .get_proc_address
            .ok_or("La tarjeta gráfica no ofrece un contexto OpenGL compatible.")?;
        let mut init = GlInit {
            get_proc: resolve_gl,
            context: (&resolver as *const &dyn Fn(&CStr) -> *const c_void)
                .cast_mut()
                .cast(),
        };
        let mut params = [
            Param {
                kind: 1,
                data: c"opengl".as_ptr().cast_mut().cast(),
            },
            Param {
                kind: 2,
                data: (&mut init as *mut GlInit).cast(),
            },
            Param {
                kind: 0,
                data: ptr::null_mut(),
            },
        ];
        if unsafe { (player.api.render_create)(&mut player.render, handle, params.as_mut_ptr()) }
            < 0
        {
            return Err("No se pudo preparar la salida de vídeo acelerada.".into());
        }
        unsafe {
            (player.api.render_callback)(
                player.render,
                Some(request_frame),
                (&mut *player.repaint as *mut egui::Context).cast(),
            );
        }
        Ok(player)
    }

    /// Saves one frame of a video as JPEG, without a window or audio: a separate,
    /// short-lived mpv that seeks to `percent` of the video, writes the frame
    /// (at most 1280 px wide) and exits. Used for Seguir viendo previews.
    pub fn extract_frame(
        url: &str,
        headers: &str,
        percent: u32,
        out: &Path,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let api = Api::load()?;
        let folder = out
            .parent()
            .ok_or("Ruta de fotograma no válida.")?
            .join(format!(
                "tmp-{}",
                out.file_stem().unwrap_or_default().to_string_lossy()
            ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).map_err(|_| "No se pudo preparar el fotograma.")?;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("No se pudo iniciar mpv.".into());
        }
        let folder_text = folder.to_string_lossy().into_owned();
        let start = format!("{}%", percent.clamp(5, 90));
        let options: [(&str, &str); 16] = [
            ("config", "no"),
            ("terminal", "no"),
            ("vo", "image"),
            ("vo-image-format", "jpg"),
            ("vo-image-jpeg-quality", "88"),
            ("vo-image-outdir", &folder_text),
            ("ao", "null"),
            ("audio", "no"),
            ("sub", "no"),
            ("frames", "1"),
            ("start", &start),
            ("hr-seek", "no"),
            ("vf", "scale=1280:-2"),
            ("network-timeout", "15"),
            ("http-header-fields", headers),
            ("ytdl", "no"),
        ];
        let result = (|| {
            for (key, value) in options {
                let key = CString::new(key).map_err(|_| "Opción no válida.")?;
                let value = CString::new(value).map_err(|_| "Opción no válida.")?;
                unsafe { (api.option)(handle, key.as_ptr(), value.as_ptr()) };
            }
            if unsafe { (api.initialize)(handle) } < 0 {
                return Err("No se pudo iniciar mpv.".to_owned());
            }
            let args = [
                c"loadfile".to_owned(),
                CString::new(url).map_err(|_| "URL no válida.")?,
            ];
            let mut pointers: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
            pointers.push(ptr::null());
            if unsafe { (api.command)(handle, pointers.as_ptr()) } < 0 {
                return Err("No se pudo abrir el vídeo.".to_owned());
            }
            let started = std::time::Instant::now();
            loop {
                if cancel.load(std::sync::atomic::Ordering::Relaxed)
                    || started.elapsed() > std::time::Duration::from_secs(40)
                {
                    return Err("Fotograma cancelado.".to_owned());
                }
                let event = unsafe { &*(api.wait)(handle, 0.25) };
                // 7: end-file, 1: shutdown.
                if matches!(event.id, 1 | 7) {
                    break;
                }
            }
            let frame = std::fs::read_dir(&folder)
                .map_err(|_| "No se generó el fotograma.")?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "jpg"))
                .ok_or("No se generó el fotograma.")?;
            let saved = trim_letterbox(&frame, out);
            let _ = std::fs::remove_file(&frame);
            saved
        })();
        unsafe { (api.destroy)(handle) };
        let _ = std::fs::remove_dir_all(&folder);
        result
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let key = CString::new(key).map_err(|_| "Propiedad no válida.")?;
        let value = CString::new(value).map_err(|_| "Valor no válido.")?;
        if self.handle.is_null()
            || unsafe { (self.api.set)(self.handle, key.as_ptr(), value.as_ptr()) } < 0
        {
            return Err("El reproductor no acepta ese ajuste.".into());
        }
        Ok(())
    }
    pub fn get(&self, key: &str) -> Option<String> {
        if self.handle.is_null() {
            return None;
        }
        let key = CString::new(key).ok()?;
        let value = unsafe { (self.api.get)(self.handle, key.as_ptr()) };
        if value.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(value) }
            .to_string_lossy()
            .into_owned();
        unsafe {
            (self.api.free)(value.cast());
        }
        Some(text)
    }
    pub fn number(&self, key: &str) -> f64 {
        self.get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| v == "yes")
    }
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let strings = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Orden no válida.")?;
        let mut pointers = strings.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
        pointers.push(ptr::null());
        if self.handle.is_null()
            || unsafe { (self.api.command)(self.handle, pointers.as_ptr()) } < 0
        {
            return Err("No se pudo completar la orden de reproducción.".into());
        }
        Ok(())
    }
    /// Queues subtitle files. They load one by one in the background because
    /// each one is a network request when the library is remote.
    pub fn add_subtitles(&mut self, subtitles: &[(String, String, String)]) {
        self.pending_subtitles = subtitles.iter().cloned().collect();
        self.next_subtitle();
    }
    fn next_subtitle(&mut self) {
        while let Some((url, title, language)) = self.pending_subtitles.pop_front() {
            let Ok(strings) = ["sub-add", &url, "auto", &title, &language]
                .into_iter()
                .map(CString::new)
                .collect::<Result<Vec<_>, _>>()
            else {
                continue;
            };
            let mut pointers = strings.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
            pointers.push(ptr::null());
            if !self.handle.is_null()
                && unsafe {
                    (self.api.command_async)(self.handle, self.generation, pointers.as_ptr())
                } >= 0
            {
                break;
            }
        }
    }
    pub fn load(&mut self, playback: &super::data::Playback, volume: f64) -> Result<(), String> {
        self.loaded = false;
        self.ended = false;
        self.error = None;
        self.pending_subtitles.clear();
        self.generation += 1;
        self.set("http-header-fields", &playback.headers)?;
        self.set("start", &playback.start.to_string())?;
        self.set("pause", "no")?;
        self.set("volume", &volume.clamp(0.0, 100.0).to_string())?;
        self.command(&["loadfile", &playback.url, "replace"])
    }
    pub fn poll(&mut self) -> bool {
        let mut just_loaded = false;
        if self.handle.is_null() {
            return false;
        }
        for _ in 0..64 {
            let event = unsafe { &*(self.api.wait)(self.handle, 0.0) };
            match event.id {
                0 => break,
                // Reply to an asynchronous command; a damaged file does not stop the rest.
                5 if event.userdata == self.generation => {
                    self.subtitles_changed = true;
                    self.next_subtitle();
                }
                8 => {
                    self.loaded = true;
                    just_loaded = true;
                }
                7 if !event.data.is_null() => {
                    let end = unsafe { &*event.data.cast::<EndFile>() };
                    if end.reason == 0 {
                        self.ended = true;
                    }
                    if end.error < 0 {
                        self.error=Some("No se pudo leer el vídeo. Comprueba que el servidor y el archivo siguen disponibles.".into());
                    }
                }
                _ => {}
            }
        }
        if self.loaded {
            self.ended = self.flag("eof-reached");
        }
        just_loaded
    }
    pub fn tracks(&self, kind: &str) -> Vec<Track> {
        (0..(self.number("track-list/count") as usize).min(100))
            .filter_map(|index| {
                let key = format!("track-list/{index}");
                if self.get(&format!("{key}/type")).as_deref() != Some(kind) {
                    return None;
                }
                let id = self.get(&format!("{key}/id"))?;
                let lang = self.get(&format!("{key}/lang")).unwrap_or_default();
                let title = self
                    .get(&format!("{key}/title"))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("Pista {id}"));
                Some(Track {
                    id,
                    title,
                    language: lang,
                    codec: self.get(&format!("{key}/codec")).unwrap_or_default(),
                    channels: self.number(&format!("{key}/demux-channel-count")) as usize,
                    selected: self.flag(&format!("{key}/selected")),
                    file: self.get(&format!("{key}/external-filename")),
                    number: self.number(&format!("{key}/src-id")) as u64,
                })
            })
            .collect()
    }
    pub fn render(&self, gl: &glow::Context, size: [u32; 2]) {
        if self.render.is_null() || !self.loaded {
            return;
        }
        // eframe invokes this with its destination framebuffer current. Black bars belong to mpv, never the hero.
        let mut fbo = Fbo {
            id: unsafe { gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) },
            width: size[0] as i32,
            height: size[1] as i32,
            format: 0,
        };
        let mut flip = 1i32;
        let mut params = [
            Param {
                kind: 3,
                data: (&mut fbo as *mut Fbo).cast(),
            },
            Param {
                kind: 4,
                data: (&mut flip as *mut i32).cast(),
            },
            Param {
                kind: 0,
                data: ptr::null_mut(),
            },
        ];
        unsafe {
            // egui_glow enables scissoring and premultiplied blending for UI
            // meshes. libmpv requires both disabled, including for intermediate
            // video textures. egui restores its state after our paint callback.
            #[cfg(target_os = "linux")]
            {
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            }
            (self.api.render)(self.render, params.as_mut_ptr());
        }
    }
    pub fn shutdown(&mut self) {
        unsafe {
            if !self.render.is_null() {
                (self.api.render_callback)(self.render, None, ptr::null_mut());
                (self.api.render_free)(self.render);
                self.render = ptr::null_mut();
            }
            if !self.handle.is_null() {
                (self.api.destroy)(self.handle);
                self.handle = ptr::null_mut();
            }
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Removes black bands (letterbox / pillarbox) from an extracted frame. Rows and
/// columns are trimmed only while they are uniformly near-black, and never
/// beyond a third of the picture, so dark scenes are left intact.
fn trim_letterbox(source: &Path, out: &Path) -> Result<(), String> {
    let image = image::open(source)
        .map_err(|_| "No se pudo leer el fotograma.")?
        .to_rgb8();
    let (w, h) = image.dimensions();
    let dark_row = |y: u32| {
        (0..w)
            .step_by(4)
            .all(|x| image.get_pixel(x, y).0.iter().all(|c| *c < 22))
    };
    let dark_col = |x: u32| {
        (0..h)
            .step_by(4)
            .all(|y| image.get_pixel(x, y).0.iter().all(|c| *c < 22))
    };
    let mut top = 0;
    while top < h / 3 && dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while bottom > h - h / 3 && dark_row(bottom - 1) {
        bottom -= 1;
    }
    let mut left = 0;
    while left < w / 3 && dark_col(left) {
        left += 1;
    }
    let mut right = w;
    while right > w - w / 3 && dark_col(right - 1) {
        right -= 1;
    }
    // Where a band was found, 2 px more absorb its soft edge.
    let band = |found: bool, value: u32, step: i64| -> u32 {
        if found {
            (value as i64 + step).max(0) as u32
        } else {
            value
        }
    };
    let (top_found, left_found) = (top > 0, left > 0);
    let (bottom_found, right_found) = (bottom < h, right < w);
    let top = band(top_found, top, 2).min(h / 3);
    let left = band(left_found, left, 2).min(w / 3);
    let bottom = band(bottom_found, bottom, -2).max(top + 1);
    let right = band(right_found, right, -2).max(left + 1);
    let cropped = if top_found || left_found || bottom_found || right_found {
        image::imageops::crop_imm(&image, left, top, right - left, bottom - top).to_image()
    } else {
        image
    };
    cropped
        .save_with_format(out, image::ImageFormat::Jpeg)
        .map_err(|_| "No se pudo guardar el fotograma.".to_owned())
}

#[cfg(test)]
mod frame_tests {
    #[test]
    fn letterbox_bands_are_trimmed_but_picture_is_kept() {
        let dir = std::env::temp_dir().join(format!("megalodon-frame-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut image = image::RgbImage::new(400, 225);
        for y in 30..195 {
            for x in 0..400 {
                image.put_pixel(x, y, image::Rgb([180, 120, 60]));
            }
        }
        let source = dir.join("in.png");
        image.save(&source).unwrap();
        let out = dir.join("out.jpg");
        super::trim_letterbox(&source, &out).unwrap();
        let trimmed = image::open(&out).unwrap();
        assert_eq!(trimmed.width(), 400);
        assert!(
            (160..=166).contains(&trimmed.height()),
            "{}",
            trimmed.height()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod subtitle_tests {
    use super::*;
    use crate::{data, drive, jellyfin::Item, subtitles};
    use std::time::{Duration, Instant};

    /// Same engine and queue as the application, without a window or audio.
    fn headless() -> Player {
        let api = Api::load().unwrap();
        let handle = unsafe { (api.create)() };
        for (key, value) in [
            (c"config", c"no"),
            (c"vo", c"null"),
            (c"ao", c"null"),
            (c"idle", c"yes"),
            (c"keep-open", c"yes"),
            (c"sub-auto", c"no"),
        ] {
            unsafe { (api.option)(handle, key.as_ptr(), value.as_ptr()) };
        }
        assert!(unsafe { (api.initialize)(handle) } >= 0);
        Player {
            api,
            handle,
            render: ptr::null_mut(),
            repaint: Box::default(),
            loaded: false,
            error: None,
            ended: false,
            subtitles_changed: false,
            pending_subtitles: VecDeque::new(),
            generation: 0,
        }
    }
    fn wait(player: &mut Player, what: &str, mut done: impl FnMut(&mut Player) -> bool) {
        let started = Instant::now();
        while !done(player) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "integration: requires rclone and libmpv"]
    fn remote_sidecar_subtitles_load_through_the_authenticated_stream() {
        #[cfg(windows)]
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join(".tools/rclone/rclone.exe");
        #[cfg(target_os = "linux")]
        let exe = drive::executable().expect("rclone");
        let root = std::env::temp_dir().join(format!("megalodon-subs-{}", std::process::id()));
        let media = root.join("library");
        std::fs::create_dir_all(media.join("Subs")).unwrap();
        let line = "1\n00:00:00,000 --> 00:01:00,000\nAcción, mañana\n";
        let latin: Vec<u8> = line.chars().map(|c| c as u32 as u8).collect();
        std::fs::write(media.join("Peli #1.mkv"), []).unwrap();
        std::fs::write(media.join("Peli #1.a.fr.srt"), [0u8, 1, 2]).unwrap();
        std::fs::write(media.join("Peli #1.es.srt"), line).unwrap();
        std::fs::write(media.join("Peli #1.es-419.srt"), latin).unwrap();
        std::fs::write(
            media.join("Peli #1.en.vtt"),
            "WEBVTT\n\n00:00.000 --> 01:00.000\nHello\n",
        )
        .unwrap();
        std::fs::write(
            media.join("Subs/Peli #1.ja.ass"),
            "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:00.00,0:01:00.00,Default,Konnichiwa\n",
        )
        .unwrap();
        let config = root.join("test.conf");
        std::fs::write(
            &config,
            format!("[fixture]\ntype = alias\nremote = {}\n", media.display()),
        )
        .unwrap();
        let stream = drive::Stream::start(&exe, &config, "fixture:").unwrap();
        let local = subtitles::beside(&media.join("Peli #1.mkv"));
        assert_eq!(local.len(), 5);
        let remote: Vec<_> = local
            .iter()
            .map(|(path, title, language)| {
                let relative = Path::new(path).strip_prefix(&media).unwrap();
                let url = stream.url(&relative.to_string_lossy()).unwrap();
                (url, title.clone(), language.clone())
            })
            .collect();

        for (files, headers) in [(&remote, stream.header.clone()), (&local, String::new())] {
            let mut player = headless();
            let playback = data::Playback {
                item: Item::default(),
                url: "av://lavfi:testsrc=duration=30".into(),
                headers,
                source_id: String::new(),
                session_id: String::new(),
                start: 0.0,
                subtitles: files.clone(),
            };
            player.load(&playback, 0.0).unwrap();
            wait(&mut player, "video", |p| p.poll());
            player.add_subtitles(&playback.subtitles);
            wait(&mut player, "subtitles", |p| {
                p.poll();
                p.tracks("sub").len() == 4
            });
            let tracks = player.tracks("sub");
            let mut names: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
            names.sort();
            assert_eq!(
                names,
                ["Español", "Español de Latinoamérica", "Inglés", "Japonés"]
            );
            for track in &tracks {
                let expected = match track.language.as_str() {
                    "es" => "Acción, mañana",
                    "en" => "Hello",
                    _ => "Konnichiwa",
                };
                player.set("sid", &track.id).unwrap();
                wait(&mut player, &track.title, |p| {
                    p.poll();
                    p.get("sub-text").as_deref() == Some(expected)
                });
            }
        }
        drop(stream);
        std::fs::remove_dir_all(root).unwrap();
    }
}
