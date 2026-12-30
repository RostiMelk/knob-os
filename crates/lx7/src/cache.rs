//! Set-associative write-back cache with LRU replacement, as the ESP32-S3
//! puts between each core pair and external memory.

#[derive(Clone, Copy)]
struct Line {
    tag: u32,
    stamp: u32,
    dirty: bool,
}

pub struct Cache {
    lines: Vec<Line>,
    ways: usize,
    sets: u32,
    shift: u32,
    clock: u32,
    last: u32,
    pub hits: u64,
    pub misses: u64,
    pub writebacks: u64,
}

pub enum Access {
    Hit,
    Miss { writeback: bool },
}

const NONE: u32 = u32::MAX;

impl Cache {
    pub fn new(bytes: u32, ways: u32, line: u32) -> Self {
        let sets = bytes / ways / line;
        assert!(sets.is_power_of_two() && line.is_power_of_two());
        Cache {
            lines: vec![Line { tag: NONE, stamp: 0, dirty: false }; (sets * ways) as usize],
            ways: ways as usize,
            sets,
            shift: line.trailing_zeros(),
            clock: 0,
            last: NONE,
            hits: 0,
            misses: 0,
            writebacks: 0,
        }
    }

    #[inline]
    pub fn access(&mut self, addr: u32, write: bool) -> Access {
        let block = addr >> self.shift;
        if block == self.last && !write {
            self.hits += 1;
            return Access::Hit;
        }
        self.clock += 1;
        let set = (block & (self.sets - 1)) as usize * self.ways;
        let ways = &mut self.lines[set..set + self.ways];
        self.last = block;
        if let Some(l) = ways.iter_mut().find(|l| l.tag == block) {
            l.stamp = self.clock;
            l.dirty |= write;
            self.hits += 1;
            return Access::Hit;
        }
        let victim = ways.iter_mut().min_by_key(|l| if l.tag == NONE { 0 } else { l.stamp }).unwrap();
        let writeback = victim.tag != NONE && victim.dirty;
        *victim = Line { tag: block, stamp: self.clock, dirty: write };
        self.misses += 1;
        self.writebacks += writeback as u64;
        Access::Miss { writeback }
    }

    pub fn flush(&mut self) {
        self.lines.fill(Line { tag: NONE, stamp: 0, dirty: false });
        self.last = NONE;
    }
}
