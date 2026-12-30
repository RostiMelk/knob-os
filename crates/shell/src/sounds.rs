//! What there is to fall asleep to. The host makes the sound.

use gfx::Image;

use crate::assets::sound_picture;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Rain,
    Waves,
    Stream,
    Wind,
    Fire,
    Noise,
}

impl Sound {
    pub const ALL: [Sound; 6] = [Sound::Rain, Sound::Waves, Sound::Stream, Sound::Wind, Sound::Fire, Sound::Noise];

    pub fn name(self) -> &'static str {
        match self {
            Sound::Rain => "Rain",
            Sound::Waves => "Waves",
            Sound::Stream => "Stream",
            Sound::Wind => "Wind",
            Sound::Fire => "Fireplace",
            Sound::Noise => "Brown noise",
        }
    }

    /// In addresses, and as the name of its picture in `assets/sounds`.
    pub fn id(self) -> &'static str {
        match self {
            Sound::Rain => "rain",
            Sound::Waves => "waves",
            Sound::Stream => "stream",
            Sound::Wind => "wind",
            Sound::Fire => "fire",
            Sound::Noise => "noise",
        }
    }

    pub fn picture(self) -> Image {
        sound_picture(self as usize)
    }
}
