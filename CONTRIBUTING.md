# Contributing to Spotiload

Thanks for helping. Bug reports, device testing, documentation and code are all welcome.

## Reporting a bug

[Open an issue](https://github.com/jacobpowaza/Spotiload/issues/new/choose) with your iPhone model, iOS version, what you did and what happened. Include the link that failed if it's public.

## Setting up

You need [Node.js](https://nodejs.org) 22 or later and [Rust](https://rustup.rs). An iPhone or Mac isn't needed for engine or interface work.

```sh
npm install
npm run dev:web   # interface and engine in a desktop browser
```

For iOS builds, see [Build](README.md#build) in the README.

## Before opening a pull request

Run what CI runs:

```sh
npm run build
cargo fmt --all --check
npm test
```

- Keep each pull request to one change.
- Add a test when you change the engine.
- Say what you tested, and on which device if it touches iOS.

## Scope

Spotiload doesn't accept changes that get around DRM, sign-in walls, attestation checks or other access controls.

## Licence

Contributions are released under the [MIT licence](LICENSE).
