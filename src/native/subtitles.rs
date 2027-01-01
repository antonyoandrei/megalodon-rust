//! Finds subtitle files stored next to a video and describes them for the player.
use super::files::{episode_numbers, is_video};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq)]
pub struct Subtitle {
    /// Path relative to the library root, with `/` separators.
    pub path: String,
    pub title: String,
    /// ISO 639-1 code, or empty when the name does not say.
    pub language: String,
}

const FOLDERS: [&str; 5] = ["subs", "sub", "subtitles", "subtitulos", "subtítulos"];

fn is_subtitle(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "srt" | "ass" | "ssa" | "vtt" | "sub" | "idx" | "sup" | "smi"
        )
    })
}
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}
/// Accents can be stored composed or decomposed depending on who uploaded the file.
fn stem(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(name, |(s, _)| s)
        .nfc()
        .collect::<String>()
        .to_lowercase()
}
fn is_subtitle_folder(name: &str) -> bool {
    let name = name.nfc().collect::<String>().to_lowercase();
    FOLDERS.contains(&name.as_str())
}

/// Text after the video name, when `subtitle` starts with it at a word boundary.
fn suffix<'a>(subtitle: &'a str, video: &str) -> Option<&'a str> {
    subtitle
        .strip_prefix(video)
        .filter(|rest| !rest.starts_with(char::is_alphanumeric))
}

/// Pairs every subtitle with its video. An ambiguous file is left out rather
/// than offered for the wrong title.
pub fn collect<'a>(paths: impl Iterator<Item = &'a str>) -> HashMap<String, Vec<Subtitle>> {
    let mut videos: HashMap<&str, Vec<(String, &str)>> = HashMap::new();
    let mut subtitles = vec![];
    for path in paths {
        let (folder, name) = split(path);
        if is_subtitle(path) {
            subtitles.push(path);
        } else if is_video(Path::new(path)) {
            let stem = stem(name);
            if !stem.ends_with("sample") && !stem.ends_with("trailer") {
                videos.entry(folder).or_default().push((stem, path));
            }
        }
    }
    subtitles.sort_unstable();
    let known: HashSet<&str> = subtitles.iter().copied().collect();
    let mut found: HashMap<String, Vec<Subtitle>> = HashMap::new();
    for path in subtitles {
        // VobSub is a pair: the .idx is the entry point and opens its .sub.
        if let Some(base) = path.strip_suffix(".sub")
            && known.contains(format!("{base}.idx").as_str())
        {
            continue;
        }
        let (folder, name) = split(path);
        let name_stem = stem(name);
        let (parent, last) = split(folder);
        let (grandparent, middle) = split(parent);
        // Same folder, `Subs/`, or `Subs/<video name>/`.
        let (candidates, own_folder) = if let Some(list) = videos.get(folder) {
            (list, None)
        } else if is_subtitle_folder(last)
            && let Some(list) = videos.get(parent)
        {
            (list, None)
        } else if is_subtitle_folder(middle)
            && let Some(list) = videos.get(grandparent)
        {
            (list, Some(last.nfc().collect::<String>().to_lowercase()))
        } else {
            continue;
        };
        let (video, rest) = if let Some(own) = own_folder {
            match candidates.iter().find(|(s, _)| *s == own) {
                Some((_, video)) => (*video, None),
                None => continue,
            }
        } else if let Some((s, video)) = candidates
            .iter()
            .filter(|(s, _)| suffix(&name_stem, s).is_some())
            .max_by_key(|(s, _)| s.len())
        {
            (*video, suffix(&name_stem, s))
        } else if let Some(number) = episode_numbers(&name_stem) {
            let mut same = candidates
                .iter()
                .filter(|(s, _)| episode_numbers(s) == Some(number));
            match (same.next(), same.next()) {
                (Some((_, video)), None) => (*video, None),
                _ => continue,
            }
        } else if let [(s, video)] = candidates.as_slice()
            && episode_numbers(s).is_none()
        {
            (*video, None)
        } else {
            continue;
        };
        let (title, language) = describe(name, rest.unwrap_or(&name_stem), rest.is_some());
        let list = found.entry(video.to_owned()).or_default();
        let repeated = list
            .iter()
            .filter(|s| s.title == title || s.title.starts_with(&format!("{title} (")))
            .count();
        list.push(Subtitle {
            path: path.to_owned(),
            title: if repeated > 0 {
                format!("{title} ({})", repeated + 1)
            } else {
                title
            },
            language,
        });
    }
    found
}

/// Subtitles for a file opened directly from this computer.
pub fn beside(video: &Path) -> Vec<(String, String, String)> {
    let (Some(folder), Some(name)) = (video.parent(), video.file_name()) else {
        return vec![];
    };
    let mut paths = vec![];
    let mut pending = vec![(folder.to_owned(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = pending.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = format!("{prefix}{name}");
            if kind.is_file() {
                paths.push(relative);
            } else if kind.is_dir() && (depth == 1 || depth == 0 && is_subtitle_folder(&name)) {
                pending.push((entry.path(), format!("{relative}/"), depth + 1));
            }
        }
    }
    collect(paths.iter().map(String::as_str))
        .remove(name.to_string_lossy().as_ref())
        .unwrap_or_default()
        .into_iter()
        .map(|s| {
            let path = folder.join(&s.path).to_string_lossy().into_owned();
            (path, s.title, s.language)
        })
        .collect()
}

/// Returns the code, the visible name and whether the word is a full name.
/// Two-letter code of a language written in any common way, as receivers expect.
pub fn language_code(word: &str) -> Option<&'static str> {
    let word = word.to_lowercase();
    language(word.split(['-', '_']).next()?).map(|l| l.0)
}
fn language(word: &str) -> Option<(&'static str, &'static str)> {
    Some(match word {
        "es" | "spa" | "esp" | "spanish" | "español" | "espanol" | "castellano" => {
            ("es", "Español")
        }
        "en" | "eng" | "english" | "inglés" | "ingles" => ("en", "Inglés"),
        "ja" | "jpn" | "jp" | "japanese" | "japonés" | "japones" => ("ja", "Japonés"),
        "fr" | "fra" | "fre" | "french" | "francés" | "frances" => ("fr", "Francés"),
        "de" | "deu" | "ger" | "german" | "alemán" | "aleman" => ("de", "Alemán"),
        "it" | "ita" | "italian" | "italiano" => ("it", "Italiano"),
        "pt" | "por" | "portuguese" | "portugués" | "portugues" => ("pt", "Portugués"),
        "ca" | "cat" | "catalan" | "catalán" | "català" => ("ca", "Catalán"),
        "gl" | "glg" | "galician" | "gallego" | "galego" => ("gl", "Gallego"),
        "eu" | "eus" | "baq" | "basque" | "euskera" => ("eu", "Euskera"),
        "ro" | "ron" | "rum" | "romanian" | "rumano" => ("ro", "Rumano"),
        "ko" | "kor" | "korean" | "coreano" => ("ko", "Coreano"),
        "zh" | "zho" | "chi" | "chinese" | "chino" => ("zh", "Chino"),
        "ru" | "rus" | "russian" | "ruso" => ("ru", "Ruso"),
        "uk" | "ukr" | "ukrainian" | "ucraniano" => ("uk", "Ucraniano"),
        "pl" | "pol" | "polish" | "polaco" => ("pl", "Polaco"),
        "nl" | "nld" | "dut" | "dutch" | "neerlandés" => ("nl", "Neerlandés"),
        "sv" | "swe" | "swedish" | "sueco" => ("sv", "Sueco"),
        "da" | "dan" | "danish" | "danés" => ("da", "Danés"),
        "no" | "nor" | "nob" | "norwegian" | "noruego" => ("no", "Noruego"),
        "fi" | "fin" | "finnish" | "finés" => ("fi", "Finés"),
        "cs" | "ces" | "cze" | "czech" | "checo" => ("cs", "Checo"),
        "hu" | "hun" | "hungarian" | "húngaro" => ("hu", "Húngaro"),
        "el" | "ell" | "gre" | "greek" | "griego" => ("el", "Griego"),
        "tr" | "tur" | "turkish" | "turco" => ("tr", "Turco"),
        "ar" | "ara" | "arabic" | "árabe" => ("ar", "Árabe"),
        "he" | "heb" | "hebrew" | "hebreo" => ("he", "Hebreo"),
        "hi" | "hin" | "hindi" => ("hi", "Hindi"),
        _ => return None,
    })
}

/// Reads language and type from the end of the name. `after_video` means the
/// video name was already removed, so unknown words can be skipped safely;
/// otherwise they belong to the title ("The Italian Job") and end the search.
fn describe(file: &str, text: &str, after_video: bool) -> (String, String) {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let (mut forced, mut sdh, mut region, mut spoken) = (false, false, "", None);
    for (index, word) in words.iter().enumerate().rev() {
        match *word {
            "forced" | "forzado" | "forzados" => forced = true,
            "sdh" | "cc" => sdh = true,
            // "en.hi" is hearing impaired; "hi" alone is Hindi.
            "hi" if index > 0 && language(words[index - 1]).is_some() => sdh = true,
            "419" | "latino" | "latam" | "lat" | "mx" => region = "Latinoamérica",
            "br" => region = "Brasil",
            "us" | "gb" | "full" | "default" => {}
            _ if word.bytes().all(|b| b.is_ascii_digit()) && word.len() < 3 => {}
            _ => {
                spoken = language(word);
                if spoken.is_some() || !after_video {
                    break;
                }
            }
        }
    }
    let spoken = spoken.or(match region {
        "Latinoamérica" => Some(("es", "Español")),
        "Brasil" => Some(("pt", "Portugués")),
        _ => None,
    });
    let (code, mut title) = match spoken {
        Some((code, name)) => (code, name.to_owned()),
        None => ("", file.to_owned()),
    };
    if matches!((code, region), ("es", "Latinoamérica") | ("pt", "Brasil")) {
        title = format!("{title} de {region}");
    }
    if forced {
        title.push_str(" · Forzados");
    }
    if sdh {
        title.push_str(" · SDH");
    }
    (title, code.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(found: &HashMap<String, Vec<Subtitle>>, video: &str) -> Vec<String> {
        found
            .get(video)
            .into_iter()
            .flatten()
            .map(|s| s.title.clone())
            .collect()
    }

    #[test]
    fn names_give_language_region_and_type() {
        let found = collect(
            [
                "Cine/Michael (2026).mkv",
                "Cine/Otra.mkv",
                "Cine/Michael (2026).srt",
                "Cine/Michael (2026).es.srt",
                "Cine/Michael (2026).es-419.ass",
                "Cine/Michael (2026).en.forced.srt",
                "Cine/Michael (2026).en.hi.vtt",
                "Cine/Michael (2026).hi.srt",
                "Cine/Michael (2026).pt-BR.SRT",
                "Cine/Michael (2026).es.sub",
                "Cine/Michael (2026).es.idx",
                "Cine/suelto.srt",
            ]
            .into_iter(),
        );
        let mut got = titles(&found, "Cine/Michael (2026).mkv");
        got.sort();
        let mut expected = vec![
            "Michael (2026).srt",
            "Español",
            "Español (2)",
            "Español de Latinoamérica",
            "Inglés · Forzados",
            "Inglés · SDH",
            "Hindi",
            "Portugués de Brasil",
        ];
        expected.sort();
        assert_eq!(got, expected);
        assert!(titles(&found, "Cine/Otra.mkv").is_empty());
        assert!(found.values().flatten().all(|s| !s.path.ends_with(".sub")));
    }

    #[test]
    fn similar_titles_and_episodes_never_swap_subtitles() {
        let found = collect(
            [
                "Alien.mkv",
                "Alien 3.mkv",
                "Alien 3.es.srt",
                "Aliens.srt",
                "Serie/Serie S01E01.mkv",
                "Serie/Serie S01E02.mkv",
                "Serie/otra version s01e02 spanish.srt",
                "Serie/Subs/Serie S01E01.en.srt",
                "Serie/Subs/Serie S01E02/2_English.srt",
                "Serie/extra.srt",
            ]
            .into_iter(),
        );
        assert!(titles(&found, "Alien.mkv").is_empty());
        assert_eq!(titles(&found, "Alien 3.mkv"), ["Español"]);
        assert_eq!(titles(&found, "Serie/Serie S01E01.mkv"), ["Inglés"]);
        assert_eq!(
            titles(&found, "Serie/Serie S01E02.mkv"),
            ["Inglés", "Español"]
        );
        assert_eq!(found.values().flatten().count(), 4);
    }

    #[test]
    fn a_lone_film_accepts_any_name_without_guessing_its_language() {
        let found = collect(
            [
                "Job/The.Italian.Job.1080p.mkv",
                "Job/The.Italian.Job.1080p-sample.mkv",
                "Job/The Italian Job.srt",
                "Job/subtitulos/castellano.srt",
                "Job/subti\u{301}tulos/ingles.srt",
            ]
            .into_iter(),
        );
        assert_eq!(
            titles(&found, "Job/The.Italian.Job.1080p.mkv"),
            ["The Italian Job.srt", "Español", "Inglés"]
        );
    }
}
