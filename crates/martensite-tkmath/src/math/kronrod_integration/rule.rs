use super::{Function, KronrodSingleIntegration, Vector};

const SMALL_HALF: usize = 16;
const STACK_HALF: usize = 64;

struct Rule<'a> {
    weights: &'a [f64],
    nodes: &'a [f64],
    gauss: &'a [f64],
    first: &'a mut [f64],
    second: &'a mut [f64],
    half: usize,
    middle: f64,
    radius: f64,
    gauss_value: f64,
}
impl KronrodSingleIntegration {
    /// Evaluates the supplied rule with partial outputs on failure; `KronrodSingleIntegration::gk_rule(&mut f,a,b,&gp,&gw,&kp,&kw,&mut v,&mut e)`.
    #[allow(clippy::too_many_arguments)]
    pub fn gk_rule(
        f: &mut impl Function,
        lower: f64,
        upper: f64,
        _gauss_points: &Vector<'_>,
        gauss_weights: &Vector<'_>,
        nodes: &Vector<'_>,
        weights: &Vector<'_>,
        value: &mut f64,
        error: &mut f64,
    ) -> bool {
        let half = ((nodes.length() + 1) / 2) as usize;
        Self::gk_rule_slices(
            f,
            lower,
            upper,
            gauss_weights.values(),
            nodes.values(),
            weights.values(),
            half,
            value,
            error,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn gk_rule_slices(
        f: &mut impl Function,
        lower: f64,
        upper: f64,
        gauss_weights: &[f64],
        nodes: &[f64],
        weights: &[f64],
        half: usize,
        value: &mut f64,
        error: &mut f64,
    ) -> bool {
        let mut small_first = [0.0_f64; SMALL_HALF];
        let mut small_second = [0.0_f64; SMALL_HALF];
        let mut stack_first;
        let mut stack_second;
        let mut heap_first;
        let mut heap_second;
        let (first_buf, second_buf): (&mut [f64], &mut [f64]) = if half <= SMALL_HALF {
            (&mut small_first[..half], &mut small_second[..half])
        } else if half <= STACK_HALF {
            stack_first = [0.0_f64; STACK_HALF];
            stack_second = [0.0_f64; STACK_HALF];
            (&mut stack_first[..half], &mut stack_second[..half])
        } else {
            heap_first = vec![0.0; half];
            heap_second = vec![0.0; half];
            (&mut heap_first, &mut heap_second)
        };
        let mut rule: Rule<'_> = Rule {
            weights,
            nodes,
            gauss: gauss_weights,
            first: first_buf,
            second: second_buf,
            half,
            middle: 0.5 * (upper + lower),
            radius: 0.5 * (upper - lower),
            gauss_value: 0.0,
        };
        *value = 0.0;
        let mut index: usize = 2;
        while index < half {
            if !rule.pair(f, index, value, true) {
                return false;
            }
            index += 2;
        }
        let mut center: f64 = 0.0;
        if !f.value(rule.middle, &mut center) {
            return false;
        }
        *value += center * weights[half - 1];
        if index == half {
            rule.gauss_value += center * gauss_weights[half / 2 - 1];
        }
        for index in (1..half).step_by(2) {
            if !rule.pair(f, index, value, false) {
                return false;
            }
        }
        rule.finish(center, value, error);
        true
    }
}
impl Rule<'_> {
    #[inline]
    fn pair(&mut self, f: &mut impl Function, index: usize, value: &mut f64, gauss: bool) -> bool {
        let offset: f64 = self.radius * self.nodes[index - 1];
        let mut first: f64 = 0.0;
        let mut second: f64 = 0.0;
        if !f.value(self.middle + offset, &mut first) || !f.value(self.middle - offset, &mut second)
        {
            return false;
        }
        self.first[index] = first;
        self.second[index] = second;
        if gauss {
            self.gauss_value += (first + second) * self.gauss[index / 2 - 1];
        }
        *value += (first + second) * self.weights[index - 1];
        true
    }
    #[inline]
    fn finish(&self, center: f64, value: &mut f64, error: &mut f64) {
        let half = self.half;
        let mean: f64 = 0.5 * *value;
        let mut asc: f64 = (center - mean).abs() * self.weights[half - 1];
        for index in 1..half {
            asc += self.weights[index - 1]
                * ((self.first[index] - mean).abs() + (self.second[index] - mean).abs());
        }
        asc *= self.radius;
        *value *= self.radius;
        let gauss_value: f64 = self.gauss_value * self.radius;
        *error = (*value - gauss_value).abs();
        if asc != 0.0 && *error != 0.0 {
            let ratio = 200.0 * *error / asc;
            if ratio < 1.0 {
                let scaled: f64 = asc * martensite_cmath::pow(ratio, 1.5);
                if scaled < *error {
                    *error = scaled;
                }
            }
        }
    }
}
