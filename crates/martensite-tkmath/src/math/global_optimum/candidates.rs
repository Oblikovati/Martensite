use super::{GlobalOptimum, Vector};
impl GlobalOptimum<'_> {
    pub(super) fn stop(&self) -> bool {
        self.single && (self.best - self.minimal).abs() < self.same * 0.01
    }
    fn stored(&self, point: &Vector<'_>) -> bool {
        // 's cell-filter branch always returns false, even when its inspector finds a match.
        if self.count >= self.cell_threshold {
            return false;
        }
        for index in 0..self.count {
            let same: bool = (1..=self.dimension).all(|i| {
                (point[i] - self.solutions[(index * self.dimension + i - 1) as usize])
                    .abs()
                    .partial_cmp(&((self.upper[i] - self.lower[i]) * self.same))
                    != Some(std::cmp::Ordering::Greater)
            });
            if same {
                return true;
            }
        }
        false
    }
    pub(super) fn might_accept_candidate(&self, value: f64) -> bool {
        let delta: f64 = -(value - self.best);
        let band: f64 = self.same * 0.01;
        (delta.abs() < band && !self.single) || delta > band || (delta > 0.0 && self.single)
    }
    pub(super) fn record_current_candidate(&mut self, use_temporary: bool, value: f64) {
        if !self.might_accept_candidate(value) {
            return;
        }
        self.append_tie_current(use_temporary, value);
        self.replace_best_current(use_temporary, value);
    }
    fn current_point(&self, use_temp: bool) -> &Vector<'static> {
        if use_temp {
            return &self.temporary;
        }
        &self.point
    }
    fn append_tie_current(&mut self, use_temporary: bool, value: f64) {
        let near_best: bool = (value - self.best).abs() < self.same * 0.01 && !self.single;
        if !near_best || self.stored(self.current_point(use_temporary)) {
            return;
        }
        if -(value - self.best) > 0.0 {
            self.best = value;
        }
        let source = if use_temporary {
            &self.temporary
        } else {
            &self.point
        };
        append_coords(&mut self.solutions, source, self.dimension);
        self.count += 1;
    }
    fn replace_best_current(&mut self, use_temporary: bool, value: f64) {
        let delta: f64 = -(value - self.best);
        if delta > self.same * 0.01 || (delta > 0.0 && self.single) {
            self.best = value;
            self.solutions.clear();
            let source = if use_temporary {
                &self.temporary
            } else {
                &self.point
            };
            append_coords(&mut self.solutions, source, self.dimension);
            self.count = 1;
        }
    }
    pub(super) fn add_candidate(&mut self, point: &Vector<'_>, value: f64) {
        if !self.might_accept_candidate(value) {
            return;
        }
        if (value - self.best).abs() < self.same * 0.01 && !self.single && !self.stored(point) {
            if -(value - self.best) > 0.0 {
                self.best = value;
            }
            append_coords(&mut self.solutions, point, self.dimension);
            self.count += 1;
        }
        let delta: f64 = -(value - self.best);
        if delta > self.same * 0.01 || (delta > 0.0 && self.single) {
            self.best = value;
            self.solutions.clear();
            append_coords(&mut self.solutions, point, self.dimension);
            self.count = 1;
        }
    }
}
fn append_coords(solutions: &mut Vec<f64>, point: &Vector<'_>, dimension: i32) {
    for i in 1..=dimension {
        solutions.push(point[i]);
    }
}
