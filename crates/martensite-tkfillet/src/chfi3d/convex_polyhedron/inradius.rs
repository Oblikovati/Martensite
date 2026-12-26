//! Exact Chebyshev inradius solver `max { r : n_i · x + r <= d_i }` (#699).
use super::geom::{point_dot, solve_linear_system};
use super::types::HalfSpace;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::math::{Matrix, Vector};

/// Face-count threshold up to which exact 4-plane active-set enumeration runs directly.
const ENUMERATION_LIMIT: usize = 20;
/// Maximum simplex pivots per phase for larger polyhedra.
const MAX_SIMPLEX_PIVOTS: usize = 2_000;

/// Computes the exact inscribed-ball radius `r_in` of a bounded convex polyhedron.
pub(crate) fn compute_exact_inradius(
    planes: &[HalfSpace],
    vertices: &[Point3],
    diag: f64,
) -> Option<f64> {
    if planes.len() < 4 || vertices.is_empty() {
        return None;
    }
    if planes.len() <= ENUMERATION_LIMIT {
        return exact_inradius_enumeration(planes, diag);
    }
    exact_inradius_simplex(planes, vertices, diag)
}

/// Evaluates every 4-plane active quadruple `(i, j, k, l)` via 4x4 `Gauss` elimination.
fn exact_inradius_enumeration(planes: &[HalfSpace], diag: f64) -> Option<f64> {
    let n = planes.len();
    let mut quad = [0, 1, 2, 3];
    let mut best: Option<f64> = None;
    loop {
        if let Some(r) = eval_chebyshev_quad(planes, quad, diag) {
            best = Some(best.map_or(r, |prev| prev.max(r)));
        }
        if !next_quad(&mut quad, n) {
            break;
        }
    }
    best
}

/// Advances `q` to the next lexicographic 4-subset of `0..n`.
fn next_quad(q: &mut [usize; 4], n: usize) -> bool {
    let Some(k) = (0..4).rev().find(|&k| q[k] < n - 4 + k) else {
        return false;
    };
    q[k] += 1;
    for j in (k + 1)..4 {
        q[j] = q[j - 1] + 1;
    }
    true
}

/// Solves `n_q · x + r = d_q` for `quad` and returns the verified exact clearance at `x`.
fn eval_chebyshev_quad(planes: &[HalfSpace], quad: [usize; 4], diag: f64) -> Option<f64> {
    let (a, b) = chebyshev_matrix_and_rhs(planes, quad)?;
    let sol = solve_linear_system(&a, &b, 1.0e-12)?;
    let center = Point3::new(
        *sol.value(1).ok()?,
        *sol.value(2).ok()?,
        *sol.value(3).ok()?,
    );
    let r_est = *sol.value(4).ok()?;
    let clearance = min_plane_clearance(planes, center);
    if r_est <= 0.0 || clearance <= 0.0 || clearance + 1.0e-9 * diag < r_est {
        return None;
    }
    Some(clearance)
}

fn chebyshev_matrix_and_rhs(
    planes: &[HalfSpace],
    quad: [usize; 4],
) -> Option<(Matrix<'static>, Vector<'static>)> {
    let mut a = Matrix::with_bounds(1, 4, 1, 4).ok()?;
    let mut b = Vector::with_bounds(1, 4).ok()?;
    for (idx, &pi) in quad.iter().enumerate() {
        let row = (idx + 1) as i32;
        let n = planes[pi].normal;
        a[(row, 1)] = n.x();
        a[(row, 2)] = n.y();
        a[(row, 3)] = n.z();
        a[(row, 4)] = 1.0;
        b[row] = planes[pi].offset;
    }
    Some((a, b))
}

/// Minimum signed distance `d_i - n_i · center` over all half-spaces.
fn min_plane_clearance(planes: &[HalfSpace], center: Point3) -> f64 {
    planes
        .iter()
        .map(|p| p.offset - point_dot(p.normal, center))
        .fold(f64::INFINITY, f64::min)
}

/// Four-row dual simplex tableau for `min sum d'_i y_i` s.t. `sum n_i y_i = 0, sum y_i = 1`.
struct DualSimplex {
    rows: [Vec<f64>; 5],
    basis: [usize; 4],
    real_cols: usize,
    rhs_col: usize,
}

impl DualSimplex {
    /// Initializes Phase I with 4 artificial variables at `a = [0, 0, 0, 1]`.
    fn new(planes: &[HalfSpace]) -> Self {
        let m = planes.len();
        let rhs_col = m + 4;
        let mut rows = std::array::from_fn(|_| vec![0.0; rhs_col + 1]);
        for (j, p) in planes.iter().enumerate() {
            load_plane_column(&mut rows, j, p.normal);
        }
        for (r, row) in rows.iter_mut().take(4).enumerate() {
            row[m + r] = 1.0;
        }
        rows[3][rhs_col] = 1.0;
        rows[4][rhs_col] = -1.0;
        Self {
            rows,
            basis: [m, m + 1, m + 2, m + 3],
            real_cols: m,
            rhs_col,
        }
    }

    /// Runs Bland's anti-cycling simplex pivots over columns `0..col_limit`.
    fn run_bland(&mut self, col_limit: usize) -> bool {
        for _ in 0..MAX_SIMPLEX_PIVOTS {
            let Some(enter) = (0..col_limit).find(|&c| self.rows[4][c] < -1.0e-11) else {
                return true;
            };
            let Some(leave) = self.bland_leaving_row(enter) else {
                return false;
            };
            self.pivot(leave, enter);
        }
        false
    }

    /// Selects leaving row by minimum ratio, breaking ties by smallest basic variable index.
    fn bland_leaving_row(&self, col: usize) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (r, row) in self.rows.iter().take(4).enumerate() {
            let coeff = row[col];
            if coeff <= 1.0e-12 {
                continue;
            }
            let ratio = row[self.rhs_col] / coeff;
            if is_better_leaving(best, r, ratio, &self.basis) {
                best = Some((r, ratio));
            }
        }
        best.map(|(r, _)| r)
    }

    /// Performs one Gauss-Jordan pivot at `(p_row, p_col)`.
    fn pivot(&mut self, p_row: usize, p_col: usize) {
        let inv = 1.0 / self.rows[p_row][p_col];
        for cell in &mut self.rows[p_row] {
            *cell *= inv;
        }
        let pivot_row = self.rows[p_row].clone();
        for (r, row) in self.rows.iter_mut().enumerate() {
            if r == p_row {
                continue;
            }
            let factor = row[p_col];
            eliminate_row(row, &pivot_row, factor);
        }
        self.basis[p_row] = p_col;
    }

    /// Replaces any artificial variable remaining in the basis at value 0 with a real column.
    fn drive_out_artificials(&mut self) -> bool {
        for r in 0..4 {
            if self.basis[r] < self.real_cols {
                continue;
            }
            let Some(col) = (0..self.real_cols).find(|&j| self.rows[r][j].abs() > 1.0e-11) else {
                return false;
            };
            self.pivot(r, col);
        }
        true
    }

    /// Loads Phase II reduced costs `c_j - z_j` for positive shifted offsets `costs`.
    fn init_phase_two(&mut self, costs: &[f64]) {
        self.rows[4].fill(0.0);
        for (j, &c) in costs.iter().enumerate() {
            self.rows[4][j] = c;
        }
        for (r, &b_col) in self.basis.iter().enumerate() {
            let basic_row = self.rows[r].clone();
            eliminate_row(&mut self.rows[4], &basic_row, costs[b_col]);
        }
    }
}

fn load_plane_column(rows: &mut [Vec<f64>; 5], col: usize, n: martensite_tkmath::gp::Direction3) {
    rows[0][col] = n.x();
    rows[1][col] = n.y();
    rows[2][col] = n.z();
    rows[3][col] = 1.0;
    rows[4][col] = -(n.x() + n.y() + n.z() + 1.0);
}

fn is_better_leaving(
    current: Option<(usize, f64)>,
    row: usize,
    ratio: f64,
    basis: &[usize; 4],
) -> bool {
    let Some((best_r, best_ratio)) = current else {
        return true;
    };
    if ratio < best_ratio - 1.0e-12 {
        return true;
    }
    (ratio - best_ratio).abs() <= 1.0e-12 && basis[row] < basis[best_r]
}

fn eliminate_row(target: &mut [f64], pivot: &[f64], factor: f64) {
    if factor == 0.0 {
        return;
    }
    for (dst, &src) in target.iter_mut().zip(pivot) {
        *dst -= factor * src;
    }
}

/// Solves the Chebyshev LP via 2-phase dual simplex and certifies the basis with `Gauss`.
fn exact_inradius_simplex(planes: &[HalfSpace], vertices: &[Point3], diag: f64) -> Option<f64> {
    let origin = vertex_centroid(vertices);
    let costs: Vec<f64> = planes
        .iter()
        .map(|p| p.offset - point_dot(p.normal, origin))
        .collect();
    let mut simplex = DualSimplex::new(planes);
    if !simplex.run_bland(planes.len() + 4) || -simplex.rows[4][simplex.rhs_col] > 1.0e-7 {
        return None;
    }
    if !simplex.drive_out_artificials() {
        return None;
    }
    simplex.init_phase_two(&costs);
    if !simplex.run_bland(planes.len()) {
        return None;
    }
    eval_chebyshev_quad(planes, simplex.basis, diag).or_else(|| {
        let obj = -simplex.rows[4][simplex.rhs_col];
        (obj.is_finite() && obj > 0.0).then_some(obj)
    })
}

fn vertex_centroid(vertices: &[Point3]) -> Point3 {
    let inv = 1.0 / (vertices.len() as f64);
    let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
    for v in vertices {
        sx += v.x() * inv;
        sy += v.y() * inv;
        sz += v.z() * inv;
    }
    Point3::new(sx, sy, sz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use martensite_tkmath::gp::Direction3;

    fn plane(nx: f64, ny: f64, nz: f64, offset: f64) -> HalfSpace {
        HalfSpace {
            normal: Direction3::new(nx, ny, nz).unwrap(),
            offset,
            source_faces: Vec::new(),
        }
    }

    #[test]
    fn box_inradius_matches_closed_form() {
        let planes = vec![
            plane(-1.0, 0.0, 0.0, 0.0),
            plane(1.0, 0.0, 0.0, 10.0),
            plane(0.0, -1.0, 0.0, 0.0),
            plane(0.0, 1.0, 0.0, 20.0),
            plane(0.0, 0.0, -1.0, 0.0),
            plane(0.0, 0.0, 1.0, 30.0),
        ];
        let verts = vec![Point3::new(5.0, 10.0, 15.0)];
        assert!((exact_inradius_enumeration(&planes, 40.0).unwrap() - 5.0).abs() < 1.0e-12);
        assert!((exact_inradius_simplex(&planes, &verts, 40.0).unwrap() - 5.0).abs() < 1.0e-12);
    }

    #[test]
    fn octahedron_inradius_matches_closed_form() {
        let inv_s3 = 1.0 / 3.0_f64.sqrt();
        let mut oct = Vec::new();
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    oct.push(plane(sx, sy, sz, 10.0 * inv_s3));
                }
            }
        }
        let origin = [Point3::new(0.0, 0.0, 0.0)];
        assert!((exact_inradius_enumeration(&oct, 20.0).unwrap() - 10.0 * inv_s3).abs() < 1.0e-12);
        assert!(
            (exact_inradius_simplex(&oct, &origin, 20.0).unwrap() - 10.0 * inv_s3).abs() < 1.0e-12
        );
    }

    #[test]
    fn simplex_handles_polyhedra_above_enumeration_threshold() {
        let mut planes = Vec::new();
        for sx in [-1.0, 0.0, 1.0] {
            for sy in [-1.0, 0.0, 1.0] {
                for sz in [-1.0, 0.0, 1.0] {
                    if sx != 0.0 || sy != 0.0 || sz != 0.0 {
                        planes.push(plane(sx, sy, sz, 4.0));
                    }
                }
            }
        }
        assert_eq!(planes.len(), 26);
        let r = compute_exact_inradius(&planes, &[Point3::new(0.0, 0.0, 0.0)], 10.0).unwrap();
        assert!((r - 4.0).abs() < 1.0e-12);
    }
}
