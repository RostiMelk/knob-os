# knob-os

![Fourteen round knobs showing songs, weather, clocks, radio stations, departures and timers](docs/wall.webp)

A small operating system in Rust for a round touch knob, the [Waveshare ESP32-S3-Knob-Touch-LCD-1.8](https://www.waveshare.com/product/esp32-s3-knob-touch-lcd-1.8.htm). It plays radio and Spotify on Sonos speakers, sets timers, fills a room with rain or waves, has a game, and shows the time and weather when left alone.

It draws at 60 frames a second with its own renderer. The same code runs on the knob, in a browser and in a simulator.

**[Try it, and install it, in your browser](https://rostimelk.github.io/knob-os/)**

**Not finished:** updates over Wi-Fi are only a mock-up. [The plan](docs/plan.md) has the details and the reasons behind the design.

## Install it

Open [the page](https://rostimelk.github.io/knob-os/) in Chrome or Edge on a computer, plug in the knob, choose apps and press Install. It replaces what's on the knob. If the page asks you to turn the plug over, do: the knob has two chips, and the way up decides which one the cable reaches.

Everything after that happens on the knob: Wi-Fi, speaker and Spotify. **It controls your real speakers.**

The assistant needs your own OpenAI key. The microphone is on from when you hold the knob until you stop talking, and only then is anything sent to OpenAI.

## Build the page

Needs Node, and Rust with `rustup target add wasm32-unknown-unknown`.

```bash
./build-web.sh && open target/web/index.html
```

Scroll to turn and click to tap. Swipe up for all apps, where holding one moves it, and once more for the clock, down for a timer, and hold for the assistant.

## Build the firmware

Needs `cargo install espup && espup install`, and a knob that already runs the [radio firmware](https://github.com/RostiMelk/knob). knob-os goes next to it, in the second app slot, and uses its Wi-Fi settings.

```bash
./try-on-knob.sh         # flash and start knob-os
./try-on-knob.sh undo    # back to the radio
```

## Check a change

```bash
cargo test --release
./sim.sh check    # the emulated chip understands our code, and draws what the desktop does
./sim.sh perf     # modeled time per frame; fails if a tenth of them take over 16.7 ms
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
| `crates/sky` | Paints the weather behind the clock |
| `crates/demo` | A pretend home, for the browser and simulator |
| `crates/knob` | The firmware, and one that only times frames |
| `crates/image` | The C interface the browser and simulator use |
| `crates/sim`, `crates/lx7` | The simulator and its emulated chip |
| `crates/bake`, `crates/manifest` | Turn `assets/` and `app.toml` files into what the knob reads |
| `web/` | The browser page |
| `docs/callback` | Where Spotify sends people after signing in |
| `.github/workflows` | Tests every change, and publishes the page with its firmware |

## Made by others

Weather from [MET Norway](https://api.met.no/) (CC BY 4.0), towns from [GeoNames](https://www.geonames.org) through [Open-Meteo](https://open-meteo.com) (both CC BY 4.0), [Google Sans Flex](assets/fonts/LICENSE.txt) (OFL) and [Lucide](assets/icons/LICENSE) icons (ISC). Stations to choose from come from [Radio Browser](https://www.radio-browser.info), their logos through [wsrv.nl](https://wsrv.nl). [Astryx](https://astryx.atmeta.com) (MIT) and [esptool-js](https://github.com/espressif/esptool-js) (Apache 2.0) on the page, and [U²-Net](assets/cutout/README.md) (Apache 2.0) for the depth effect. The sounds of Ambiance are [field recordings](assets/sounds/CREDITS.md) in the public domain. Station logos, album and podcast covers and the Spotify icon belong to their owners.
