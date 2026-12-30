use house::sounds::{Piece, address};
use shell::Sound;

fn piece(sound: Sound, minutes: u16) -> Piece {
    Piece::parse(&address([10, 0, 0, 200].into(), sound, minutes)).unwrap()
}

/// So many samples from second `at` on, -1..1.
fn heard(p: Piece, at: usize, seconds: usize) -> Vec<f32> {
    let mut bytes = vec![0; seconds * 44_100];
    let n = p.from(44 + at * 44_100).fill(&mut bytes);
    bytes[..n].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32_768.0).collect()
}

fn loud(all: &[f32]) -> f32 {
    (all.iter().map(|v| v * v).sum::<f32>() / all.len() as f32).sqrt()
}

#[test]
fn every_sound_is_about_as_loud_and_does_not_repeat() {
    for sound in Sound::ALL {
        let all = heard(piece(sound, 60), 0, 40);
        let (one, other) = (&all[5 * 22_050..20 * 22_050], &all[20 * 22_050..35 * 22_050]);
        for part in [one, other] {
            assert!((0.05..0.2).contains(&loud(part)), "{sound:?}: {}", loud(part));
            // Straight noise is as likely above as below, and nothing hums along.
            assert!((part.iter().sum::<f32>() / part.len() as f32).abs() < 0.01, "{sound:?}");
        }
        let alike = one.iter().zip(other).map(|(a, b)| a * b).sum::<f32>() / one.len() as f32 / loud(one) / loud(other);
        assert!(alike.abs() < 0.05, "{sound:?}: {alike}");
        let cut = all[5 * 22_050..].iter().filter(|v| v.abs() > 0.99).count();
        assert!(cut < 20, "{sound:?} is cut off {cut} times");
    }
}

#[test]
fn it_comes_in_softly_fades_out_and_ends_when_it_should() {
    let p = piece(Sound::Rain, 30);
    assert_eq!(p.length(), 44 + 30 * 60 * 44_100);
    let at = |second| loud(&heard(p, second, 1));
    // From wherever a speaker picks it up again.
    assert!(at(0) < 0.03 && at(100) < 0.03);
    let later = |second: usize| loud(&heard(p, second - 3, 4)[3 * 22_050..]);
    assert!(later(1200) > 3.0 * later(1600) && later(1600) > 5.0 * later(1770));
    assert!(heard(p, 1799, 5).len() == 22_050 && later(1799) < 0.001);
}

#[test]
fn only_what_it_gave_out_is_one_of_its_own() {
    assert_eq!(piece(Sound::Fire, 480).sound, Sound::Fire);
    for other in ["/timer.wav", "/ambiance/rain.wav", "/ambiance/rain-0.wav", "/ambiance/rain-9999.wav", "/ambiance/frogs-60.wav", "http://radio/ambiance/rain-60.mp3"] {
        assert!(Piece::parse(other).is_none(), "{other}");
    }
}
