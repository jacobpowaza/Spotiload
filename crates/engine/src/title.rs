//! Turns upload titles like `Artist - Song (Official Video) [4K]` into clean fields.

const NOISE: &[&str] = &[
    "official",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "uhd",
    "1080p",
    "720p",
    "mv",
    "m/v",
    "music",
    "with",
    "free",
    "download",
    "dl",
    "full",
    "creative",
    "commons",
    "cc",
    "by",
    "out",
    "now",
    "premiere",
    "explicit",
    "clean",
    "version",
];

/// A bracketed group is noise when every word in it is.
fn is_noise(group: &str) -> bool {
    let mut words = group
        .split(|c: char| c.is_whitespace() || matches!(c, '|' | ',' | '-'))
        .filter(|w| !w.is_empty())
        .peekable();
    words.peek().is_some() && words.all(|w| NOISE.contains(&w.to_lowercase().as_str()))
}

pub fn clean(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '【']) {
        let opener = rest[open..].chars().next().unwrap();
        let closer = match opener {
            '(' => ')',
            '[' => ']',
            _ => '】',
        };
        let Some(len) = rest[open..].find(closer) else { break };
        let (inner, after) = (
            &rest[open + opener.len_utf8()..open + len],
            open + len + closer.len_utf8(),
        );
        out.push_str(&rest[..open]);
        if !is_noise(inner) {
            out.push_str(&rest[open..after]);
        }
        rest = &rest[after..];
    }
    out.push_str(rest);
    // `Song | Official Video` style suffixes.
    while let Some((head, tail)) = out.rsplit_once('|') {
        if !is_noise(tail) {
            break;
        }
        out = head.to_string();
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches([' ', '-', '|'])
        .to_string()
}

/// Splits into `(artist, title)`, falling back to the uploader as artist.
pub fn split(raw: &str, uploader: &str) -> (String, String) {
    let uploader = uploader
        .trim()
        .trim_end_matches(" - Topic")
        .trim_end_matches("VEVO")
        .trim()
        .to_string();
    let title = clean(raw);
    for dash in [" - ", " – ", " — "] {
        if let Some((artist, song)) = title.split_once(dash) {
            if !artist.trim().is_empty() && !song.trim().is_empty() {
                let song = song.trim().trim_matches(['"', '“', '”']);
                return (artist.trim().to_string(), song.to_string());
            }
        }
    }
    (uploader, title)
}

/// Word-overlap similarity (Dice), ignoring case, punctuation and featured-artist credits.
pub fn similarity(a: &str, b: &str) -> f32 {
    let words = |s: &str| -> Vec<String> {
        let mut v: Vec<String> = s
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !matches!(*w, "feat" | "ft" | "the" | "featuring"))
            .map(String::from)
            .collect();
        v.sort();
        v.dedup();
        // A remaster is the same song; `1999` on its own is a title, not an edition.
        if v.iter().any(|w| w.starts_with("remaster") || w == "master") {
            let edition = |w: &String| {
                w.starts_with("remaster")
                    || matches!(w.as_str(), "master" | "digital")
                    || (w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()))
            };
            if v.iter().all(edition) {
                v.retain(|w| !w.starts_with("remaster"));
            } else {
                v.retain(|w| !edition(w));
            }
        }
        v
    };
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let common = a.iter().filter(|w| b.contains(w)).count();
    2.0 * common as f32 / (a.len() + b.len()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_noise_but_keeps_meaning() {
        assert_eq!(clean("Song (Official Music Video) [4K]"), "Song");
        assert_eq!(clean("Song (Artist Remix) [HD]"), "Song (Artist Remix)");
        assert_eq!(clean("Song (feat. Someone)"), "Song (feat. Someone)");
        assert_eq!(clean("Song | Official Video"), "Song");
        assert_eq!(clean("Song (unclosed"), "Song (unclosed");
        assert_eq!(clean("夜 【MV】"), "夜");
    }

    #[test]
    fn splits_artist() {
        let s = |a, b| split(a, b);
        assert_eq!(
            s("A-ha - Take On Me (Official Video)", "x"),
            ("A-ha".into(), "Take On Me".into())
        );
        assert_eq!(
            s("Ceremony", "New Order - Topic"),
            ("New Order".into(), "Ceremony".into())
        );
        assert_eq!(s("Hello", "AdeleVEVO"), ("Adele".into(), "Hello".into()));
    }

    #[test]
    fn similarity_orders_sensibly() {
        assert_eq!(similarity("The Village", "Village - 2015 Remaster"), 1.0);
        assert!(similarity("The Village", "The Village (Live)") < 0.7);
        assert_eq!(similarity("1999", "1999 (Remastered)"), 1.0);
        assert_eq!(similarity("Ceremony", "Ceremony"), 1.0);
        assert_eq!(similarity("", "x"), 0.0);
    }
}
