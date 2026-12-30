//! Codes for phones.

use gfx::{Code, List, Rect, W};

use super::{NOTE_Y, QUIET, line, note};
use crate::assets;
use crate::host::Account;
use crate::WHITE;

/// What a code for phones is on, and drawn with. They have to stay far apart:
/// cameras need the difference.
#[derive(Clone, Copy)]
pub struct Paper {
    pub card: u16,
    pub ink: u16,
    /// The rest of the screen.
    pub around: u16,
}

/// A dot of it, and the empty edge around it.
const PITCH: i32 = 5;
const MARGIN: i32 = 17;

/// `y` is its middle.
pub fn code_dots(l: &mut List, code: &'static Code, paper: Paper, y: i32, alpha: u32) {
    let side = code.side as i32 * PITCH;
    l.code((W - side) / 2, y - side / 2, PITCH, code, paper.ink, alpha);
    // One corner inside another, all around the same point.
    let far = side / 2 - 7 * PITCH / 2;
    for (dx, dy) in [(-far, -far), (far, -far), (-far, far)] {
        for (dots, round, color) in [(7, 12, paper.ink), (5, 7, paper.card), (3, 7, paper.ink)] {
            let side = dots * PITCH;
            l.round(Rect::sized(W / 2 + dx - side / 2, y + dy - side / 2, side, side), round, color, alpha);
        }
    }
}

const CARD_Y: i32 = 142;

/// How wide the card under it is.
pub fn card_size(code: &Code) -> i32 {
    code.side as i32 * PITCH + MARGIN * 2
}

/// The shape of a tile, `size` px wide.
pub fn card(l: &mut List, paper: Paper, y: i32, size: f32, alpha: u32) {
    l.squircle(W / 2 * 16, y * 16, (size * 16.0) as i32, paper.card, alpha);
}

/// On a card, where a tile would be.
pub fn code(l: &mut List, code: &'static Code, paper: Paper) {
    card(l, paper, CARD_Y, card_size(code) as f32, 32);
    code_dots(l, code, paper, CARD_Y, 32);
}

/// Something that's done on a phone, for as long as there's a network.
/// Otherwise it says what `needs` one.
pub fn scan(l: &mut List, at: Option<&'static Code>, paper: Paper, title: &str, about: &str, needs: &str) {
    let Some(at) = at else {
        return note(l, NOTE_Y, "No network", [needs, ""]);
    };
    code(l, at, paper);
    code_caption(l, title, about);
}

/// Where people sign in to Spotify, and why it didn't work.
pub fn sign_in(l: &mut List, at: &'static Code, paper: Paper, account: Account, about: &str) {
    code(l, at, paper);
    match account {
        Account::Failed => code_caption(l, "That didn’t work", "Scan to try again"),
        Account::Uninvited => code_caption(l, "Not invited yet", "Add them to your Spotify app"),
        _ => code_caption(l, "Scan to sign in", about),
    }
}

pub fn code_caption(l: &mut List, title: &str, about: &str) {
    line(l, 256, assets::TITLE_28, title, WHITE, 32);
    line(l, 284, assets::TEXT_16, about, WHITE, QUIET);
}
