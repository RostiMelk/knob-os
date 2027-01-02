use house::art::{SIZE, Size, Sleeves};

/// Left half red, right half blue. 300x200.
const TWO_COLORS: &[u8] = include_bytes!("two-colors.jpg");

#[test]
fn shrinks_and_squares_a_cover() {
    let mut all = Sleeves::default();
    all.put("a", TWO_COLORS).unwrap();
    for (size, side) in [(Size::Large, SIZE), (Size::Small, shell::THUMB as usize)] {
        let image = all.find("a", size).unwrap();
        assert_eq!((image.w, image.h, image.px.len()), (side as u16, side as u16, side * side));
        let at = |x: usize, y: usize| {
            let px = image.px[y * side + x];
            (px >> 11, px & 31)
        };
        for y in [0, side / 2, side - 1] {
            assert!(matches!(at(2, y), (28.., 0..4)), "{:?}", at(2, y));
            assert!(matches!(at(side - 3, y), (0..4, 28..)), "{:?}", at(side - 3, y));
        }
    }
}

#[test]
fn only_so_many_take_the_room_of_a_large_one() {
    let mut all = Sleeves::default();
    for i in 0..90 {
        all.put(&format!("{i}"), TWO_COLORS).unwrap();
    }
    let large: Vec<_> = (0..90).filter(|i| all.find(&format!("{i}"), Size::Large).is_some()).collect();
    assert_eq!(large, (58..90).collect::<Vec<_>>(), "the latest, and more than anyone can leaf through");
    assert!(all.find("0", Size::Small).is_some());
    // And it can come back.
    all.put("0", TWO_COLORS).unwrap();
    assert!(all.find("0", Size::Large).is_some());
}

#[test]
fn what_plays_stays_however_many_others_come_by() {
    let mut all = Sleeves::default();
    for name in ["before", "now"] {
        all.put(name, TWO_COLORS).unwrap();
        all.keep(name);
    }
    let shown = all.find("now", Size::Large).unwrap();
    for i in 0..200 {
        all.put(&format!("{i}"), TWO_COLORS).unwrap();
    }
    assert!(all.find("now", Size::Large) == Some(shown) && all.find("before", Size::Large).is_some());
    assert!(all.find("0", Size::Small).is_none() && all.find("199", Size::Small).is_some());
    // Something that isn't a picture takes nobody's place.
    assert!(all.put("no", b"not a picture").is_none() && all.find("no", Size::Small).is_none());
    assert!(all.put("half", &TWO_COLORS[..200]).is_none());
}
