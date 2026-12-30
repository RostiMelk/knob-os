use house::art::{Album, SIZE, lighter};

/// Left half red, right half blue. 300x200.
const TWO_COLORS: &[u8] = include_bytes!("two-colors.jpg");

#[test]
fn shrinks_and_squares_a_cover() {
    let mut album = Album::default();
    let image = album.add("a", TWO_COLORS).unwrap();
    assert_eq!((image.w, image.h, image.px.len()), (SIZE as u16, SIZE as u16, SIZE * SIZE * 2));
    let at = |x: usize, y: usize| {
        let i = (y * SIZE + x) * 2;
        let px = u16::from_ne_bytes([image.px[i], image.px[i + 1]]);
        (px >> 11, px & 31)
    };
    for y in [0, 60, 119] {
        assert!(matches!(at(5, y), (28.., 0..4)), "{:?}", at(5, y));
        assert!(matches!(at(114, y), (0..4, 28..)), "{:?}", at(114, y));
    }
}

#[test]
fn keeps_the_last_few() {
    let mut album = Album::default();
    for i in 0..7 {
        album.add(&format!("{i}"), TWO_COLORS).unwrap();
    }
    assert!(album.find("0").is_none() && album.find("1").is_some() && album.find("6").is_some());
    // Something that isn't a picture takes nobody's place.
    assert!(album.add("8", b"not a picture").is_none() && album.find("8").is_none());
    assert!(album.add("9", &TWO_COLORS[..200]).is_none());
}

#[test]
fn asks_for_the_smaller_one() {
    assert_eq!(lighter("https://i.scdn.co/image/ab67616d0000b273abc"), "http://i.scdn.co/image/ab67616d00001e02abc");
    assert_eq!(lighter("http://10.0.0.1:1400/getaa?x"), "http://10.0.0.1:1400/getaa?x");
}
