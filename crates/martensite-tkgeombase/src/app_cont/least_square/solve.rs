// (the resolution) at .

//! The resolution part of the `LeastSquare` constructor: the right-hand
//! side, the direct solution without constraint, and the elimination of the pass
//! and tangency poles before solving for the free ones.
use super::{Evaluation, LeastSquare, matrix};
use crate::app_cont::cont_matrices::{ibp_matrix, ibt_matrix, inv_m_matrix, m_matrix};
use crate::app_cont::function::Function;
use crate::app_par_curves::Constraint;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::math::{Matrix, Vector};

// Whether the tangent pole follows the first pole or precedes the last one.
#[derive(Clone, Copy)]
enum TangentSide {
    Add,
    Subtract,
}

// The poles solved for: rows `bdeb..=bfin` of the pole matrix.
struct FreeRows {
    bdeb: i32,
    bfin: i32,
}

impl LeastSquare {
    // `B(c, .) += sum_i TheWeights(i) VB(c, i) myPoints(i, .)`, accumulated directly
    // into `b`'s contiguous row slices.
    pub(super) fn right_hand_side(
        &self,
        weights: &Vector<'_>,
        mut b: Matrix<'static>,
    ) -> Matrix<'static> {
        let nbcol = self.nbcol() as usize;
        let nbdiscret = self.my_nbdiscret as usize;
        let classe = (self.my_degre + 1) as usize;
        let w = weights.as_slice();
        let vb = self.my_vb.cells();
        let vb_stride = self.my_vb.col_size();
        let pts = self.my_points.cells();
        let pts_stride = self.my_points.col_size();
        let b_stride = b.col_size();
        let b_cells = b.cells_mut();
        for c in 0..classe {
            let vb_row = &vb[c * vb_stride..c * vb_stride + nbdiscret];
            let b_row = &mut b_cells[c * b_stride..c * b_stride + nbcol];
            for i in 0..nbdiscret {
                let coeff = w[i] * vb_row[i];
                let pt_row = &pts[i * pts_stride..i * pts_stride + nbcol];
                for j in 0..nbcol {
                    b_row[j] += pt_row[j] * coeff;
                }
            }
        }
        b
    }

    // No constraint: `myPoles = InvM B`, with the stored inverse mass matrix.
    pub(super) fn solve_free(&mut self, b: &Matrix<'_>) -> Result<(), Failure> {
        let classe: i32 = self.my_degre + 1;
        let mut inv_m: Matrix<'static> = matrix([1, classe], [1, classe], 0.0)?;
        inv_m_matrix(classe, &mut inv_m)?;
        self.add_product(
            &inv_m,
            b,
            FreeRows {
                bdeb: 1,
                bfin: classe,
            },
        );
        Ok(())
    }

    // `myPoles(i, .) += sum_j ib(i, j) rhs(j, .)` for `i, j` in the free rows, the
    // loop order of both retained solutions.
    fn add_product(&mut self, ib: &Matrix<'_>, rhs: &Matrix<'_>, rows: FreeRows) {
        let nbcol = self.nbcol() as usize;
        let ib_row_lo = ib.lower_row();
        let ib_col_lo = ib.lower_col();
        let ib_stride = ib.col_size();
        let ib_cells = ib.cells();
        let rhs_row_lo = rhs.lower_row();
        let rhs_col0 = (1 - rhs.lower_col()) as usize;
        let rhs_stride = rhs.col_size();
        let rhs_cells = rhs.cells();
        let poles_row_lo = self.my_poles.lower_row();
        let poles_col0 = (1 - self.my_poles.lower_col()) as usize;
        let poles_stride = self.my_poles.col_size();
        let poles_cells = self.my_poles.cells_mut();
        for i in rows.bdeb..=rows.bfin {
            let p_row = &mut poles_cells[((i - poles_row_lo) as usize) * poles_stride + poles_col0..]
                [..nbcol];
            let ib_row = &ib_cells[((i - ib_row_lo) as usize) * ib_stride..];
            for j in rows.bdeb..=rows.bfin {
                let ibij = ib_row[(j - ib_col_lo) as usize];
                let r_row = &rhs_cells[((j - rhs_row_lo) as usize) * rhs_stride + rhs_col0..]
                    [..nbcol];
                for k in 0..nbcol {
                    p_row[k] += ibij * r_row[k];
                }
            }
        }
    }

    // Fixes the constrained end poles, removes them from the right-hand side, then
    // solves for the free poles.
    pub(super) fn solve_constrained(
        &mut self,
        ssp: &dyn Function,
        u: [f64; 2],
        [first_c, last_c]: [Constraint; 2],
        mut b: Matrix<'static>,
        arrays: &mut Evaluation,
    ) -> Result<(), Failure> {
        let classe: i32 = self.my_degre + 1;
        let mut m: Matrix<'static> = matrix([1, classe], [1, classe], 0.0)?;
        m_matrix(classe, &mut m)?;
        let is_fixed =
            |c: Constraint| matches!(c, Constraint::PassPoint | Constraint::TangencyPoint);
        if is_fixed(first_c) {
            self.fix_end_pole(ssp, 1, u[0], u, arrays)?;
            self.fix_end_pole_period(1, 1, 3 * self.my_nb_p + 2 * self.my_nb_p2d)?;
        }
        if is_fixed(last_c) {
            self.fix_end_pole(ssp, classe, u[1], u, arrays)?;
            // Natively only the first two coordinates of the last pole are brought
            // back into the period of the last sample (a preserved quirk).
            self.fix_end_pole_period(classe, self.my_nbdiscret, 2)?;
        }
        let rows: FreeRows =
            self.eliminate_constraints(ssp, u, [first_c, last_c], &m, &mut b, arrays);
        if rows.bdeb <= rows.bfin {
            self.solve_free_rows(&m, &b, rows)?;
        }
        Ok(())
    }

    // Subtracts the fixed poles from the right-hand side, in the retained order: the
    // first then the last pass point, then the first then the last tangency.
    fn eliminate_constraints(
        &mut self,
        ssp: &dyn Function,
        u: [f64; 2],
        [first_c, last_c]: [Constraint; 2],
        m: &Matrix<'_>,
        b: &mut Matrix<'static>,
        arrays: &mut Evaluation,
    ) -> FreeRows {
        let classe: i32 = self.my_degre + 1;
        let mut rows = FreeRows {
            bdeb: 1,
            bfin: classe,
        };
        if first_c == Constraint::PassPoint {
            rows.bdeb = 2;
            self.subtract_poles(m, b, &[1]);
        }
        if last_c == Constraint::PassPoint {
            rows.bfin = self.my_degre;
            self.subtract_poles(m, b, &[classe]);
        }
        if first_c == Constraint::TangencyPoint {
            rows.bdeb = 3;
            ssp.d1(u[0], &mut arrays.tab_v2d, &mut arrays.tab_v);
            let coeff: f64 = (u[1] - u[0]) / f64::from(self.my_degre);
            self.set_tangent_pole([2, 1], coeff, TangentSide::Add, arrays);
            self.subtract_poles(m, b, &[1, 2]);
        }
        if last_c == Constraint::TangencyPoint {
            rows.bfin = classe - 2;
            ssp.d1(u[1], &mut arrays.tab_v2d, &mut arrays.tab_v);
            let (cl1, coeff): (i32, f64) =
                (self.my_degre, (u[1] - u[0]) / f64::from(self.my_degre));
            self.set_tangent_pole([cl1, classe], coeff, TangentSide::Subtract, arrays);
            self.subtract_poles(m, b, &[classe, cl1]);
        }
        rows
    }

    // `B(i, .) -= sum myPoles(p, .) M(i, p)` over the fixed pole rows `poles`, summed
    // left to right before the subtraction as natively.
    fn subtract_poles(&self, m: &Matrix<'_>, b: &mut Matrix<'static>, poles: &[i32]) {
        let nbcol = self.nbcol() as usize;
        let classe = (self.my_degre + 1) as usize;
        let m_stride = m.col_size();
        let m_cells = m.cells();
        let p_stride = self.my_poles.col_size();
        let p_cells = self.my_poles.cells();
        let b_stride = b.col_size();
        let b_cells = b.cells_mut();
        match poles {
            [p] => {
                let p_idx = (*p - 1) as usize;
                let p_row = &p_cells[p_idx * p_stride..p_idx * p_stride + nbcol];
                for i in 0..classe {
                    let mip = m_cells[i * m_stride + p_idx];
                    let b_row = &mut b_cells[i * b_stride..i * b_stride + nbcol];
                    for k in 0..nbcol {
                        b_row[k] -= p_row[k] * mip;
                    }
                }
            }
            [p, q] => {
                let p_idx = (*p - 1) as usize;
                let q_idx = (*q - 1) as usize;
                let p_row = &p_cells[p_idx * p_stride..p_idx * p_stride + nbcol];
                let q_row = &p_cells[q_idx * p_stride..q_idx * p_stride + nbcol];
                for i in 0..classe {
                    let mip = m_cells[i * m_stride + p_idx];
                    let miq = m_cells[i * m_stride + q_idx];
                    let b_row = &mut b_cells[i * b_stride..i * b_stride + nbcol];
                    for k in 0..nbcol {
                        b_row[k] -= p_row[k] * mip + q_row[k] * miq;
                    }
                }
            }
            _ => {}
        }
    }

    // Pole row `row` = pole row `from` + or - the derivative times `coeff` (the retained
    // `Coeff = (U1 - U0) / Deg`): added after the first pole, subtracted before the last.
    fn set_tangent_pole(
        &mut self,
        [row, from]: [i32; 2],
        coeff: f64,
        side: TangentSide,
        arrays: &Evaluation,
    ) {
        let mut i2: i32 = 1;
        for k in 1..=self.my_nb_p {
            let v = arrays.tab_v[k];
            for (col, derivative) in (i2..).zip([v.x(), v.y(), v.z()]) {
                self.shift_pole([row, from, col], derivative * coeff, side);
            }
            i2 += 3;
        }
        for k in 1..=self.my_nb_p2d {
            let v = arrays.tab_v2d[k];
            for (col, derivative) in (i2..).zip([v.x(), v.y()]) {
                self.shift_pole([row, from, col], derivative * coeff, side);
            }
            i2 += 2;
        }
    }

    // `myPoles(row, col) = myPoles(from, col) +/- step`.
    fn shift_pole(&mut self, [row, from, col]: [i32; 3], step: f64, side: TangentSide) {
        let base: f64 = self.my_poles[(from, col)];
        self.my_poles[(row, col)] = match side {
            TangentSide::Add => base + step,
            TangentSide::Subtract => base - step,
        };
    }

    // `B2 = M B` on the free rows, the inverse normal matrix of the free poles, then
    // `myPoles += IBP B2`; the fit is done from here.
    fn solve_free_rows(
        &mut self,
        m: &Matrix<'_>,
        b: &Matrix<'_>,
        rows: FreeRows,
    ) -> Result<(), Failure> {
        let classe: i32 = self.my_degre + 1;
        let mut b2: Matrix<'static> = matrix([rows.bdeb, rows.bfin], [1, b.upper_col()], 0.0)?;
        for i in rows.bdeb..=rows.bfin {
            for j in 1..=classe {
                let coeff: f64 = m[(i, j)];
                for k in 1..=self.nbcol() {
                    b2[(i, k)] += b[(j, k)] * coeff;
                }
            }
        }
        let ibp: Matrix<'static> = free_normal_inverse(m, &rows, classe)?;
        self.my_done = true;
        self.add_product(&ibp, &b2, rows);
        Ok(())
    }
}

// The inverse of `MP^T MP` for the free columns of M: stored for two pass or two
// tangency points (classes <= 26), computed otherwise.
fn free_normal_inverse(
    m: &Matrix<'_>,
    rows: &FreeRows,
    classe: i32,
) -> Result<Matrix<'static>, Failure> {
    let (bdeb, bfin) = (rows.bdeb, rows.bfin);
    let mut ibp: Matrix<'static> = matrix([bdeb, bfin], [bdeb, bfin], 0.0)?;
    if bdeb == 2 && bfin == classe - 1 && classe <= 26 {
        ibp_matrix(classe, &mut ibp)?;
    } else if bdeb == 3 && bfin == classe - 2 && classe <= 26 {
        ibt_matrix(classe, &mut ibp)?;
    } else {
        let mut mp: Matrix<'static> = matrix([1, classe], [bdeb, bfin], 0.0)?;
        for i in 1..=classe {
            for j in bdeb..=bfin {
                mp[(i, j)] = m[(i, j)];
            }
        }
        let ibp1: Matrix<'static> = mp.transposed().multiplied_matrix(&mp)?;
        ibp.initialized(&ibp1.inverse()?)?;
    }
    Ok(ibp)
}
