<div align="center">
  <img src="docs/screenshots/banner.png" alt="Spotiload: download, edit, and organize your music">

  <p><b>An iPhone app that turns audio you have the rights to into tagged files for Spotify's Local Files.</b></p>

  <p>
    <a href="https://github.com/jacobpowaza/Spotiload/actions/workflows/ci.yml"><img src="https://github.com/jacobpowaza/Spotiload/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-1ed760" alt="MIT licence"></a>
    <img src="https://img.shields.io/badge/iOS-16%2B-black" alt="iOS 16 or later">
    <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-1ed760" alt="Pull requests welcome"></a>
  </p>

  <p><a href="#preview">Preview</a> · <a href="#how-it-works">How it works</a> · <a href="#install">Install</a> · <a href="#build">Build</a> · <a href="#contributing">Contribute</a></p>
</div>

## What it is

Spotify can play music stored on your phone, but only if the files are tagged properly and sit in the right folder. Spotiload does that on the phone itself: paste a link or pick a file, fix the title and cover, trim it, and save it into Spotify's folder. There is no server and no account, and the audio is processed on your device.

## Preview

<div align="center">
  <img src="docs/screenshots/preview.gif" width="300" alt="Pasting a link, choosing a cover, editing details, trimming and saving a song">
</div>

<table>
  <tr>
    <td><img src="docs/screenshots/home.png" alt="The Add music screen"></td>
    <td><img src="docs/screenshots/edit.png" alt="A song's editor with its cover art, waveform and details"></td>
    <td><img src="docs/screenshots/library.png" alt="Your Library, listing the songs in Spotify's folder"></td>
  </tr>
  <tr>
    <td align="center">Add music</td>
    <td align="center">Edit and trim</td>
    <td align="center">Your library</td>
  </tr>
</table>

> [!NOTE]
> This is an early version. The audio engine is covered by tests, but the iOS parts have had limited testing across devices. Please [open an issue](../../issues) if something breaks.

## How it works

1. **Add.** Paste one or more links, or choose audio files you already have.
2. **Look up.** The engine reads the link and fills in the title, artist, artwork and other details.
3. **Edit.** Fix any detail, pick a cover, trim on the waveform, and choose a format.
4. **Convert and tag.** Audio is decoded, optionally normalized, encoded and tagged on your iPhone.
5. **Save.** The file goes into Spotify's folder and shows up under **Local Files**.

## Features

- **One link or many.** Paste a link, several links, a set or a playlist, or choose audio files you already have.
- **Details filled in.** Title, artist, album, genre, year and track number are looked up for you, and you can edit all of them.
- **Your Library.** Connect Spotify's folder once to see every local file in it. Play, search, sort, edit and delete them from one place.
- **Edit without losing quality.** Changing details or the cover leaves the audio untouched. When you trim or convert a song, the app keeps the original so you can undo it.
- **Cover art from anywhere.** Search the web for square pictures, search album catalogues, copy one from Google Images, or use your own photo.
- **Preview and trim** on the waveform.
- **Volume normalization**, so your songs play equally loud.
- **MP3, M4A, FLAC and WAV**, with a choice of quality.
- **Saving.** Save straight to Spotify's folder once it is connected, or use the Files picker.

## Supported sources

| Source | Details and artwork | Audio |
| --- | --- | --- |
| SoundCloud tracks and sets | Yes | Yes, except protected (DRM) and preview-only tracks |
| Audius tracks, playlists and albums | Yes | Yes, except gated tracks |
| Internet Archive items | Yes | Yes |
| Direct links to audio files | From the file's tags | Yes |
| Your own files | From the file's tags | Yes |
| YouTube | Yes | No. You add the audio file yourself |

**Why not YouTube audio?** YouTube's servers refuse audio to apps that don't pass its attestation check, and Spotiload doesn't try to get around that. If the video is yours, download the original from YouTube Studio or Google Takeout and add it.

### Only download what you're allowed to

The app shows the licence a track is published under, when there is one. You are responsible for what you download and for following each service's terms. SoundCloud is read through the same public interface as its website, which its terms restrict and which can change without notice.

## Install

You need an iPhone with iOS 16 or later. The app isn't on the App Store, so you install it with a tool that signs it with your Apple ID.

1. Download `Spotiload.ipa` from [Releases](../../releases/latest).
2. Install it with [Sideloadly](https://sideloadly.io) or [AltStore](https://altstore.io). With a free Apple ID, you need to re-sign it every 7 days.
3. In Spotify, go to **Settings and privacy > Apps and devices** and turn on **Local audio files**.
4. In Spotiload, open **Your Library**, tap **Connect**, and choose **On My iPhone > Spotify**.

Songs you save there appear in Spotify under **Your Library > Local Files**. Spotify recognises local files by their title, artist and album, so after changing those you may need to add the song to your playlists again.

Web picture results come from Bing, because Google doesn't answer searches made by apps. The Google tab opens Google Images itself, and you copy a picture from there. Pictures you find this way usually belong to someone.

MP3 is the default because it looks like the safest choice for Spotify on iPhone. Spotify doesn't publish a list of formats that work there.

## Build

You need [Node.js](https://nodejs.org) 22 or later and [Rust](https://rustup.rs).

```sh
npm install
npm run dev:web   # the real interface and engine in a desktop browser
npm test          # engine tests
```

### On a Mac

With Xcode installed:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
npm run ios:init
npm run ios:dev                   # run in the simulator or on a device
npm run ios:build -- --no-sign    # build an unsigned IPA
```

### On Linux

```sh
npm run ipa:linux                 # writes build/Spotiload.ipa
```

This needs an x86-64 machine and no Xcode. The first run downloads about 1.2 GB of tools into `~/.cache/spotiload-ios`. The iOS SDK comes from the [Theos](https://github.com/theos/sdks) project, and Apple's licence only permits using its SDK on Apple hardware. Don't distribute IPAs built this way. Public releases are built on a Mac by [GitHub Actions](.github/workflows/release.yml). Every push and pull request builds an IPA the same way, and pushing a version tag such as `v0.1.0` publishes it.

## How it's organized

| Path | What it does |
| --- | --- |
| `crates/engine` | Links, metadata, decoding, encoding and tagging, in Rust |
| `crates/ios-bridge` | Swift plugin for the Files picker, Spotify's folder, clipboard, in-app browser and haptics |
| `src-tauri` | The [Tauri 2](https://tauri.app) app that connects the two to the interface |
| `src` | The interface, in Svelte |

## Contributing

Contributors are welcome, whether it's a bug report, testing on your iPhone, a new source or a fix. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to get started. You don't need an iPhone or a Mac to work on the engine or the interface.

## Licence

[MIT](LICENSE). The MP3 and AAC encoders have their own licences, listed in [THIRD_PARTY.md](THIRD_PARTY.md).

Spotiload is an independent project. It isn't affiliated with or endorsed by Spotify, SoundCloud, YouTube, Audius or the Internet Archive. Cover art in the screenshots belongs to its owners.
