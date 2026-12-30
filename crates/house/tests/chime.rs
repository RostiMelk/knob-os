use house::chime::{LENGTH, ROUNDS, head, round};

#[test]
fn is_a_sound_that_goes_around() {
    let (head, round) = (head(), round());
    assert_eq!(LENGTH, head.len() + round.len() * ROUNDS);
    assert_eq!(&head[36..40], b"data");
    let samples: Vec<i16> = round.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    let loudest = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
    assert!((12_000..32_000).contains(&loudest), "{loudest}");
    // Quiet where one time ends and the next begins.
    assert!(samples[0].abs() < 50 && samples[samples.len() - 1].abs() < 300, "{}", samples[samples.len() - 1]);
}
