mod common;

use std::cell::RefCell;

use common::Household;
use embassy_futures::block_on;
use embassy_futures::select::select;
use embassy_time::Timer;
use house::link::Front;
use house::pages::{Reply, Request};
use house::photo::{Album, MOST, PAGE, Studio, run};
use shell::gfx::photo::{BAND, FRONT};
use shell::gfx::{Rect, W, rgb};
use shell::knob::Host;
use shell::{Modules, Shell};

/// Left half red, right half blue. 300x200.
const TWO_COLORS: &[u8] = include_bytes!("two-colors.jpg");

#[derive(Default)]
struct Drawer(RefCell<Option<Vec<u8>>>);

impl Album for Drawer {
    fn load(&self) -> Option<Vec<u8>> {
        self.0.borrow().clone()
    }

    async fn save(&self, photo: &[u8]) {
        *self.0.borrow_mut() = Some(photo.into());
    }
}

fn post(studio: &Studio, bytes: &[u8]) -> bool {
    send(studio, bytes, "")
}

fn send(studio: &Studio, bytes: &[u8], query: &str) -> bool {
    let ask = Request { method: "POST", path: PAGE, query, body: "", bytes, from: 0 };
    match studio.answer(&ask) {
        Reply::Json(_) => true,
        Reply::Bad(_) => false,
        _ => panic!("not an answer to a photo"),
    }
}

fn sent(front: Option<&[u8]>) -> Vec<u8> {
    [&[front.is_some() as u8, 255, 220, 204], front.unwrap_or_default(), TWO_COLORS].concat()
}

/// What the knob shows after a while.
fn after(album: &Drawer, studio: &Studio) -> Option<shell::Photo> {
    shown(album, studio).services.photo
}

fn shown(album: &Drawer, studio: &Studio) -> Box<Shell> {
    let home = Household::usual();
    block_on(select(run(&home, album, studio), Timer::after_millis(400)));
    let mut shell = Box::new(Shell::new(Modules::from_ids("radio")));
    Front::new().tick(&mut shell, 0);
    shell
}

#[test]
fn a_photo_shows_and_is_still_there_after_a_restart() {
    let (album, studio) = (Drawer::default(), Studio::new());
    // One pixel in the first row is in front, and one in the last.
    let mut front = vec![0; FRONT];
    front[20] = 0xf0;
    front[FRONT - 30] = 0x0f;
    assert!(post(&studio, &sent(Some(&front))));
    for photo in [after(&album, &studio), after(&album, &Studio::new())] {
        let photo = photo.unwrap();
        assert_eq!(photo.ink, rgb(0xffdccc));
        for (image, side) in [(photo.picture.full, W as usize), (photo.picture.half, W as usize / 2)] {
            assert_eq!((image.w as usize, image.px.len()), (side, side * side));
            let (left, right) = (image.px[side * 9 + 5], image.px[side * 10 - 5]);
            assert!(left >> 11 > 27 && left & 31 < 5 && right >> 11 < 5 && right & 31 > 27, "{left:x} {right:x}");
        }
        assert_eq!(photo.picture.front.unwrap().bounds, Rect { x0: 40, x1: W - 58, ..BAND });
    }
    let mut plain = sent(None);
    for low in [false, true] {
        plain[0] = low as u8 * 2;
        assert!(post(&studio, &plain));
        let photo = after(&album, &studio).unwrap();
        assert_eq!((photo.picture.front.is_none(), photo.low), (true, low));
    }
    // One they only try takes nothing's place.
    plain[0] = 0;
    assert!(send(&studio, &plain, "try"));
    let shell = shown(&album, &studio);
    assert_eq!([shell.services.trial, shell.services.photo].map(|p| p.unwrap().low), [false, true]);
    assert!(after(&album, &Studio::new()).unwrap().low);
}

#[test]
fn anything_else_is_turned_away() {
    let studio = Studio::new();
    let whole = sent(Some(&[0; FRONT]));
    assert!(!post(&studio, b""));
    assert!(!post(&studio, TWO_COLORS), "without what comes before it");
    assert!(!post(&studio, &whole[..FRONT]));
    assert!(!post(&studio, &[&[3], &whole[1..]].concat()));
    assert!(!post(&studio, &[whole, vec![0; MOST]].concat()));
}
