use house::art::{SIZE, Size, Sleeves, lighter};

/// Left half red, right half blue. 300x200.
const TWO_COLORS: &[u8] = include_bytes!("two-colors.jpg");

#[test]
fn shrinks_and_squares_a_cover() {
    let mut all = Sleeves::default();
    all.put("a", TWO_COLORS).unwrap();
    for (size, side) in [(Size::Large, SIZE), (Size::Small, shell::THUMB as usize)] {
        let image = all.find("a", size).unwrap();
        assert_eq!((image.w, image.h, image.px.len()), (side as u16, side as u16, side * side * 2));
        let at = |x: usize, y: usize| {
            let i = (y * side + x) * 2;
            let px = u16::from_ne_bytes([image.px[i], image.px[i + 1]]);
            (px >> 11, px & 31)
        };
        for y in [0, side / 2, side - 1] {
            assert!(matches!(at(2, y), (28.., 0..4)), "{:?}", at(2, y));
            assert!(matches!(at(side - 3, y), (0..4, 28..)), "{:?}", at(side - 3, y));
        }
    }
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

#[test]
fn asks_for_no_more_than_it_draws() {
    let album = "https://i.scdn.co/image/ab67616d0000b273abc";
    assert_eq!(lighter(album, Size::Large), "http://i.scdn.co/image/ab67616d00001e02abc");
    assert_eq!(lighter(album, Size::Small), "http://i.scdn.co/image/ab67616d00004851abc");
    assert_eq!(lighter("https://mosaic.scdn.co/300/ab", Size::Large), "http://mosaic.scdn.co/300/ab");
    for other in ["http://10.0.0.1:1400/getaa?x", "https://example.com/image/ab67616d0000b273abc", "no address"] {
        assert_eq!(lighter(other, Size::Small), other);
    }
}
