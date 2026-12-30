//! Turns apps/*/app.toml into the `Module` enum, its table, and the struct
//! that holds one of each app.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps").canonicalize().unwrap();
    println!("cargo::rerun-if-changed={}", apps.display());
    let all = match manifest::load(&apps) {
        Ok(all) => all,
        Err(e) => {
            println!("cargo::error={e}");
            return;
        }
    };

    let mut o = String::new();
    let shown = || all.iter().filter(|m| m.screen);
    for m in shown() {
        writeln!(o, "#[path = {:?}] mod {}_app;", m.folder.join("app.rs"), m.id).unwrap();
    }
    writeln!(o, "#[derive(Clone, Copy, PartialEq, Eq, Debug)] #[repr(u8)] pub enum Module {{").unwrap();
    all.iter().for_each(|m| writeln!(o, "{},", m.ident()).unwrap());
    writeln!(o, "}}\nimpl Module {{ pub const ALL: [Module; {}] = [", all.len()).unwrap();
    all.iter().for_each(|m| writeln!(o, "Module::{},", m.ident()).unwrap());
    let bits = |of: fn(&manifest::Manifest) -> bool| {
        all.iter().enumerate().filter(|(_, m)| of(m)).fold(0u32, |bits, (i, _)| bits | 1 << i)
    };
    let (system, screens, pretends) = (bits(|m| m.system), bits(|m| m.screen), bits(|m| m.pretends));
    writeln!(o, "]; }}\nconst SYSTEM: u32 = {system};\nconst SCREENS: u32 = {screens};\nconst PRETENDS: u32 = {pretends};\npub static MODULES: [Manifest; {}] = [", all.len()).unwrap();
    for m in &all {
        let list = |a: &[manifest::Ability]| a.iter().map(|a| format!("Ability::{a:?},")).collect::<String>();
        writeln!(
            o,
            "Manifest {{ id: {:?}, name: {:?}, tagline: {:?}, \
             gives: &[{}], shows: {}, role: {}, tools: &[{}] }},",
            m.id, m.name, m.tagline, list(&m.gives),
            m.shows.map_or("None".into(), |s| format!("Some(Shows::{s:?})")),
            m.role.map_or("None".into(), |r| format!("Some(Role::{r:?})")),
            m.tools.iter().map(tool).collect::<String>(),
        )
        .unwrap();
    }
    writeln!(o, "];\npub struct Apps {{").unwrap();
    shown().for_each(|m| writeln!(o, "{0}: {0}_app::AppMain,", m.id).unwrap());
    writeln!(o, "}}\nimpl Apps {{ pub const fn new() -> Apps {{ Apps {{").unwrap();
    shown().for_each(|m| writeln!(o, "{0}: {0}_app::AppMain::new(),", m.id).unwrap());
    writeln!(o, "}} }}\npub fn get(&mut self, m: Module) -> &mut dyn App {{ match m {{").unwrap();
    shown().for_each(|m| writeln!(o, "Module::{} => &mut self.{},", m.ident(), m.id).unwrap());
    writeln!(o, "_ => unreachable!(\"it has no screen\") }} }}\npub fn event(&mut self, e: &Event, s: &mut Services) {{").unwrap();
    shown().for_each(|m| writeln!(o, "self.{}.event(e, s);", m.id).unwrap());
    writeln!(o, "}} }}").unwrap();
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("registry.rs"), o).unwrap();

    // Their icons, and what the page says of them, are baked by a separate tool.
    println!("cargo::rerun-if-changed=baked/apps.txt");
    if std::fs::read_to_string("baked/apps.txt").unwrap_or_default() != manifest::texts(&all) {
        println!("cargo::error=apps have changed: run `cargo run -p bake`");
    }
}

fn tool(t: &manifest::Tool) -> String {
    let parameters = t.parameters.iter().map(|(name, about)| format!("({name:?}, {about:?}),")).collect::<String>();
    format!("Tool {{ name: {:?}, about: {:?}, parameters: &[{parameters}] }},", t.name, t.about)
}
