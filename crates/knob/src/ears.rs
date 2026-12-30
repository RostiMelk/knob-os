//! The microphone. Its chip only runs while someone listens to it.

use alloc::alloc::handle_alloc_error;
use alloc::vec;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::cell::RefCell;

use embassy_time::Instant;
use esp_alloc::{HEAP, MemoryCapability};
use esp_hal::dma::aligned::DmaAlignedMut;
use esp_hal::dma::{DmaDescriptor, DmaRxStreamBuf};
use esp_hal::i2s::master::{I2s, PdmConfig, PdmRxConfig, PdmSlotMode};
use esp_hal::time::Rate;
use esp_println::println;
use house::assistant::{RATE, Tuning};

/// 42 ms each.
const PIECES: usize = 32;
const PIECE: usize = 2 * 1024;
/// What it says before this is only the sound of it starting up.
const WAKES_MS: u64 = 120;

pub struct Ears {
    parts: RefCell<knob::Ears<'static>>,
    /// Which piece is where. The DMA can only read that on the chip.
    pieces: *mut [DmaDescriptor; PIECES],
    /// More than a second, as making a secret with a server holds up everything
    /// else on this core.
    sound: *mut [u8; PIECES * PIECE],
}

impl Ears {
    pub fn new(parts: knob::Ears<'static>) -> Ears {
        let layout = Layout::new::<[DmaDescriptor; PIECES]>();
        // SAFETY: it isn't empty.
        let pieces = unsafe { HEAP.alloc_caps(MemoryCapability::Internal.into(), layout) }.cast::<[DmaDescriptor; PIECES]>();
        if pieces.is_null() {
            handle_alloc_error(layout);
        }
        // SAFETY: it was made for this.
        unsafe { pieces.write([DmaDescriptor::EMPTY; PIECES]) };
        // The chip forgets what it knew of this memory by whole lines, so
        // nobody else's may be on one of them.
        #[repr(align(64))]
        #[derive(Clone)]
        struct Line(#[allow(dead_code)] [u8; 64]);
        let sound = vec![Line([0; 64]); PIECES * PIECE / 64].leak().as_mut_ptr().cast();
        Ears { parts: RefCell::new(parts), pieces, sound }
    }
}

impl house::assistant::Ears for Ears {
    // There's only ever one who listens, and that's what it's for.
    #[allow(clippy::await_holding_refcell_ref)]
    async fn listen(&self, mut hear: impl FnMut(&[i16])) {
        let mut parts = self.parts.borrow_mut();
        let ready = Instant::now().as_millis() + WAKES_MS;
        let (mut tuning, mut tuned) = (Tuning::default(), Vec::new());
        loop {
            // SAFETY: both stay forever, and nobody else has them: `parts` is
            // ours, and whatever used them before has stopped by now.
            let (pieces, sound) = unsafe { (&mut *self.pieces, &mut *self.sound) };
            // SAFETY: `new` put both where that's true.
            let (pieces, sound) = unsafe { (DmaAlignedMut::new_unchecked(&mut pieces[..]), DmaAlignedMut::new_unchecked(&mut sound[..])) };
            let buffer = DmaRxStreamBuf::new(pieces, sound).expect("it fits");
            let knob::Ears { i2s, dma, clock, data } = parts.reborrow();
            let rate = Rate::from_hz(RATE as u32);
            let config = PdmConfig::rx_only(PdmRxConfig::new_pcm_default(rate, PdmSlotMode::Mono));
            let microphone = match I2s::new_pdm(i2s, dma, config) {
                Ok(i2s) => i2s.into_async().i2s_rx.with_clk(clock).with_din(data).build(),
                Err(e) => return println!("no microphone: {e}"),
            };
            let Ok(mut stream) = microphone.read(buffer) else { return println!("no microphone") };
            loop {
                if stream.wait_for_available_async().await.is_err() {
                    // Everything else took too long. The rest is worth hearing.
                    println!("missed some of it");
                    break;
                }
                loop {
                    let some = stream.peek();
                    let n = some.len();
                    if n == 0 {
                        break;
                    }
                    // SAFETY: any two bytes make a sample.
                    let (_, samples, _) = unsafe { some.align_to::<i16>() };
                    tuned.clear();
                    tuned.extend(samples.iter().map(|s| tuning.tune(*s)));
                    if Instant::now().as_millis() >= ready {
                        hear(&tuned);
                    }
                    stream.consume(n);
                }
            }
        }
    }
}
