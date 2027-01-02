use std::fs;
use std::path::PathBuf;

const GOOD: &str = "name = \"Lamp\"\ntagline = \"Lights\"\nabout = \"Dims a lamp.\"\ncolor = \"#ffc42e\"\nsystem = true\n";

/// An `apps` folder holding just these, as (folder, app.toml).
fn apps(test: &str, all: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    for (id, toml) in all {
        let folder = root.join(id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("app.toml"), toml).unwrap();
        fs::write(folder.join("icon.svg"), "").unwrap();
        fs::write(folder.join("app.rs"), "").unwrap();
    }
    root
}

fn error(test: &str, all: &[(&str, &str)]) -> String {
    manifest::load(&apps(test, all)).unwrap_err()
}

#[test]
fn a_good_one_loads_with_its_folder_as_id() {
    let all = manifest::load(&apps("good", &[("lamp", GOOD)])).unwrap();
    assert_eq!((all[0].id.as_str(), all[0].system), ("lamp", true));
    assert_eq!(all[0].rgb(), Some(0xffc42e));
}

#[test]
fn mistakes_are_named_with_their_file() {
    let e = error("typo", &[("lamp", &GOOD.replace("tagline", "tagLine"))]);
    assert!(e.contains("lamp/app.toml") && e.contains("tagLine"), "{e}");
    let e = error("long", &[("lamp", &GOOD.replace("Lamp", "Living room lamp"))]);
    assert!(e.contains("12 characters"), "{e}");
    let e = error("gray", &[("lamp", &GOOD.replace("#ffc42e", "yellow"))]);
    assert!(e.contains("like #2b93ff"), "{e}");
    let e = error("nowhere", &[("lamp", &GOOD.replace("system = true", ""))]);
    assert!(e.contains("a group"), "{e}");
}

#[test]
fn apps_have_to_fit_together() {
    let needy = GOOD.replace("system = true", "group = \"listen\"\nneeds = [\"speakers\"]");
    assert!(error("needs", &[("lamp", GOOD), ("needy", &needy)]).contains("no app gives"));
    let tool = format!("{GOOD}\n[[tools]]\nname = \"dim\"\nabout = \"Dim it\"\n");
    assert!(error("tools", &[("lamp", &tool), ("other", &tool)]).contains("two apps"));
}
