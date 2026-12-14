//! Integration test against an isolated display and libmpv, with no user library.
//! The diagnostic feature exports the frames the app actually painted.
#![cfg(all(target_os = "linux", feature = "motion-capture"))]

use std::{
    fs,
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};

struct Session {
    root: PathBuf,
    child: Child,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
#[ignore = "requires an isolated X11 or Wayland display, ffmpeg and libmpv"]
fn existing_window_plays_video_with_black_bars() {
    let root = std::env::temp_dir().join(format!("megalodon-render-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    // Two different colours exclude a stuck first frame. 4:3 must leave
    // black bars in the 16:10 window even after the welcome page has drawn.
    let video = root.join("prueba 4x3 á.mkv");
    assert!(Command::new("ffmpeg")
        .args(["-loglevel","error","-f","lavfi","-i",
            "color=red:s=640x480:r=24:d=1.2[r];color=blue:s=640x480:r=24:d=4[b];[r][b]concat=n=2:v=1:a=0",
            "-c:v","mpeg4","-q:v","3"])
        .arg(&video).status().unwrap().success());
    let mut app = Command::new(env!("CARGO_BIN_EXE_megalodon-desktop"));
    app.env("MEGALODON_DATA_DIR", root.join("data"))
        .env("MEGALODON_MOTION_DIR", root.join("captures"))
        .env_remove("MEGALODON_QA_SCENE");
    let mut session = Session {
        child: app.spawn().unwrap(),
        root,
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let captures = session.root.join("captures");
    let mut sent = false;
    let mut red = false;
    let mut blue = false;
    while Instant::now() < deadline {
        assert!(
            session.child.try_wait().unwrap().is_none(),
            "main window exited"
        );
        std::thread::sleep(Duration::from_millis(100));
        if !sent && captures.join("normal-001/scene.txt").is_file() {
            assert!(app.arg("--open").arg(&video).status().unwrap().success());
            sent = true;
        }
        let Ok(entries) = fs::read_dir(captures.join("normal-002")) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "png") {
                continue;
            }
            let Ok(frame) = image::open(&path) else {
                continue;
            };
            let _ = fs::remove_file(&path);
            let frame = frame.to_rgb8();
            let (w, h) = frame.dimensions();
            let [r, g, b] = frame.get_pixel(w / 4, h * 2 / 5).0;
            let is_red = r > 165 && g < 30 && b < 30;
            let is_blue = b > 165 && g < 30 && r < 30;
            if is_red || is_blue {
                for x in w / 8..7 * w / 8 {
                    let pixel = frame.get_pixel(x, h / 3).0;
                    assert!(pixel[if is_red { 0 } else { 2 }] > 150, "stripe at {x}");
                }
                for x in [w / 32, w - w / 32] {
                    assert!(
                        frame.get_pixel(x, h / 2).0.iter().all(|c| *c < 12),
                        "non-black bar"
                    );
                }
            }
            red |= is_red;
            blue |= is_blue;
            if red && blue {
                return;
            }
        }
    }
    panic!("timed out waiting for video. Sent {sent}, red {red}, blue {blue}");
}
