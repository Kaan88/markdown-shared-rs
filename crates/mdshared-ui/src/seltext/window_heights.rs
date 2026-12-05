//! Prefix sums of unrounded window heights in device pixels. Estimates and measurements
//! use the same tree. The caller owns both the source ranges and the decision to measure.

#[derive(Clone, Debug, Default)]
pub(super) struct Heights {
    sums: Vec<f64>,
    leaves: usize,
    len: usize,
}

impl Heights {
    pub fn new(values: impl ExactSizeIterator<Item = f64>) -> Self {
        let len = values.len();
        let leaves = len.next_power_of_two();
        let mut sums = vec![0.0; 2 * leaves];
        for (slot, value) in sums[leaves..].iter_mut().zip(values) {
            *slot = value;
        }
        for i in (1..leaves).rev() {
            sums[i] = sums[i * 2] + sums[i * 2 + 1];
        }
        Self { sums, leaves, len }
    }

    pub fn height(&self, index: usize) -> f64 {
        self.sums[self.leaves + index]
    }

    pub fn set(&mut self, index: usize, value: f64) {
        let mut i = self.leaves + index;
        self.sums[i] = value;
        while i > 1 {
            i /= 2;
            self.sums[i] = self.sums[i * 2] + self.sums[i * 2 + 1];
        }
    }

    pub fn total(&self) -> f64 {
        self.sums[1]
    }

    pub fn top(&self, index: usize) -> f64 {
        let mut i = self.leaves + index;
        let mut y = 0.0;
        while i > 1 {
            if !i.is_multiple_of(2) {
                y += self.sums[i - 1];
            }
            i /= 2;
        }
        y
    }

    pub fn find(&self, mut y: f64) -> (usize, f64) {
        if y >= self.total() {
            let last = self.len - 1;
            return (last, y - self.top(last));
        }
        let mut i = 1;
        while i < self.leaves {
            i *= 2;
            if y >= self.sums[i] {
                y -= self.sums[i];
                i += 1;
            }
        }
        (i - self.leaves, y)
    }
}
