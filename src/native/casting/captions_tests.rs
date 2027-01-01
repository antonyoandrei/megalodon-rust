use super::*;

fn size(length: usize) -> Vec<u8> {
    ((1u64 << 56) | length as u64).to_be_bytes().to_vec()
}
fn el(id: u32, content: &[u8]) -> Vec<u8> {
    let id = id.to_be_bytes();
    let skip = id.iter().take_while(|b| **b == 0).count();
    [&id[skip..], &size(content.len()), content].concat()
}
fn int(id: u32, value: u64) -> Vec<u8> {
    el(id, &value.to_be_bytes())
}
/// A video with one subtitle track (number 3) and lines far apart in the file.
fn matroska(codec: &str, lines: &[(u64, u64, &str)]) -> Vec<u8> {
    let entry = [int(0xD7, 3), el(0x86, codec.as_bytes())].concat();
    let fixed = [
        el(INFO, &int(0x2A_D7B1, 1_000_000)),
        el(TRACKS, &el(0xAE, &entry)),
    ]
    .concat();
    let seek = |at: u64| {
        let entry = [el(0x53AB, &CUES.to_be_bytes()), int(0x53AC, at)].concat();
        el(SEEK_HEAD, &el(0x4DBB, &entry))
    };
    let mut body = [seek(0), fixed.clone()].concat();
    let mut cues = Vec::new();
    for (time, duration, text) in lines {
        let cluster = body.len() as u64;
        let before = [int(0xE7, *time), el(0xEC, &[0; 400])].concat();
        let block = [&[0x83, 0, 0, 0], text.as_bytes()].concat();
        let group = el(0xA0, &[el(0xA1, &block), int(0x9B, *duration)].concat());
        let place = [
            int(0xF7, 3),
            int(0xF1, cluster),
            int(0xF0, before.len() as u64),
        ]
        .concat();
        cues.extend(el(0xBB, &[int(0xB3, *time), el(0xB7, &place)].concat()));
        body.extend(el(CLUSTER, &[before, group].concat()));
        body.extend(el(0xEC, &vec![0; 300 * 1024]));
    }
    let at = body.len() as u64;
    body.extend(el(CUES, &cues));
    body.splice(..seek(0).len(), seek(at));
    [el(0x1A45_DFA3, b""), el(SEGMENT, &body)].concat()
}
fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("megalodon-{name}-{}", std::process::id()))
}
async fn finished(captions: &Captions) -> Arc<str> {
    for _ in 0..200 {
        if let Some(text) = captions.text(STAGES) {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("unfinished: {:?}", captions.progress());
}
fn embedded() -> Vec<Track> {
    vec![Track {
        title: "Español".into(),
        detail: String::new(),
        language: "es".into(),
        source: Source::Matroska(3),
    }]
}

#[tokio::test]
async fn embedded_subtitles_are_read_through_the_index() {
    let long = format!("0,0,Default,,0,0,0,,{{\\an8}}{}", "largo ".repeat(900));
    let video = matroska(
        "S_TEXT/ASS",
        &[
            (
                1_000,
                2_000,
                "1,0,Default,,0,0,0,,Hola, {\\i1}tú{\\i0}\\Nadiós",
            ),
            (5_000, 1_500, &long),
            (9_000, 500, "2,0,Signo,,0,0,0,,{\\p1}m 0 0 l 10 10"),
            (2_000_000, 2_500, "3,0,Default,,0,0,0,,Fin"),
        ],
    );
    let (path, cache) = (temporary("captions.mkv"), temporary("captions-cache"));
    std::fs::write(&path, video).unwrap();
    let url = path.to_string_lossy();
    let open = || Captions::new(embedded(), &url, "", Some((cache.clone(), "t".into()))).unwrap();
    let captions = open();
    assert_eq!(captions.progress(), Progress::Off);
    captions.select(Some(0), 0.0);
    let text = finished(&captions).await;
    assert!(text.starts_with(
        "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nHola, tú\nadiós\n\n00:00:05.000 --> 00:00:06.500 line:5%\nlargo largo"
    ));
    assert!(text.ends_with("\n\n00:33:20.000 --> 00:33:22.500\nFin\n"));
    assert!(!text.contains("m 0 0"));
    // The first piece has only what comes next.
    assert!(!captions.text(1).unwrap().contains("Fin"));
    assert_eq!(captions.active(), Some(STAGES));
    captions.select(None, 0.0);
    assert_eq!(
        (captions.active(), captions.progress()),
        (None, Progress::Off)
    );
    // The next time it comes from this computer.
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    let again = open();
    again.select(Some(0), 0.0);
    assert_eq!(finished(&again).await, text);
    assert!(again.text(1).is_none());
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir_all(cache);
}

#[tokio::test]
async fn a_damaged_or_unsupported_video_reports_failure() {
    for (name, video) in [
        ("damaged.mkv", vec![0x1A, 0x45, 0xDF, 0xA3, 0xFF, 1, 2, 3]),
        ("picture.mkv", matroska("S_HDMV/PGS", &[(0, 1, "x")])),
    ] {
        let path = temporary(name);
        std::fs::write(&path, video).unwrap();
        let captions = Captions::new(embedded(), &path.to_string_lossy(), "", None).unwrap();
        captions.select(Some(0), 0.0);
        for _ in 0..100 {
            if captions.progress() == Progress::Failed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(captions.progress(), Progress::Failed, "{name}");
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn subtitle_files_become_webvtt() {
    let srt = "\u{feff}1\r\n00:00:01,500 --> 00:00:02,000\r\n<font color=\"#fff\"><i>A & B</font>\r\n\r\n2\r\n01:00:00,000 --> 01:00:01,000\r\n{\\an8}2 < 3 --> no\r\n";
    assert_eq!(
        webvtt(&parse_file("a.es.srt", &decode(srt.as_bytes()))),
        "WEBVTT\n\n00:00:01.500 --> 00:00:02.000\n<i>A &amp; B</i>\n\n01:00:00.000 --> 01:00:01.000 line:5%\n2 &lt; 3 --&gt; no\n"
    );
    let vtt = "WEBVTT\n\n00:01.000 --> 00:02.000 align:start\n<v Ana>Q &amp; A</v>\n";
    assert_eq!(
        webvtt(&parse_file("http://x/Stream.vtt?a=1", vtt)),
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nQ &amp; A\n"
    );
    // Two layers of the same line are shown once.
    let ass = "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,D,,0,0,0,,Uno, dos\nDialogue: 1,0:00:01.00,0:00:02.50,D,,0,0,0,,Uno, dos\n";
    assert_eq!(
        webvtt(&parse_file("a.ASS", ass)),
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.500\nUno, dos\n"
    );
    assert_eq!(decode(b"Espa\xF1a \x93s\xED\x94"), "España “sí”");
}

/// Reads a real title: `MEGALODON_TEST_MKV` is its path or address.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "integration: requires a real video"]
async fn a_real_video_gives_its_first_minutes_quickly() {
    let url = std::env::var("MEGALODON_TEST_MKV").unwrap();
    let number = std::env::var("MEGALODON_TEST_TRACK").unwrap();
    let mut tracks = embedded();
    tracks[0].source = Source::Matroska(number.parse().unwrap());
    let captions = Captions::new(tracks, &url, "", None).unwrap();
    let started = std::time::Instant::now();
    captions.select(Some(0), 1200.0);
    while captions.text(1).is_none() {
        assert_ne!(captions.progress(), Progress::Failed);
        assert!(started.elapsed() < Duration::from_secs(50));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let text = captions.text(1).unwrap();
    println!(
        "{:?}, {} lines",
        started.elapsed(),
        text.matches("-->").count()
    );
    captions.close();
}
