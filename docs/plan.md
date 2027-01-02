# Plan: from one app per knob to a knob with apps

## Where this stands

| Part | State |
| --- | --- |
| Simulator, renderer, launcher, the apps and a speaker module, manifests | Works in the simulator and browser |
| Web page for choosing apps and installing | Reading, checking and writing works on a real knob, and so does starting with our own bootloader. Not tried yet: a whole install from the page |
| Running on a knob, Wi-Fi, setup with a phone | Works: `./try-on-knob.sh`. Not tried yet: joining from a real phone, and a knob that knows no network |
| Sonos | Shows rooms, groups, songs and covers. Playing, grouping and the sound of timers and alarms haven't been tried on real speakers |
| Clock and weather at rest | Works on a knob, with real time and weather |
| Spotify sign-in and playlists | Signing in works with a real account. Not tried yet: what was played lately, and playing a playlist, an album or Liked Songs on a real speaker |
| Lights | Reads real lamps through a real gateway. Not tried yet: switching one |
| Assistant | Answers recorded questions through the real OpenAI. Not tried yet: a voice in a room, and an answer on a real speaker |
| Coffee | Works in the simulator, and its questions to Sanity on made-up answers. Not tried yet: a real token |
| My Knob on a home screen | The page that says the knob is out of reach works in WebKit on a computer. Not tried yet: a real phone |
| Updates | Works on a real knob, in 37 seconds, and from the real page (0.2.0 to 0.3.0). A version that crashed and one that couldn't get online both gave way to the one before |
| The dark look: icons on black, ten clocks, the pages | Works in the simulator and in browsers. Not tried yet: on a real knob |

## Rust, not Blood

Checked on 29 December 2026.

- Blood has been public for under three weeks. It calls itself early pre-alpha, promises no compatibility between versions, and says not to use its TLS in production. The knob needs TLS for Spotify, the assistant and updates.
- The official compiler doesn't support the ESP32-S3. [Community forks do](https://github.com/anomalyco/blood/issues/3561), also on real boards, each with its own patches to the compiler.
- It wouldn't be faster. Both compile through LLVM, and the loops that matter are hand-written assembly either way. In [blood-esp's own measurements](https://github.com/nskier/blood-esp) tuned Rust and Blood are within 1%.

**What Blood does better is checking.** Property tests, a model checker and refinement types come with the language. Its ownership checker has known gaps, though, and its `requires` and `ensures` run with the program; they aren't proofs. Rust gets close with separate tools: [Kani](https://github.com/model-checking/kani) proves things about Rust code for every input within a bound. That suits `crates/shell` and `crates/gfx`, which do no I/O.

The renderer sits behind a small C interface, so trying Blood later means replacing one library. Look again once the S3 is in an official release.

## How it draws

The screen takes 12 ms to send in full, and at 60 frames a second there are 39 processor cycles for each of its pixels. That rules out drawing everything every frame.

The wire runs at 40 MHz. The panel could take 50, but the chip only makes whole fractions of 80.

1. Each frame, the app describes the whole screen as a list of shapes.
2. The engine compares the list with the last one and finds the boxes that changed.
3. Those are cut into tiles, trimmed to the round glass, and drawn in fast internal memory, by code that's there too. One tile is drawn while the previous one is sent, also from one frame to the next.
4. Fills, blends, copies and glass use the S3's vector instructions, eight pixels at a time.

### Without tearing

The panel's sync wire isn't connected, so the chip can't see where a refresh is. It can set it, though: how many lines the panel rests between refreshes takes effect when the next one starts. The firmware asks for a long rest just before each of its own frames is due and a short one just after, 60 times a second. The panel then falls in step with it by itself.

It refreshes from the bottom of the picture up. Tiles go out in the same order, each once the panel has passed that part, which leaves it a whole refresh to arrive.

Lines have to take 43 µs (`0x37` in register C2). Faster ones leave the left of the screen black.

Slow one-off work is spread out. Blurring what's behind a sheet takes about 25 ms, so it starts when a finger lands and is ready before the sheet moves.

### Times

Milliseconds on a real knob, from `./try-on-knob.sh measure`, for version 0.3.0. The look has changed since, and its times are only modeled yet. There are 16.7 for each frame.

| Scenario | 95 of 100 frames within | Slowest |
| --- | --- | --- |
| Browsing stations | 10.9 | 11.3 |
| Starting a station | 12.4 | 12.4 |
| Volume | 7.5 | 8.5 |
| Launcher | 12.9 | 16.1 |
| Opening an app | 12.2 | 15.0 |
| Rooms sheet | 12.6 | 15.6 |
| Assistant | 11.4 | 13.0 |
| Timer ringing | 14.6 | 16.3 |
| Spotify | 13.7 | 14.8 |
| Songs lined up | 14.0 | 16.6 |
| Settings | 14.8 | 15.6 |
| Coming to rest | 15.6 | 17.5 |
| Coming to rest at night | 16.3 | 18.4 |

9 of 4,363 frames are late: the very first, and a few where everything fades into the clock. A late frame shows a moment longer; nothing breaks.

`./sim.sh perf` models the same scenarios to within about half a millisecond, slowest frames within one. That takes counting what it costs to read the flash, for code and for pictures. With the drawing code in the flash, tiles half as big again and a timer that kept interrupting, 209 of those frames were late.

People aren't as careful as those scenarios. In 48 modeled rounds of random, impatient use, 26 of about 25,000 frames are late, by up to 5 ms. Real Wi-Fi traffic isn't in any of this.

When nothing moves the chip can sleep, also while something plays.

## Look

The design is the LVGL radio's, so both feel like one product. Every screen is built from the parts in [`stage`](../crates/shell/src/stage):

- One layout: a small pill on top, a 120 px tile, a title and two quieter lines. Moving between apps, only the content changes.
- Tiles have an iOS icon's outline. Rows are pills, and round marks show what's chosen.
- Volume runs around the edge from lower left to lower right. The timer and updates use sixty marks.
- The background belongs to what's on the screen. Music has the color of its cover, every other app a dark shade of the `color` in its `app.toml`.
- Home is black, with a light from below in the color of the app in the middle. Icons are lit the same way and fade into the black around them. Each is one large thing, from the app's own screens where there is one. Never a filled disc: its edge is too hard.
- Icons show how things are right now: how long is left, the next tram, how bright the lamps are. While something plays, it's the cover with the app's own icon as a badge. At rest they're the app's own. [`icons`](../crates/shell/src/icons.rs) paints them ahead, a few rows a frame, as three of them are too slow to draw while they move.

## Words

For the install page and My Knob, after Apple's [guidelines for writing](https://developer.apple.com/design/human-interface-guidelines/writing):

- Say what something does, starting with the verb: "Switch and dim IKEA lights". No slogans and no cleverness.
- Whole sentences rather than a row of short ones.
- An error says what happened, then what to do: "Couldn't connect. Check the password and try again."
- A setting describes what happens when it's on.
- The same word for the same thing: QR code, Wi-Fi, USB plug, "Couldn't".

The font differs. The radio uses Apple's San Francisco, which can't be released with this. This uses Google Sans Flex, with rounded numerals for the big times.

## Apps

This follows Pebble: one app on screen, and a small set of shared services for what outlives it.

- **Services** hold playback, the timer, the alarms, the assistant and the system state. A timer keeps running, and rings, whatever app is open.
- **Abilities** connect apps that don't know each other. Radio and Spotify need `speakers`; Sonos gives them. Another speaker app could do that instead. Sonos has no screen of its own (`screen = false`): what plays shows in the app that plays it, and the speakers are behind the pill on top of every app.
- **Manifests** say what an app is called, needs and asks for. The assistant's tools come from them too, so it can only do what's installed.

### Installing means switching on

Every knob gets the same firmware, plus a stored list such as `radio,sonos,timer`. Changing apps changes the list, with no reflash.

The alternative is loading apps as separate files, as Flipper Zero does or through WebAssembly. That lets strangers publish apps, but it costs memory, a stable interface to maintain and a security boundary. All of it takes 3.4 MB of a 3.7 MB slot, most of that the network and the system. The page shows this before an install. The manifests leave the door open for more.

### What's in front

What plays decides, unless someone is using the knob. Start a song from a phone and Spotify comes to the front; start a station and it's Radio.

- It waits until nobody has touched the knob for 5 seconds, or 20 if the music was already on when it was last used. The clock gives way at once.
- Setup, an alarm, an update, a talking assistant and the Timer app with a timer running stay where they are.
- While the knob's own room is quiet it shows what plays in another room, and controls that. Starting something here plays it at home, and a timer rings at home. A room someone chose stays for ten minutes.
- After a restart they're back where they were: in the app, or in all apps with the last one in the middle. From Settings that's all apps, too.
- The last app, station, timer length and brightness are remembered, and so are the alarms.
- An alarm needs the time, which comes from the network. After a power cut it's back once Wi-Fi is. One that came due while the knob was off doesn't ring late.
- A timer or an alarm nobody answers sounds for ten minutes.
- Departures asks [Entur](https://developer.entur.org) only while someone looks at it. A phone chooses the stops, on a page the knob serves at `/stops`; the phone searches for them itself.
- Ambiance plays recordings of rain, waves, surf, a stream, wind and a fireplace, all in the public domain. Each is a two-minute loop, on the same page as the installer. The knob fetches one when it's first played, keeps it until another is, and serves it to the speaker as a single MP3 that's as long as someone chose, up to eight hours. It turns the loudness down inside the MP3 itself, without decoding it, so it fades out by itself. It needs the internet to start, and has to stay on Wi-Fi all night.
- Coffee keeps score of who makes the coffee at an office, with the same log as the old `kaffi` app. The screen is a cup from above: black for who owes the others, with rings in the foam once they don't, and a flower of milk for heroes. Everyone has a place around the edge, by name, so a person learns where they are. Turning right pours a pot, left is a cup, and it's sent seven seconds later, for until then it can be undone. What can't be sent is kept in flash. It reads Sanity with one token that someone pastes into the page: nothing in the firmware or the repo gives access.
- An app with `unlisted = true` in its `app.toml` is only on the page for those whose address names it: `?apps=radio,coffee`. That hides it, and keeps nobody from it.
- Slip is a game for the ring: walls close in on six sides, and a click moves the arrow one side. It waits while anything is over it, and there's always a way through. A test plays 200 rounds of four minutes to make sure.
- Lights talks to IKEA's older gateway, TRÅDFRI, over the home network (CoAP over DTLS). Someone types the code on the gateway's sticker on the knob's page `/lights`, once; the knob trades it for a key of its own and forgets it. HomeKit would reach more lamps, but a gateway that's in someone's Apple Home already doesn't let anyone else in. The newer DIRIGERA doesn't speak this.
- Lights opens on the rooms, each with a switch. A room opens to dim it all at once, and from there to the lamps in it. Dimming leaves off what is, and switching a room back on brings back what was on.
- The gateway doesn't know the rooms of Apple Home. A lamp's name says its room if it starts with one, then the gateway's groups do, and on the page `/lights` people put them where they are.
- Lamps that only differ by a number are one, such as Spot 1 to 4. "All lights" is all of them, and everything on a smart plug too.
- The knob asks the lamps how they are every ten seconds while someone looks, and once a day otherwise, so the gateway doesn't forget it.
- Podcasts shows the podcasts everyone who signed in follows on Spotify, the one with the newest episode first. One that someone didn't finish goes on where they left it, and the last of those is in front of the shows. The knob keeps the place itself, of eight episodes, from what the speaker says. It can't know about what was heard on a phone: asking Spotify for that needs a permission that would make everyone sign in again.

## Setting up a knob from the browser

1. Choose apps on the page.
2. Plug in the knob, press Connect and choose it in the browser's list. The browser then remembers it. Chrome and Edge only.
3. Press Install. [esptool-js](https://github.com/espressif/esptool-js) writes over USB.
4. The rest happens on the knob: Wi-Fi, speaker and Spotify.

The knob has two chips on one USB-C socket, and the way up of the plug decides which one the cable reaches. They have USB parts from different makers, `303a` for the right one and `1a86` for the other, so the page can say "turn the plug over" before it opens anything.

An install writes our bootloader, the partitions, the firmware into the first slot, and the chosen apps as text into the sector at `0xfef000`: `apps=radio,sonos,timer`, and settings such as `spotify.client_id=…`. The record of which slot starts goes last. A knob that already has this layout keeps its Wi-Fi and sign-ins.

The radio comes with twelve stations. Someone who chooses others gets a list at `0xf00000`: names, addresses and colors in the first 8 KB, then the logos, already in the size and format the screen takes (`crates/shell/src/stations.rs` and `web/src/stations.ts`). The page finds stations in [Radio Browser](https://www.radio-browser.info), an open directory, and only offers what speakers play without HLS. A station that moves has to be chosen again.

Without a computer, the knob does it with a phone.

### First start on the knob

1. **Wi-Fi.** Turn to a network and tap it. One that's open, or that the knob knows, needs nothing more. For a password the knob shows a QR code, which joins the phone to the knob's own network, and the page there asks for just that. Settings, Wi-Fi leads to the same list.
2. **Speaker.** The knob lists what it finds. Turn and tap.
3. **Try it.** Turn, swipe up, swipe down, hold, each once. Skippable.

### My Knob

What's easier on a phone is on one page there, `http://<knob>/`, laid out like a phone's own settings: the clock, chosen by its picture, brightness, motion, the main speaker, the town, and a row for each app that has something to set. Settings on the knob shows a code for it. Codes elsewhere lead right to a part, `/photo`, `/place`, `/spotify`, `/lights` or `/stops`, and every part leads back.

`crates/house/src/my_knob.rs` puts it together. A change goes to the interface as if someone had made it there, so there's one place that decides and saves. Anyone on the home network can open it, as with a speaker's app, and then also sees the photo behind the clock.

Pages for phones share their look, `crates/house/pages/page.css`, with the one on the web, but not its code: they come from the knob. `bake` puts them together, and `docs/callback` too.

**What's on the knob's screen lights the page**, on both. There's some grain in that light, and everything else is nearly black, so there's no light version. The page finds the color by itself (`web/src/light.ts`). On the knob's pages it comes with the picture of each clock (`assets/faces/on_phone.py`), or from the photo.

My Knob has the knob on top. A part of it doesn't, as that looked like a page of its own: it has a bar with its name and the way back, the picture from the row that led there, and the same light, weaker.

The code is black on white with a clear edge because phones have to read it. Rounder squares in its corners, or loose dots around it, made it harder to scan in simulated camera pictures.

Spotify isn't part of it. The Spotify app shows its own QR code until someone has signed in. Songs playing on a Sonos speaker need no sign-in, because the speaker itself says what's on.

### Signing in to Spotify

1. Scan the code. It leads to `http://<knob>/spotify`, so the phone has to be on the same Wi-Fi.
2. The page leads to Spotify, for the household's own app there. Its Client ID was typed when knob-os was installed. If it wasn't, the page asks for it, explains how to get one, and the knob checks it with Spotify. Until someone has signed in, it can also be changed there.
3. Spotify only sends people back to an https address. That's [`docs/callback`](callback/index.html), which has a button to the knob and is published with GitHub Pages. The Spotify app has to list its address.
4. The knob keeps a token for each person, up to five, and may only read playlists and what was played lately. It's in flash, unencrypted, like the Wi-Fi password. The phone sees how signing in went.

Everyone's playlists are in one row, 24 at most, taking turns, and each says whose it is. Liked Songs come first, then what someone played lately. The last place says who's signed in. A tap there lists them, to add someone or sign one out. So does My Knob. While music plays, the row is behind the button under the song. Radio has the same button for its stations.

**Spotify doesn't list the playlists it makes for people**, such as Discover Weekly. It does say what a song was played from, so one shows up once it's been played, on any device, and the knob then remembers it. Name and cover come from Spotify's public page about it.

The speakers know only the Liked Songs of the account in the Sonos app, so those aren't everyone's own. Signing out on the knob makes it forget someone; on spotify.com they can also take back what they allowed.

The speakers play a playlist with the Spotify account linked in the Sonos app. So a private playlist of someone else may not play, and without Spotify there the knob says "Add Spotify in the Sonos app". A playlist replaces what was queued.

**Spotify's limits decide who this can be for.** An app in development mode allows five people, each added by hand, and its owner needs Premium. So nothing is built in: every household makes its own. The page that installs knob-os leads them through it, and remembers the Client ID in the browser.

## My Knob on a home screen

Phones can keep My Knob next to their apps. Three things follow from it being a page on the home network:

- **It needs a name.** The knob's address can change, so it also answers to `knob-xxxx.local` (`crates/house/src/name.rs`), and that's what gets kept.
- **It has to say when the knob is out of reach.** What usually does that, a service worker, needs HTTPS, which a knob can't have. So what opens first, `/start`, is a page that the phone may keep for a year. It looks for the knob, and leads on to My Knob or says that it isn't there. A phone short on space can throw it away, and then shows its own error.
- **An iPhone never offers it by itself.** My Knob says how instead.

## Updates

They come from the page that installs knob-os, in `crates/house/src/update.rs`.

1. A release on GitHub publishes the page, and its tag is the version. Next to the firmware is `latest.txt`: the version, size and hash, the notes of the release and of the ones before it, and a signature over all that. A knob shows what came since the version it had. Knobs don't ask GitHub itself: it sends them on to other servers, and only answers so many strangers. The public key is in the firmware; the private one is a secret of the GitHub repo. The chip can check signatures itself, but switching that on can't be undone, so the firmware does it.
2. The knob looks about once a day, and when Settings or My Knob opens, and says "Update". What's new can be read there and on My Knob, and either can start it, with at least 30% battery. With Auto-update on, as it is at first, it installs by itself: once the clock has been up and nobody has touched the knob for ten minutes, unless something plays, a timer runs, an alarm is less than fifteen minutes away or the battery is under half. Whoever comes back stops it. It restarts into the dimmed clock, without lighting up a dark room, and says what happened to whoever wakes it. A version that didn't stay isn't tried again like that.
3. It writes what arrives to the slot it isn't running from, 64 KB at a time, and reads each piece back. Only once the hash of all of it is right does that slot start next, so anything that goes wrong until here changes nothing. The first versions kept all of it in memory until then, and a knob that had been on for days had no room for that.
4. It restarts, and the new version is on trial. It stays once its interface runs and it has found `latest.txt` again, so whatever stays can always get the next one.
5. If it crashes, hangs or hasn't managed that in three minutes, the knob restarts, and the bootloader goes back to the version before. Settings then says so. The radio's bootloader can't do that, so this needs ours, which an install from the page puts there.

Wi-Fi, sign-ins, the chosen apps and settings stay. Both slots then belong to knob-os. The bootloader itself is never updated: nothing could undo that.

`KNOB_UPDATES=http://… ./build-knob.sh` builds one that looks elsewhere, to try a version before it's out.

## The assistant

It's OpenAI's realtime model, over one WebSocket (`crates/house/src/assistant`). One model hears, decides and speaks, so there's no chain of three services to wait for.

- Opening a connection takes the knob about two seconds, most of it spent on making it secret. So there's always one open, with a sign of life every ten seconds and a new one before OpenAI ends it after an hour. It costs nothing, and no sound goes over it until someone holds the knob. One that died unnoticed loses nothing: all they said goes over the next one.
- The microphone is on from the hold, whatever the connection does, and off when they're done.
- Letting go after talking asks the question right away. Who lets go sooner only opened it: then OpenAI notices when they stop, which takes about half a second longer.
- A swipe calls it off, and so does sliding the finger that holds the knob. It goes back to what it came up over: the same page of an app, the clock, or its own icon.
- While someone talks or waits, covers, playlists, the weather and the like wait too (`Patient`). The knob does all of that on one core, and a single cover can take it half a second.
- The speaker gets its connection when the hold starts, and hears about the answer just before its first sound.
- Measured on a knob with recorded questions: the first words show 1 to 1.5 seconds after the hold starts, 0.3 to 0.5 seconds behind the voice. From letting go to the first sound takes 0.7 to 1.1 seconds, nearly all of it at OpenAI. It was 1.5 to 2.7 seconds after the last word, and over 5 just after the knob started. What a speaker adds to that isn't in there.
- Apps say in their manifests what the assistant can do with them (`[[tools]]`). It does it as if someone had tapped there, and the screen says so. Nothing is said out loud for that.
- An answer is a clip over the music, only on the speaker the knob is for. The speaker starts on it while the rest is still being made, and the words appear on the screen as they come. That takes a WAV, which speakers play without knowing how long it is.
- It knows what's on the knob at that moment, as a text of a few lines, and what was said before, until nobody has said anything for two minutes. Nothing else is kept.

## What's left

**Trying what hasn't been tried**, in the table on top.

## No C++ of ours, but whose code underneath?

Espressif's Wi-Fi driver is a closed library whatever we write. What goes around it is a choice. This uses Rust alone, `esp-hal` and `esp-radio`, and not ESP-IDF: the memory and the timing are ours to decide, and one language can check all of it. The price is that `esp-radio` 1.0 is still a release candidate, and that TLS comes from elsewhere (`mbedtls-rs`).

The screen doesn't wait for any of it: the network gets the other core.

## Keep what works on the wall

The person this is for likes how the LVGL radio works day to day, so that's what a knob does when left alone:

- **Switched on**, it shows a flower that opens until the network, the time and what the speakers do are all there, and only then the app for what plays, or where they were. Without speakers it goes on 4 seconds after it's online, without a network after 12 or 20, and right away for a touch or a turn. After 7 seconds it says what it waits for. See `crates/shell/src/boot.rs`.
- **At rest** it shows the clock for 20 seconds, then the weather for 10, and so on. That starts after a minute without a touch. "Idle after" in Settings makes it 15 seconds to 10 minutes, though never less than a minute if something is paused. A running timer shows instead. The screen then has 30% of its usual light, and at least 5%.
- **It doesn't rest while someone waits for something**: an update they asked for, the assistant, a running timer, a round of Slip. With a code for a phone, departures, an alarm being set or the release notes on screen, it waits three minutes longer. "Idle after" counts from the end of all that, so they also see how it went. What someone changes on My Knob that they'd look for here lights the screen up. Apps say which it is with `stays` in `crates/shell/src/app.rs`.
- **Holding the app in the middle of all apps** picks it up. A turn of the knob moves it, or it follows the finger while the others make room, and at the edge the row comes along. It's put down by letting go, or with a tap if they let go before moving it. The knob keeps the order. An app that's new gets the place its manifest asks for, right after the app it would follow.
- **A swipe up from all apps** shows the clock right away. It then stays, even over music that's playing, until a tap or until something new starts.
- **The weather has the next twelve hours around the edge**, each where a clock has it: yellow for sun, gray for clouds, blue and longer for rain, dots for snow. The sun or the moon is where the hour hand would be, and lights up what's behind. One line says what changes next, such as "Rain at 18:00". Turning the knob goes through the next day an hour at a time, and seven seconds later it's now again. Rain and snow move, unless there's less motion in Settings.
- **There are eleven clocks**, chosen in Settings. Quarters is the one the radio has. Track, Sunburst and Contour take after Apple's faces, and Photo shows one of their own. In Sand, a rake goes around as the second hand and draws the lines behind it.
- **A photo comes from a phone**, on the page `/photo`. The clock goes at the top or the bottom. At the top there's a depth effect, off until they ask for it: what stands in front in the photo also stands in front of the clock, as on an iPhone. The phone works that out in its browser, with [U²-Net](https://github.com/xuebinqin/U-2-Net) from `assets/cutout` (5 MB to load, which the browser keeps); the photo itself only goes to the knob. While someone moves it around on the phone, the knob shows it as it would look. The phone also picks a pale color for the clock out of the photo.
- **It wakes** with a tap or two clicks of the knob, though on the weather only with a tap. That brings back the app it was in, or all apps if they had gone there, starting at the one they used last. One click only nudges the numerals, so bumping it does nothing. A swipe sideways changes between clock and weather; up and down do what they always do.
- **When something plays**, from the radio or from Spotify, it goes to that app. Nobody has to open the right one first. A TV doesn't count.
- **The light** goes from 80% to 10% at the same moment, but not while a timer runs.
- **The colors** follow the sun: morning, day, evening, and a dim blue at night and from 23 to 5.

The time comes from `time.cloudflare.com` or `pool.ntp.org`. The weather comes from [MET Norway](https://api.met.no/) (CC BY 4.0) every half hour, for the city the time zone is named after. A phone tells the knob its time zone while it sets up Wi-Fi; until then it's Oslo. Location in Settings leads a phone to `/place`, where people search for another town. The phone looks it up at [Open-Meteo](https://open-meteo.com/en/docs/geocoding-api); the knob gets the name, the zone and where it is.

`crates/house/src/zones.txt`, made by `cargo run -p bake zones`, keeps each zone's current rule, not its history. That's an hour off in Cuba in the winter of 2026, which stays on summer time that once.

Servers have to prove who they are, against the 15 authorities in `crates/knob/src/roots.pem`. The dates on certificates aren't checked.

## What the Sonos code has to get right

Two bugs people met in the LVGL radio. The interface already handles its half, with tests in `crates/shell/tests`.

**A song paused long ago kept the radio in Spotify mode.** After five minutes the screen goes back to the radio (`on_external_idle_timeout` in [its `ui.cpp`](https://github.com/RostiMelk/knob/blob/main/apps/radio/main/ui/ui.cpp)). But the speaker still says "paused, Spotify", and the next poll puts it straight back. If the song was already paused when the knob connected, the five minutes never start. Here:

- No app has a mode another app can switch. Radio always offers its stations.
- Saying the same `Event::Track` again changes nothing, so polling can't undo anything.
- When a speaker has nothing left to resume, send `State::Stopped`.

**The timer and the assistant weren't heard with the speaker in a group.** Not yet reproduced. The timer code does aim at the group's coordinator, and its tests pass, but it replaces what the group plays, tries once, and tells nobody when that fails. The assistant plays through the knob's own audio output and never through Sonos, in a group or not. Here:

- `Action::Ring` lists every room. Play the sound on each speaker by itself, as a clip over the music, not as the group's stream. That also leaves the music alone.
- If no speaker takes it, send `Event::Unheard`. The alarm then says "Ringing only here", and the knob keeps buzzing.
- Spoken answers should go to the same speakers, the same way. The answer is always on screen too.
- Test with one room, a group, a member that isn't the coordinator, a stereo pair and a TV speaker.

## What's built for speed

Both slots have to hold the whole firmware, 3.7 MB. Icons, pictures and station logos are packed in there, and unpacked once when the knob starts (`crates/knob/src/pictures.rs`). Drawing, scaling covers and decoding them are built to be fast; everything else to be small, in `crates/knob/Cargo.toml`. That takes half a megabyte off, and the drawing code comes out the same.

The price is that the compiler then makes big things on the stack and copies them to where they belong. The network's stack ran out that way once. So what's big and async goes through `crates/house/src/boxed.rs`, and 12 KB of that stack is never used, after signing in and loading everything. `memory`, sent over the cable, tells how much that is.

## Open questions

- **Internal memory.** The interface uses 125 KB, and 18 KB of code to draw it, of the chip's 512 KB. TLS and Wi-Fi run beside it, with little to spare. The glass effects are the largest part, and would be the first to cut.
- **Station logos and the Sonos and Spotify names** need a look before others use this.

## Sources

- Blood: [the compiler](https://github.com/anomalyco/blood), [blood-esp](https://github.com/nskier/blood-esp)
- Inspiration: [glass on an ESP32](https://x.com/localghost/status/2137408538947580364), [blood on an ESP32](https://x.com/gacskier/status/2137230890598318530)
- Chip timings: [ESP-DSP benchmarks](https://docs.espressif.com/projects/esp-dsp/en/latest/esp32/esp-dsp-benchmarks.html)
- App models: [PebbleOS](https://github.com/coredevices/pebbleos)
- Installing: [esptool-js](https://github.com/espressif/esptool-js), [ESP Web Tools](https://esphome.github.io/esp-web-tools/)
