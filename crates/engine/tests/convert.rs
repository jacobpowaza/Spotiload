//! Round-trips a synthetic track through every format and checks length, alignment and tags.

use std::path::{Path, PathBuf};

use engine::{
    audio::{
        analyze::{analyze, TARGET_LUFS},
        decode::PcmReader,
        encode::{convert, Format, Options, Outcome},
    },
    tags::{self, Metadata},
};

const FORMATS: [Format; 4] = [Format::Mp3, Format::M4a, Format::Flac, Format::Wav];

/// A rising chirp: every moment sounds different, so misalignment shows up in correlation.
fn chirp(t: f64) -> f64 {
    0.25 * (std::f64::consts::TAU * (200.0 * t + 25.0 * t * t)).sin()
}

fn write_wav(path: &Path, rate: u32, channels: u16, seconds: f64) {
    let frames = (seconds * rate as f64) as u32;
    let len = frames * channels as u32 * 2;
    let mut v = b"RIFF".to_vec();
    v.extend((len + 36).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(channels.to_le_bytes());
    v.extend(rate.to_le_bytes());
    v.extend((rate * channels as u32 * 2).to_le_bytes());
    v.extend((channels * 2).to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(len.to_le_bytes());
    for i in 0..frames {
        let s = (chirp(i as f64 / rate as f64) * 32767.0) as i16;
        for _ in 0..channels {
            v.extend(s.to_le_bytes());
        }
    }
    std::fs::write(path, v).unwrap();
}

fn left(path: &Path) -> (Vec<f32>, u32) {
    let mut r = PcmReader::open(path).unwrap();
    let mut out = vec![];
    while let Some(b) = r.next_block().unwrap() {
        out.extend(b.iter().step_by(2));
    }
    (out, r.info.sample_rate)
}

/// Correlation with the chirp starting at `offset` seconds; 1.0 is a perfect match.
fn correlation(samples: &[f32], rate: u32, offset: f64) -> f64 {
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (i, s) in samples.iter().enumerate() {
        let (x, y) = (*s as f64, chirp(offset + i as f64 / rate as f64));
        xy += x * y;
        xx += x * x;
        yy += y * y;
    }
    xy / (xx * yy).sqrt()
}

fn options(format: Format) -> Options {
    Options {
        format,
        quality: None,
        start: 0.0,
        end: None,
        normalize: false,
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    src: PathBuf,
}

fn fixture(rate: u32, channels: u16, seconds: f64) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.wav");
    write_wav(&src, rate, channels, seconds);
    Fixture { dir, src }
}

#[test]
fn every_format_keeps_length_and_alignment() {
    for (rate, channels) in [(44_100, 2), (48_000, 1), (96_000, 2)] {
        let f = fixture(rate, channels, 12.0);
        for format in FORMATS {
            let dst = f.dir.path().join(format!("out.{}", format.extension()));
            let expected = if format == Format::Wav {
                Outcome::Copied
            } else {
                Outcome::Encoded
            };
            assert_eq!(convert(&f.src, &dst, &options(format), &|_| {}).unwrap(), expected);
            let (pcm, r) = left(&dst);
            let len = pcm.len() as f64 / r as f64;
            assert!((len - 12.0).abs() < 0.03, "{format:?} {rate}: {len}");
            let c = correlation(&pcm, r, 0.0);
            assert!(c > 0.98, "{format:?} {rate}: correlation {c}");
        }
    }
}

#[test]
fn trims_land_on_the_right_sample() {
    let f = fixture(44_100, 2, 30.0);
    for source in FORMATS {
        // Trim from each kind of source, because seeking differs per container.
        let src = f.dir.path().join(format!("from.{}", source.extension()));
        convert(&f.src, &src, &options(source), &|_| {}).unwrap();
        for format in FORMATS {
            let dst = f.dir.path().join(format!("trim.{}", format.extension()));
            let o = Options {
                start: 17.3,
                end: Some(24.8),
                ..options(format)
            };
            convert(&src, &dst, &o, &|_| {}).unwrap();
            let (pcm, r) = left(&dst);
            let len = pcm.len() as f64 / r as f64;
            assert!((len - 7.5).abs() < 0.03, "{source:?}->{format:?}: {len}");
            let c = correlation(&pcm, r, 17.3);
            assert!(c > 0.98, "{source:?}->{format:?}: correlation {c}");
        }
    }
}

#[test]
fn best_quality_copies_matching_sources() {
    let f = fixture(44_100, 2, 8.0);
    for format in FORMATS {
        let a = f.dir.path().join(format!("a.{}", format.extension()));
        let b = f.dir.path().join(format!("b.{}", format.extension()));
        convert(&f.src, &a, &options(format), &|_| {}).unwrap();
        assert_eq!(convert(&a, &b, &options(format), &|_| {}).unwrap(), Outcome::Copied);
        assert_eq!(left(&a).0, left(&b).0);
        let forced = Options {
            quality: Some(if matches!(format, Format::Mp3 | Format::M4a) {
                128
            } else {
                16
            }),
            ..options(format)
        };
        assert_eq!(convert(&a, &b, &forced, &|_| {}).unwrap(), Outcome::Encoded);
    }
}

#[test]
fn normalizing_reaches_the_target() {
    let f = fixture(44_100, 2, 10.0);
    let before = analyze(&f.src, 0.0, None, true).unwrap();
    assert!((before.lufs.unwrap() - TARGET_LUFS).abs() > 1.0);
    assert_eq!(before.peaks.len(), 200);
    for format in FORMATS {
        let dst = f.dir.path().join(format!("n.{}", format.extension()));
        convert(
            &f.src,
            &dst,
            &Options {
                normalize: true,
                ..options(format)
            },
            &|_| {},
        )
        .unwrap();
        let after = analyze(&dst, 0.0, None, false).unwrap();
        assert!(
            (after.lufs.unwrap() - TARGET_LUFS).abs() < 0.5,
            "{format:?}: {:?}",
            after.lufs
        );
        assert!(after.true_peak_db < -0.5);
    }
}

#[test]
fn tags_and_cover_survive_in_every_format() {
    let f = fixture(44_100, 2, 3.0);
    let m = Metadata {
        title: "Çeremony 夜".into(),
        artist: "New Order".into(),
        album: "Substance".into(),
        genre: "Electronic".into(),
        year: Some(1987),
        track: Some(4),
    };
    let cover = [b"\xFF\xD8\xFF\xE0".as_slice(), &[7; 5000]].concat();
    for format in FORMATS {
        let dst = f.dir.path().join(format!("t.{}", format.extension()));
        convert(&f.src, &dst, &options(format), &|_| {}).unwrap();
        let before = left(&dst).0;
        // Writing twice proves old tags are replaced rather than stacked.
        tags::write(
            &dst,
            format,
            &Metadata {
                title: "old".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        tags::write(&dst, format, &m, Some(cover.clone())).unwrap();
        let read = tags::read(&dst).unwrap();
        assert_eq!(read.metadata, m, "{format:?}");
        assert_eq!(read.cover.as_deref(), Some(cover.as_slice()), "{format:?}");
        assert_eq!(left(&dst).0, before, "{format:?}: tagging changed the audio");
    }
}

#[test]
fn editing_tags_keeps_the_rest() {
    use lofty::{
        config::WriteOptions,
        file::TaggedFileExt,
        tag::{ItemKey, TagExt},
    };
    let f = fixture(44_100, 2, 2.0);
    for format in FORMATS {
        let dst = f.dir.path().join(format!("k.{}", format.extension()));
        convert(&f.src, &dst, &options(format), &|_| {}).unwrap();
        let mut m = Metadata {
            title: "Before".into(),
            artist: "Singer".into(),
            album: "Album".into(),
            year: Some(2001),
            track: Some(3),
            ..Default::default()
        };
        tags::write(&dst, format, &m, Some(b"\xFF\xD8\xFF\xE0 cover".to_vec())).unwrap();
        let tag = |key| {
            let file = lofty::read_from_path(&dst).unwrap();
            let text = file.primary_tag().unwrap().get_string(key).map(String::from);
            text
        };
        let mut file = lofty::read_from_path(&dst).unwrap();
        let t = file.primary_tag_mut().unwrap();
        t.insert_text(ItemKey::Composer, "Writer".into());
        t.insert_text(ItemKey::AlbumArtist, "Various Artists".into());
        t.save_to_path(&dst, WriteOptions::default()).unwrap();

        m.title = "After".into();
        m.album.clear();
        m.track = None;
        tags::write(&dst, format, &m, None).unwrap();
        let read = tags::read(&dst).unwrap();
        assert_eq!((read.metadata, read.cover), (m, None), "{format:?}");
        assert_eq!(tag(ItemKey::Composer).as_deref(), Some("Writer"), "{format:?}");
        assert_eq!(
            tag(ItemKey::AlbumArtist).as_deref(),
            Some("Various Artists"),
            "{format:?}"
        );
    }
}

#[test]
fn bad_input_is_a_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("x.mp3");
    std::fs::write(&src, b"<html>not audio</html>").unwrap();
    let e = convert(&src, &dir.path().join("y.wav"), &options(Format::Wav), &|_| {}).unwrap_err();
    assert_eq!(e.kind, engine::error::Kind::Audio);
    let f = fixture(44_100, 2, 3.0);
    for format in FORMATS {
        let o = Options {
            start: 10.0,
            end: Some(12.0),
            ..options(format)
        };
        assert!(analyze(&f.src, o.start, o.end, true).is_err());
    }
}
