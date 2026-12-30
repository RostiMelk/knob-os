//! Sounds to fill a room with. The host makes the sound.

use gfx::Image;

use crate::assets::sound_picture;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Rain,
    Waves,
    Surf,
    Stream,
    Wind,
    Fire,
    Noise,
}

impl Sound {
    pub const ALL: [Sound; 7] = [Sound::Rain, Sound::Waves, Sound::Surf, Sound::Stream, Sound::Wind, Sound::Fire, Sound::Noise];

    pub fn name(self) -> &'static str {
        match self {
            Sound::Rain => "Rain",
            Sound::Waves => "Waves",
            Sound::Surf => "Surf",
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
            Sound::Surf => "surf",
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
