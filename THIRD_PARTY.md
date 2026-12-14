# Third-party software

Spotiload's own code is MIT licensed. Built apps also contain the libraries below, which keep their own licences. `Cargo.lock` and `package-lock.json` list every dependency and exact version.

| Component | Used for | Licence |
| --- | --- | --- |
| [LAME](https://lame.sourceforge.io), through `mp3lame-sys` | MP3 encoding | LGPL. The app links it statically, so anyone distributing a build must also make the source available so it can be relinked. This repository does that. |
| [Fraunhofer FDK AAC](https://github.com/mstorsjo/fdk-aac), through `fdk-aac-sys` | M4A encoding | Fraunhofer's own licence. It grants no patent rights, so check whether you need an AAC patent licence before distributing. |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | Decoding | MPL-2.0 |
| [Tauri](https://tauri.app) | App framework | MIT or Apache-2.0 |
| [Svelte](https://svelte.dev) | Interface | MIT |

Most other Rust dependencies are MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 or Unicode-3.0.
