//! Set-associative cache with LRU replacement, as the ESP32-S3 puts between its
//! cores and the flash.

#[derive(Clone, Copy)]
struct Line {
    tag: u32,
    stamp: u32,
}

pub struct Cache {
    lines: Vec<Line>,
    ways: usize,
    sets: u32,
    shift: u32,
    clock: u32,
    last: u32,
    pub missed: u64,
}

const NONE: u32 = u32::MAX;

impl Cache {
    pub fn new(bytes: u32, ways: u32, line: u32) -> Self {
        let sets = bytes / ways / line;
        assert!(sets.is_power_of_two() && line.is_power_of_two());
        Cache {
            lines: vec![Line { tag: NONE, stamp: 0 }; (sets * ways) as usize],
            ways: ways as usize,
            sets,
            shift: line.trailing_zeros(),
            clock: 0,
            last: NONE,
            missed: 0,
        }
    }

    /// Reads from there. Says whether it wasn't here yet.
    #[inline]
    pub fn misses(&mut self, addr: u32) -> bool {
        let block = addr >> self.shift;
        if block == self.last {
            return false;
        }
        self.clock += 1;
        let set = (block & (self.sets - 1)) as usize * self.ways;
        let ways = &mut self.lines[set..set + self.ways];
        self.last = block;
        if let Some(l) = ways.iter_mut().find(|l| l.tag == block) {
            l.stamp = self.clock;
            return false;
        }
        let victim = ways.iter_mut().min_by_key(|l| if l.tag == NONE { 0 } else { l.stamp }).unwrap();
        *victim = Line { tag: block, stamp: self.clock };
        self.missed += 1;
        true
    }
}
