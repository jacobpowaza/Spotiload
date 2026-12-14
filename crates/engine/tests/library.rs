//! Finishes a song, keeps it, then reopens and changes it, as the app does.

use engine::{folder::Folder, tags, Engine, Job, Keep};
use serde_json::json;

fn wav(seconds: u32) -> Vec<u8> {
    let len = seconds * 44_100 * 4;
    let mut v = b"RIFF".to_vec();
    v.extend((len + 36).to_le_bytes());
    v.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    v.extend(44_100u32.to_le_bytes());
    v.extend((44_100u32 * 4).to_le_bytes());
    v.extend(b"\x04\0\x10\0data");
    v.extend(len.to_le_bytes());
    v.extend((0..len / 2).flat_map(|i| (((i * 700) as i16) / 4).to_le_bytes()));
    v
}

fn job(title: &str) -> serde_json::Value {
    json!({
        "options": { "format": "mp3", "quality": 192, "start": 1.0, "end": 3.0, "normalize": false },
        "metadata": { "title": title, "artist": "Someone", "year": 2020 },
        "cover": "/9j/4AAA",
    })
}

fn keep(title: &str, url: &str) -> Keep {
    let mut k = job(title);
    k["url"] = url.into();
    k["thumb"] = "/9j/4BBB".into();
    serde_json::from_value(k).unwrap()
}

fn spotify(dir: &std::path::Path) -> Folder {
    let path = dir.join("Spotify");
    std::fs::create_dir_all(&path).unwrap();
    Folder {
        path,
        name: "Spotify".into(),
    }
}

async fn names(engine: &Engine, folder: &Folder) -> Vec<String> {
    let mut names: Vec<_> = engine
        .files(folder)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.entry.name)
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn kept_songs_can_be_reopened_and_changed() {
    let dir = tempfile::tempdir().unwrap();
    let start = || Engine::new(dir.path().join("cache"), dir.path().join("library")).unwrap();
    let engine = start();
    let (opened, _) = engine.open_file("a.wav", wav(4)).await.unwrap();
    let convert = |j| serde_json::from_value::<Job>(j).unwrap();
    engine.convert(opened.id, convert(job("First"))).await.unwrap();
    let song = engine.keep(opened.id, keep("First", "https://a.test/1")).await.unwrap();
    let folder = spotify(dir.path());
    engine.save(&folder, &[opened.id], true).await.unwrap();

    // It outlives the item and a restart.
    engine.close(opened.id);
    drop(engine);
    let engine = start();
    assert_eq!(engine.library().unwrap().len(), 1);
    let again = engine.reopen(&song.key).await.unwrap();
    assert_eq!(again.song.details.metadata.title, "First");
    assert_eq!(again.song.details.options.end, Some(3.0));
    assert_eq!(again.song.saved, Some(folder.place("Someone - First.mp3")));
    assert!(
        (again.audio.duration - 4.0).abs() < 0.01,
        "the whole source is kept, not the trim"
    );
    assert!(again.cover.unwrap().starts_with("data:image/jpeg"));

    // Changing it updates the entry and remembers where the old copy is.
    let done = engine.convert(again.id, convert(job("Second"))).await.unwrap();
    assert_eq!(done.filename, "Someone - Second.mp3");
    let read = tags::read(&engine.output(again.id).unwrap()).unwrap();
    assert_eq!(read.metadata.title, "Second");
    let changed = engine.keep(again.id, keep("Second", "https://a.test/1")).await.unwrap();
    assert_eq!(changed.key, song.key);
    engine.save(&folder, &[again.id], true).await.unwrap();
    assert_eq!(names(&engine, &folder).await, ["Someone - Second.mp3"]);
    assert_eq!(
        engine.files(&folder).await.unwrap()[0].song.as_deref(),
        Some(song.key.as_str())
    );
    assert!(!engine.thumb(&song.key).is_empty());

    // The same link again updates the entry; another link adds one.
    let (other, _) = engine.open_file("b.wav", wav(2)).await.unwrap();
    let same = engine.keep(other.id, keep("Third", "https://a.test/1")).await.unwrap();
    assert_eq!(same.key, song.key);
    let (new, _) = engine.open_file("c.wav", wav(2)).await.unwrap();
    engine.keep(new.id, keep("Fourth", "")).await.unwrap();
    let titles: Vec<_> = engine
        .library()
        .unwrap()
        .into_iter()
        .map(|s| s.details.metadata.title)
        .collect();
    assert_eq!(titles, ["Fourth", "Third"]);

    engine.forget(&song.key).unwrap();
    assert_eq!(engine.library().unwrap().len(), 1);
    for bad in ["..", "", "../cache", "1/../.."] {
        assert!(
            engine.forget(bad).is_err() && engine.reopen(bad).await.is_err(),
            "{bad}"
        );
    }
    assert!(dir.path().join("cache").exists());
}

/// Makes "Someone - {title}.mp3", copied into the folder under `name`.
async fn add(engine: &Engine, folder: &Folder, title: &str, name: &str) {
    let (o, _) = engine.open_file("a.wav", wav(4)).await.unwrap();
    engine
        .convert(o.id, serde_json::from_value(job(title)).unwrap())
        .await
        .unwrap();
    let to = folder.path.join(name);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(engine.output(o.id).unwrap(), to).unwrap();
    engine.close(o.id);
}

async fn edit(engine: &Engine, folder: &Folder, name: &str, title: &str, replace: bool) {
    let (o, audio) = engine.open_from(folder, name).await.unwrap();
    assert_eq!(audio.embedded.unwrap().artist, "Someone");
    let job = json!({
        "options": { "format": "mp3", "quality": null, "start": 0.0, "end": null, "normalize": false },
        "metadata": { "title": title, "artist": "Someone" },
    });
    let done = engine
        .convert(o.id, serde_json::from_value(job).unwrap())
        .await
        .unwrap();
    assert!(done.untouched);
    engine.save(folder, &[o.id], replace).await.unwrap();
    engine.close(o.id);
}

#[tokio::test]
async fn files_in_the_folder_can_be_changed() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(dir.path().join("cache"), dir.path().join("library")).unwrap();
    let folder = spotify(dir.path());
    add(&engine, &folder, "One", "Someone - One.mp3").await;
    add(&engine, &folder, "Mine", "my own name.MP3").await;
    add(&engine, &folder, "Deep", "Artist/Album/Someone - Deep.mp3").await;
    for (name, data) in [("notes.txt", "x"), (".hidden.mp3", "x"), ("broken.mp3", "not audio")] {
        std::fs::write(folder.path.join(name), data).unwrap();
    }

    let files = engine.files(&folder).await.unwrap();
    assert_eq!(files.len(), 4, "{files:?}");
    let one = files.iter().find(|f| f.entry.name == "Someone - One.mp3").unwrap();
    assert_eq!(one.entry.metadata.title, "One");
    assert!((one.entry.duration - 2.0).abs() < 0.1, "{}", one.entry.duration);
    assert!(one.song.is_none());
    assert!(!engine.file_cover(&folder, &one.entry.name).await.unwrap().is_empty());
    assert_eq!(
        engine.file_preview(&folder, &one.entry.name).await.unwrap().0,
        "audio/mpeg"
    );
    assert!(engine.open_from(&folder, "broken.mp3").await.is_err());

    // A file named after its song follows the title. Names chosen by the user stay.
    edit(&engine, &folder, "Someone - One.mp3", "Two", true).await;
    edit(&engine, &folder, "my own name.MP3", "Renamed", true).await;
    edit(&engine, &folder, "Artist/Album/Someone - Deep.mp3", "Deeper", true).await;
    let after = [
        "Artist/Album/Someone - Deeper.mp3",
        "Someone - Two.mp3",
        "broken.mp3",
        "my own name.mp3",
    ];
    assert_eq!(names(&engine, &folder).await, after);
    let mine = tags::read(&folder.path.join("my own name.mp3")).unwrap();
    assert_eq!(mine.metadata.title, "Renamed");

    // Another song with the same name is never overwritten.
    edit(&engine, &folder, "my own name.mp3", "Two", false).await;
    assert!(names(&engine, &folder)
        .await
        .contains(&"Someone - Two 2.mp3".to_string()));
    edit(&engine, &folder, "Someone - Two 2.mp3", "Two", true).await;
    assert_eq!(names(&engine, &folder).await.len(), 5);

    engine.delete_file(&folder, "Someone - Two 2.mp3").unwrap();
    assert_eq!(names(&engine, &folder).await, after);
    for bad in [
        "",
        "..",
        "../library",
        "../cache/x.mp3",
        "/etc/passwd",
        "notes.txt",
        "gone.mp3",
    ] {
        assert!(engine.delete_file(&folder, bad).is_err(), "{bad}");
        assert!(engine.open_from(&folder, bad).await.is_err(), "{bad}");
    }
    let hidden = std::fs::read_dir(&folder.path).unwrap().flatten().count();
    assert_eq!(hidden, 6, "no temporary files are left behind");
}

#[tokio::test]
async fn a_stranger_with_the_same_name_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(dir.path().join("cache"), dir.path().join("library")).unwrap();
    let folder = spotify(dir.path());
    let (o, _) = engine.open_file("a.wav", wav(4)).await.unwrap();
    let convert = |t| serde_json::from_value::<Job>(job(t)).unwrap();
    engine.convert(o.id, convert("Song")).await.unwrap();
    let song = engine.keep(o.id, keep("Song", "")).await.unwrap();
    engine.save(&folder, &[o.id], true).await.unwrap();
    engine.close(o.id);

    // The user swaps the file for another one with the same name.
    let path = folder.path.join("Someone - Song.mp3");
    std::fs::write(&path, vec![0; 100]).unwrap();
    assert!(engine.files(&folder).await.unwrap()[0].song.is_none());
    let again = engine.reopen(&song.key).await.unwrap();
    engine.convert(again.id, convert("Song")).await.unwrap();
    engine.save(&folder, &[again.id], true).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), vec![0; 100]);
    assert_eq!(
        names(&engine, &folder).await,
        ["Someone - Song 2.mp3", "Someone - Song.mp3"]
    );

    // Deleting the app's own copy also removes the library entry.
    engine.delete_file(&folder, "Someone - Song 2.mp3").unwrap();
    assert!(engine.library().unwrap().is_empty());
}
