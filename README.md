# knob-os

A small operating system in Rust for a round touch knob, the [Waveshare ESP32-S3-Knob-Touch-LCD-1.8](https://www.waveshare.com/product/esp32-s3-knob-touch-lcd-1.8.htm). It plays radio and Spotify on Sonos speakers, sets timers, and shows the time and weather when left alone.

It draws at 60 frames a second with its own renderer. The same code runs on the knob, in a browser and in a simulator.

**Not finished:** the assistant and updates over Wi-Fi are only mock-ups, and the web page can't flash a knob yet. [The plan](docs/plan.md) has the details and the reasons behind the design.

## Try it in a browser

Needs Node, and Rust with `rustup target add wasm32-unknown-unknown`.

```bash
./build-web.sh && open target/web/index.html
```

Scroll to turn and click to tap. Swipe up for all apps, down for a timer, and hold for the assistant.

## Try it on a knob

Needs `cargo install espup && espup install`, and a knob that already runs the [radio firmware](https://github.com/RostiMelk/knob). knob-os goes next to it, in the second app slot, and uses its Wi-Fi settings. **It controls your real speakers.**

```bash
./try-on-knob.sh         # flash and start knob-os
./try-on-knob.sh undo    # back to the radio
```

## Check a change

```bash
cargo test --release
./sim.sh check    # the emulated chip and the desktop draw the same pixels
./sim.sh perf     # modeled time per frame; fails over 16.7 ms
./sim.sh shots    # screenshots in target/shots
```

## Add an app

Copy [`apps/timer`](apps/timer): a manifest, an icon and one Rust file. Then run `cargo run -p bake`. [`crates/manifest`](crates/manifest/src/lib.rs) documents the manifest.

## Where things are

| Folder | What |
| --- | --- |
| `apps/` | The apps |
| `crates/shell` | Launcher, gestures, shared services and screen layout. No I/O |
| `crates/gfx` | Renderer |
| `crates/house` | Sonos, Spotify, time, weather and Wi-Fi setup |
| `crates/demo` | A pretend home, for the browser and simulator |
| `crates/knob` | The firmware |
| `crates/image` | The C interface the browser and simulator use |
| `crates/sim`, `crates/lx7` | The simulator and its emulated chip |
| `crates/bake`, `crates/manifest` | Turn `assets/` and `app.toml` files into what the knob reads |
| `web/` | The browser page |
| `docs/callback` | Where Spotify sends people after signing in. Published with GitHub Pages |

## Made by others

Weather from [MET Norway](https://api.met.no/) (CC BY 4.0), [Google Sans Flex](assets/fonts/LICENSE.txt) (OFL) and [Lucide](assets/icons/LICENSE) icons (ISC). Station logos and the Spotify icon belong to their owners.
