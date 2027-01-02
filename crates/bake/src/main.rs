//! Bakes `assets/` and the apps' icons into `crates/shell/baked/`, and the page
//! people sign in through into `docs/callback`. The output is checked in, so
//! only run this after changing one of those or a manifest:
//!
//!     cargo run -p bake
//!
//! Fonts are as `gfx::font` reads them, and pictures bare little-endian RGB565.

mod faces;

use std::fs;
use std::io::Write;
use std::path::Path;

use base64::Engine;
use gfx::W;
use gfx::font::{Drawn, pack};
use gfx::photo::BAND;
use resvg::{tiny_skia, usvg};

/// The shell's own icons, by what it calls them.
const ICONS: [(&str, &str); 36] = [
    ("BACK", "arrow-left"),
    ("CHECK", "check"),
    ("DOWNLOAD", "download"),
    ("REFRESH", "refresh-cw"),
    ("LIGHT", "sun-medium"),
    ("MOTION", "motion"),
    ("MUSIC", "music"),
    ("PLAY", "play"),
    ("RING", "ring"),
    ("SPEAKER", "speaker"),
    ("WIFI", "wifi"),
    ("CROSS", "x"),
    ("WIFI_FAIR", "wifi-high"),
    ("WIFI_WEAK", "wifi-low"),
    ("LIST", "list-music"),
    ("PERSON", "user-round"),
    ("PREVIOUS", "skip-back"),
    ("NEXT", "skip-forward"),
    ("SOUND", "audio-lines"),
    ("BATTERY_LOW", "battery-low"),
    ("BATTERY_MEDIUM", "battery-medium"),
    ("BATTERY_FULL", "battery-full"),
    ("CHARGING", "battery-charging"),
    ("BELL", "bell"),
    ("BELL_OFF", "bell-off"),
    ("PLUS", "plus"),
    ("PIN", "map-pin"),
    ("BACKWARD", "backward"),
    ("FORWARD", "forward"),
    ("NIGHT", "moon"),
    ("CLOCK", "clock"),
    ("PHONE", "smartphone"),
    ("FLAME", "flame"),
    ("TROPHY", "trophy"),
    ("UNDO", "undo-2"),
    ("TRAM", "tram-front"),
];

/// And the ones that say what it's like outside.
const SKY: [(&str, &str); 14] = [
    ("SUN", "sun"),
    ("MOON", "moon"),
    ("CLOUD", "cloud"),
    ("CLOUD_SUN", "cloud-sun"),
    ("CLOUD_MOON", "cloud-moon"),
    ("RAIN", "cloud-rain"),
    ("DRIZZLE", "cloud-drizzle"),
    ("SNOW", "cloud-snow"),
    ("FOG", "cloud-fog"),
    ("LIGHTNING", "cloud-lightning"),
    ("MOON_FULL", "moon-full"),
    ("WIND", "wind"),
    ("DROPLETS", "droplets"),
    ("UMBRELLA", "umbrella"),
];

/// Where a font starts to have icons for characters.
const FIRST_ICON: u32 = 0xE000;
const FIRST_SKY: u32 = 0xE100;

/// In the font with lights.
const GLOW: char = '0';
const SHADE: char = '1';

/// As large as four of them fit around a clock.
const NUMERALS: f32 = 200.0;

/// How wide app icons, logos and covers are on the knob.
const TILE: usize = 120;
/// And covers in a list.
const THUMB: usize = 42;
/// And what's in the corner of a cover, for these.
const BADGE: usize = 34;
const BADGES: [&str; 3] = ["radio", "spotify", "podcasts"];
/// How wide app icons are on the page, for screens with two pixels per point.
const PAGE_ICON: usize = 96;

/// Drawn as a colon halfway up the digits, for times. The font's own sits on
/// the line, as it should after a word.
const TIME_COLON: char = '∶';

const EXTRA: &str = "∶£°·×ÄÅÆÉÖØÜßàáâäåæçèéêëíîïñóôöøúûüý–—‘’“”•…€";

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    // From this computer's own, so only when asked: another has other ones.
    if std::env::args().nth(1).as_deref() == Some("zones") {
        fs::write(root.join("crates/house/src/zones.txt"), zones(Path::new("/usr/share/zoneinfo"))).unwrap();
        return;
    }
    let out = root.join("crates/shell/baked");
    fs::create_dir_all(&out).unwrap();
    let save = |name: &str, bytes: Vec<u8>| {
        println!("{name:<20} {:>7} bytes", bytes.len());
        fs::write(out.join(name), bytes).unwrap();
    };

    let ttf = |name: &str| {
        let bytes = fs::read(root.join("assets/fonts").join(name)).unwrap();
        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).unwrap()
    };
    // Google Sans Flex, cut to three weights and sizes. The digits use its
    // rounded end.
    let (text, title, digits) =
        (ttf("GoogleSansFlex-Text.ttf"), ttf("GoogleSansFlex-Title.ttf"), ttf("GoogleSansFlex-Digits.ttf"));
    let all: String = (' '..='~').chain(EXTRA.chars()).collect();
    // The bigger the type, the tighter it's set.
    save("text_16.font", text_font(&text, 16.0, 0.2, &all));
    save("text_18.font", text_font(&text, 18.0, 0.1, &all));
    save("text_22.font", text_font(&text, 22.0, 0.0, &all));
    save("title_28.font", text_font(&title, 28.0, -0.4, &all));
    save("digits_84.font", text_font(&digits, 84.0, -3.0, "0123456789∶%."));
    // While nothing plays: a clock face.
    save("numerals.font", text_font(&ttf("GoogleSansFlex-Numerals.ttf"), NUMERALS, 0.0, "12369"));
    // And the time over a photo.
    save("hours.font", text_font(&ttf("GoogleSansFlex-Hours.ttf"), 120.0, -2.4, "0123456789∶"));
    // How warm it is outside.
    save("degrees.font", text_font(&digits, 108.0, -3.6, "0123456789-°"));

    for size in [18, 26, 38] {
        save(&format!("icons_{size}.font"), icon_font(&root, &ICONS, FIRST_ICON, size));
    }
    save("lights.font", lights(TILE));
    save("sky_26.font", icon_font(&root, &SKY, FIRST_SKY, 26));
    let icons = (FIRST_ICON..).zip(ICONS).chain((FIRST_SKY..).zip(SKY));
    let mut names = format!("pub const TILE: i32 = {TILE};\npub const THUMB: i32 = {THUMB};\npub const BADGE: i32 = {BADGE};\n");
    names.extend(BADGES.iter().enumerate().map(|(i, app)| format!("pub const {}_BADGE: usize = {i};\n", app.to_uppercase())));
    names += &format!("const BADGES: usize = {};\n", BADGES.len());
    names.extend(icons.map(|(code, (name, _))| format!("pub const {name}: &str = \"\\u{{{code:x}}}\";\n")));
    names += &format!("pub const GLOW: &str = \"{GLOW}\";\npub const SHADE: &str = \"{SHADE}\";\n");
    save("names.rs", names.into_bytes());

    save("track.dial", faces::track());
    save("sunburst.dial", faces::sunburst());
    let (far, places) = faces::contour();
    save("contour.far", far);
    save("contour.rs", places.into_bytes());
    let (font, places) = faces::bubbles(&root.join("assets/faces"));
    save("bubble.font", font);
    save("bubble.rs", places.into_bytes());

    let apps = manifest::load(&root.join("apps")).unwrap_or_else(|e| panic!("{e}"));
    let drawn: Vec<_> = apps.iter().map(|a| fs::read_to_string(a.folder.join("icon.svg")).unwrap()).collect();
    save("apps.txt", manifest::texts(&apps).into_bytes());
    // For the installer page.
    let page: Vec<_> = apps
        .iter()
        .zip(&drawn)
        .map(|(a, icon)| {
            let mut app = serde_json::to_value(a).unwrap();
            let png = base64::engine::general_purpose::STANDARD.encode(svg(icon, PAGE_ICON).encode_png().unwrap());
            app["icon"] = format!("data:image/png;base64,{png}").into();
            app
        })
        .collect();
    save("apps.json", serde_json::to_vec_pretty(&page).unwrap());

    let pictures = |folder: &str| -> Vec<_> {
        let mut all: Vec<_> = fs::read_dir(root.join(folder)).unwrap().map(|f| f.unwrap().path()).collect();
        all.retain(|path| path.extension().is_some_and(|e| e == "png"));
        all.sort();
        all.iter().map(|path| Picture::load(path)).collect()
    };
    // One under the other: the apps in launcher order, the sounds, and what goes
    // with songs they like. And then a bulb, off and on, sand, the
    // stations, and badges: those are last, as tiles after them wouldn't start at
    // a multiple of 16 bytes, which takes longer to draw. For a knob they're packed.
    let icons: Vec<_> = drawn.iter().map(|icon| Picture::draw(icon, 1024)).collect();
    let mut all: Vec<u8> = icons.iter().chain(&pictures("assets/sounds")).flat_map(|p| p.shrink(TILE).to_565()).collect();
    all.extend(Picture::draw(&fs::read_to_string(root.join("assets/liked.svg")).unwrap(), TILE).to_565());
    for name in ["bulb-off", "bulb"] {
        let drawn = fs::read_to_string(root.join(format!("assets/app-icons/{name}.svg"))).unwrap();
        all.extend(Picture::draw(&drawn, 1024).shrink(TILE).to_565());
    }
    all.extend(faces::sand(&root.join("assets/faces")));
    let folder = root.join("assets/stations");
    let mut stations: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(folder.join("stations.json")).unwrap()).unwrap();
    let mut listed = String::from("[\n");
    for (i, station) in stations.iter_mut().enumerate() {
        let part = |name: &str| station[name].as_str().unwrap().to_string();
        let (name, url, file, color) = (part("name"), part("url"), part("logo"), part("color"));
        let path = folder.join(format!("{file}.png"));
        all.extend(logo(&path));
        listed += &format!(
            "    Station {{ name: {name:?}, url: {url:?}, logo: Logo::Ours({i}), color: 0x{color} }},\n"
        );
        let png = base64::engine::general_purpose::STANDARD.encode(fs::read(&path).unwrap());
        station["logo"] = format!("data:image/png;base64,{png}").into();
    }
    for app in BADGES {
        let drawn = fs::read_to_string(root.join(format!("assets/app-icons/badge-{app}.svg"))).unwrap();
        all.extend(Picture::draw(&drawn, 1024).shrink(BADGE).to_565());
    }
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    packed.write_all(&all).unwrap();
    save("pictures.z", packed.finish().unwrap());
    save("pictures.565", all);
    save("stations.rs", (listed + "]\n").into_bytes());
    // For the installer page, which starts out with the same ones and has to
    // spell others with the letters there are.
    let page = serde_json::json!({ "letters": EXTRA, "stations": stations });
    save("stations.json", serde_json::to_vec_pretty(&page).unwrap());
    let demo = root.join("crates/demo/baked");
    fs::create_dir_all(&demo).unwrap();

    // Pages for phones share a style. They fetch it once, packed, and again when
    // it has another address.
    let pages = root.join("crates/house/pages");
    let read = |name: &str| fs::read_to_string(pages.join(name)).unwrap();
    let font = |name: &str| {
        let bytes = fs::read(root.join("assets/fonts").join(name)).unwrap();
        base64::engine::general_purpose::STANDARD.encode(bytes)
    };
    let house = root.join("crates/house/baked");
    fs::create_dir_all(&house).unwrap();
    let packed = |name: &str, what: &[u8]| -> String {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(what).unwrap();
        fs::write(house.join(format!("{name}.gz")), gz.finish().unwrap()).unwrap();
        // FNV-1a, which stays the same from one compiler to the next.
        let hash = what.iter().fold(0x811c9dc5_u32, |h, b| (h ^ *b as u32).wrapping_mul(0x01000193));
        format!("/{name}?{hash:08x}")
    };
    let head = |style: &str| {
        format!(
            "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1,viewport-fit=cover\">\n{style}\n"
        )
    };
    let ring = as_url(&read("ring.svg"));
    let style = read("page.css").replace("{ring}", &ring).replace("{font}", &font("GoogleSansFlex-Page.woff2"));
    // This one isn't on the knob, so it brings its own.
    let callback = head(&format!("<style>\n{style}</style>")) + &read("callback.html");
    fs::write(root.join("docs/callback/index.html"), callback).unwrap();
    fs::write(house.join("head.html"), head(&format!("<link rel=\"stylesheet\" href=\"{}\">", packed("style.css", style.as_bytes())))).unwrap();
    let photo = read("photo.html").replace("{hours}", &font("GoogleSansFlex-Hours.woff2"));
    let (page, script) = photo.split_once("<script>\n").unwrap();
    let script = packed("photo.js", script.trim_end().strip_suffix("</script>").unwrap().as_bytes());
    fs::write(house.join("photo.html"), format!("{page}<script src=\"{script}\"></script>\n")).unwrap();
    let mut listed = String::from("[\n");
    for (app, icon) in apps.iter().zip(&drawn) {
        let name = format!("{}.svg", app.id);
        listed += &format!("    ({:?}, include_bytes!(\"{name}.gz\")),\n", packed(&name, icon.as_bytes()));
    }
    fs::write(house.join("apps.rs"), listed + "]\n").unwrap();
    let mut listed = String::from("[\n");
    let faces = root.join("assets/faces/on-phone");
    for (name, light) in fs::read_to_string(faces.join("lights.txt")).unwrap().lines().filter_map(|l| l.split_once(' ')) {
        let file = format!("{}.avif", name.to_lowercase());
        let at = packed(&file, &fs::read(faces.join(&file)).unwrap());
        listed += &format!("    ({at:?}, \"#{light}\", include_bytes!(\"{file}.gz\")),\n");
    }
    fs::write(house.join("faces.rs"), listed + "]\n").unwrap();
    let icon = packed("icon.png", &svg(&read("icon.svg"), 192).encode_png().unwrap());
    let app = packed("app.json", read("app.json").replace("{icon.png}", &icon).as_bytes());
    packed("start.html", (head("").trim_end().to_owned() + "\n" + &read("start.html").replace("{ring}", &ring)).as_bytes());
    let mine = read("my-knob.html").replace("{icon.png}", &icon).replace("{app.json}", &app);
    fs::write(house.join("my-knob.html"), with_icons(&root, &mine)).unwrap();

    // Album art arrives over the network on a real one, too. One under the other.
    let (covers, shows) = (pictures("assets/covers"), pictures("assets/shows"));
    let face = Picture::draw(&fs::read_to_string(root.join("assets/faces/ida.svg")).unwrap(), TILE);
    // A photo, with something in it for the clock to stand behind.
    let drawn = |name: &str| fs::read_to_string(root.join("assets/photos").join(name)).unwrap();
    let front = drawn("balloon.svg");
    let photo = Picture::draw(&drawn("dusk.svg").replace("</svg>", &format!("{front}</svg>")), W as usize);
    fs::write(demo.join("photo.565"), photo.to_565()).unwrap();
    fs::write(demo.join("small_photo.565"), photo.shrink(W as usize / 2).to_565()).unwrap();
    let rows = |y: i32| (y * W) as usize;
    let map = svg(&front, W as usize);
    let levels = &map.pixels()[rows(BAND.y0)..rows(BAND.y1)];
    let level = |p: &tiny_skia::PremultipliedColorU8| (p.alpha() as u32 * 15 + 127) / 255;
    let packed: Vec<u8> = levels.as_chunks().0.iter().map(|[a, b]| (level(a) << 4 | level(b)) as u8).collect();
    fs::write(demo.join("photo.front"), packed).unwrap();
    for (name, size) in [("face", TILE), ("small_face", THUMB)] {
        fs::write(demo.join(format!("{name}.565")), face.shrink(size).to_565()).unwrap();
    }
    for (name, all, size) in [("covers", &covers, TILE), ("thumbs", &covers, THUMB), ("shows", &shows, TILE)] {
        let px: Vec<u8> = all.iter().flat_map(|c| c.shrink(size).to_565()).collect();
        fs::write(demo.join(format!("{name}.565")), px).unwrap();
    }
}

/// For a style, without what's said about it: `assets/icons` has the license.
fn as_url(svg: &str) -> String {
    let svg = match (svg.find("<!--"), svg.find("-->")) {
        (Some(from), Some(to)) => [&svg[..from], &svg[to + 3..]].concat(),
        _ => svg.into(),
    };
    let svg = svg.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("url(data:image/svg+xml,{})", svg.replace('%', "%25").replace('#', "%23").replace(' ', "%20").replace('"', "%27").replace('<', "%3C").replace('>', "%3E").replace('(', "%28").replace(')', "%29"))
}

/// `{icon:moon}` becomes a picture for the style of a page.
fn with_icons(root: &Path, page: &str) -> String {
    let mut parts = page.split("{icon:");
    let mut out = String::from(parts.next().unwrap());
    for part in parts {
        let (name, rest) = part.split_once('}').unwrap();
        let svg = fs::read_to_string(root.join(format!("assets/icons/{name}.svg"))).unwrap().replace("currentColor", "gray");
        out += &as_url(&svg);
        out += rest;
    }
    out
}

fn text_font(font: &fontdue::Font, px: f32, tracking: f32, chars: &str) -> Vec<u8> {
    let lines = font.horizontal_line_metrics(px).unwrap();
    let ascent = lines.ascent.round() as i32;
    let line = ascent - lines.descent.round() as i32;
    let glyphs = chars.chars().map(|c| {
        let drawn = if c == TIME_COLON { ':' } else { c };
        assert!(font.lookup_glyph_index(drawn) != 0, "the font has no {c:?}");
        let (m, coverage) = font.rasterize(drawn, px);
        let middle = |m: &fontdue::Metrics| m.ymin as f32 + m.height as f32 / 2.0;
        let raise = if c == TIME_COLON { (middle(&font.metrics('0', px)) - middle(&m)).round() as i32 } else { 0 };
        Drawn {
            code: c,
            advance: ((m.advance_width + tracking) * 16.0).round() as u16,
            w: m.width,
            h: m.height,
            x: m.xmin,
            y: ascent - m.ymin - m.height as i32 - raise,
            coverage: coverage.into_iter().map(sharpen).collect(),
        }
    });
    pack(line, glyphs.collect())
}

/// White on black looks thin when coverage is mixed without gamma.
fn sharpen(v: u8) -> u8 {
    ((v as f32 / 255.0).powf(0.8) * 255.0).round() as u8
}

/// Light from below for an icon, with a fine grain, and what makes a picture end
/// in the dark. A font has 16 steps, so the grain is also what hides those.
fn lights(size: usize) -> Vec<u8> {
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let drawn = |code: char, cover: &dyn Fn(f32, f32, f32) -> f32| {
        let mut seed = 7u32;
        let mut coverage = Vec::new();
        for i in 0..size * size {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let noise = (seed >> 16 & 255) as f32 / 255.0 - 0.5;
            let at = |v: usize| (v as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let cover = cover(at(i % size), at(i / size), noise).clamp(0.0, 1.0);
            let between = if cover > 0.0 && cover < 1.0 { noise / 15.0 } else { 0.0 };
            coverage.push(((cover + between).clamp(0.0, 1.0) * 255.0) as u8);
        }
        Drawn { code, advance: size as u16 * 16, w: size, h: size, x: 0, y: 0, coverage }
    };
    let edge = |x: f32, y: f32, from: f32| smooth(((1.0 - x.hypot(y)) / (1.0 - from)).clamp(0.0, 1.0));
    let glow = |x: f32, y: f32, noise: f32| {
        let near = (1.0 - x.hypot(y - 0.6) / 1.24).max(0.0);
        near.powf(1.25) * edge(x, y, 0.6) * (1.0 + noise * 0.3) * 1.15
    };
    pack(size as i32, vec![drawn(GLOW, &glow), drawn(SHADE, &|x, y, _| 1.0 - edge(x, y, 0.5))])
}

fn icon_font(root: &Path, all: &[(&str, &str)], first: u32, size: u32) -> Vec<u8> {
    let icons: String = (0..all.len()).map(|i| char::from_u32(first + i as u32).unwrap()).collect();
    let glyphs = icons.chars().map(|c| {
        let name = all[(c as u32 - first) as usize].1;
        let svg = fs::read_to_string(root.join(format!("assets/icons/{name}.svg"))).unwrap().replace("currentColor", "#fff");
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut map = tiny_skia::Pixmap::new(size, size).unwrap();
        let k = size as f32 / tree.size().width();
        resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
        Drawn {
            code: c,
            advance: size as u16 * 16,
            w: size as usize,
            h: size as usize,
            x: 0,
            y: 0,
            coverage: map.pixels().iter().map(|p| p.alpha()).collect(),
        }
    });
    pack(size as i32, glyphs.collect())
}

/// Every time zone a phone may call its own: name, a place in it, and when its
/// clocks change. `America/Nuuk 64.18 -51.73 <-02>2<-01>,M3.5.0/-1,M10.5.0/0`, or
/// `Asia/Calcutta =Asia/Kolkata` for another name.
fn zones(db: &Path) -> String {
    // `+5955+01045`, degrees and minutes, some with seconds.
    let degrees = |s: &str, whole: usize| {
        let part = |r: std::ops::Range<usize>| s.get(r).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let v = part(1..1 + whole) + part(1 + whole..3 + whole) / 60.0;
        if s.starts_with('-') { -v } else { v }
    };
    let tab = fs::read_to_string(db.join("zone.tab")).unwrap();
    let mut out = vec![];
    for line in tab.lines().filter(|l| !l.starts_with('#')) {
        let mut words = line.split('\t').skip(1);
        let (Some(place), Some(name)) = (words.next(), words.next()) else { continue };
        let (north, east) = place.split_at(place[1..].find(['+', '-']).unwrap() + 1);
        // How it goes on after the changes a file lists, in its last line.
        let file = fs::read(db.join(name)).unwrap();
        let rule = file.rsplit(|b| *b == b'\n').nth(1).and_then(|l| std::str::from_utf8(l).ok()).unwrap();
        out.push((name.to_string(), format!("{:.2} {:.2} {rule}", degrees(north, 2), degrees(east, 3))));
    }
    let links = fs::read_to_string(db.join("tzdata.zi")).unwrap();
    for line in links.lines() {
        let mut words = line.split(' ');
        if words.next() == Some("L")
            && let (Some(to), Some(name)) = (words.next(), words.next())
            && out.iter().any(|z| z.0 == to)
            && !out.iter().any(|z| z.0 == name)
        {
            out.push((name.to_string(), format!("={to}")));
        }
    }
    out.sort();
    out.iter().map(|(name, about)| format!("{name} {about}\n")).collect()
}

/// Already the right size and on their own ground, so every pixel stays as it is.
fn logo(path: &Path) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap())).read_info().unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    let kind = (info.width as usize, info.height as usize, info.color_type);
    assert_eq!(kind, (TILE, TILE, png::ColorType::Rgb), "{}", path.display());
    bytes.chunks(3).flat_map(|p| rgb565(p[0] as u32, p[1] as u32, p[2] as u32).to_le_bytes()).collect()
}

/// Square, in linear light, so shrinking keeps its brightness.
struct Picture {
    size: usize,
    px: Vec<[f32; 3]>,
}

fn svg(drawing: &str, size: usize) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(drawing, &usvg::Options::default(), &usvg::Resolvers::default()).unwrap();
    let mut map = tiny_skia::Pixmap::new(size as u32, size as u32).unwrap();
    let scale = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    map
}

impl Picture {
    fn load(path: &Path) -> Picture {
        let wrong = |e: &dyn std::fmt::Display| -> ! { panic!("{}: {e}", path.display()) };
        let file = std::io::BufReader::new(fs::File::open(path).unwrap_or_else(|e| wrong(&e)));
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().unwrap_or_else(|e| wrong(&e));
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap_or_else(|e| wrong(&e));
        let each = info.color_type.samples();
        if info.width != info.height || info.width < TILE as u32 || each < 3 {
            wrong(&format!("has to be a square color picture at least {TILE} pixels wide"));
        }
        // Anything see-through goes onto black, like the launcher.
        let alpha = |p: &[u8]| if each == 4 { p[3] as f32 / 255.0 } else { 1.0 };
        let px = bytes[..info.buffer_size()]
            .chunks(each)
            .map(|p| [0, 1, 2].map(|i| (p[i] as f32 / 255.0).powf(2.2) * alpha(p)))
            .collect();
        Picture { size: info.width as usize, px }
    }

    fn draw(drawing: &str, size: usize) -> Picture {
        let map = svg(drawing, size);
        let px = map.pixels().iter().map(|p| [p.red(), p.green(), p.blue()].map(|v| (v as f32 / 255.0).powf(2.2))).collect();
        Picture { size, px }
    }

    fn shrink(&self, size: usize) -> Picture {
        let step = self.size as f32 / size as f32;
        let covered = |i: usize| {
            let (from, to) = (i as f32 * step, (i + 1) as f32 * step);
            (from as usize..(to.ceil() as usize).min(self.size))
                .map(move |s| (s, (to.min(s as f32 + 1.0) - from.max(s as f32)).max(0.0)))
        };
        let mut px = Vec::with_capacity(size * size);
        for y in 0..size {
            for x in 0..size {
                let mut sum = [0.0; 3];
                for (sy, wy) in covered(y) {
                    for (sx, wx) in covered(x) {
                        let p = self.px[sy * self.size + sx];
                        (0..3).for_each(|i| sum[i] += p[i] * wx * wy);
                    }
                }
                px.push(sum.map(|v| v / (step * step)));
            }
        }
        Picture { size, px }
    }

    fn screen(v: f32) -> f32 {
        v.clamp(0.0, 1.0).powf(1.0 / 2.2)
    }

    fn to_565(&self) -> Vec<u8> {
        const BAYER: [[f32; 4]; 4] =
            [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
        let mut out = vec![];
        for (i, p) in self.px.iter().enumerate() {
            // Dithered, or soft shading turns into bands.
            let nudge = (BAYER[i / self.size % 4][i % self.size % 4] + 0.5) / 16.0;
            let level = |v: f32, most: f32| ((Picture::screen(v) * most + nudge) as u16).min(most as u16);
            let c = level(p[0], 31.0) << 11 | level(p[1], 63.0) << 5 | level(p[2], 31.0);
            out.extend(c.to_le_bytes());
        }
        out
    }
}

fn rgb565(r: u32, g: u32, b: u32) -> u16 {
    ((r * 31 + 127) / 255 << 11 | (g * 63 + 127) / 255 << 5 | (b * 31 + 127) / 255) as u16
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    #[test]
    fn a_knob_unpacks_the_pictures_everyone_else_has() {
        let baked = |name| std::fs::read(format!("{}/../shell/baked/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut out = vec![];
        flate2::read::ZlibDecoder::new(&baked("pictures.z")[..]).read_to_end(&mut out).unwrap();
        assert!(out == baked("pictures.565"));
    }
}
