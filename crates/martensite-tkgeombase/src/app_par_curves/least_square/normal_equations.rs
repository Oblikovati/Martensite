//! `LeastSquare::MakeTAA` (three overloads) and `SearchIndex`: the
//! normal equations tA A X = tA B in the profile storage of DACTCL.
use super::LeastSquare;
use crate::app_par_curves::constraint::Constraint;
use crate::native_failure::array_failure;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::math::{IntegerVector, Matrix, Vector};

/// The row walk of the banded profile: `(iinit, ifin, jinit)` per knot span, as
/// SearchIndex and MakeTAA advance it (a Bezier fit has one span).
struct Band {
    iinit: i32,
    ifin: i32,
    jinit: i32,
}

impl LeastSquare {
    // The spans of the profile (`len - 1` of them, len = number of knots or 2).
    fn bands(&self) -> Result<Vec<Band>, Failure> {
        let len: i32 = self.knots.as_ref().map_or(2, |knots| knots.length());
        let mut band: Band = Band {
            iinit: self.resinit,
            ifin: self.resfin.min(self.deg + 1),
            jinit: self.resinit,
        };
        let mut bands: Vec<Band> = Vec::new();
        for k in 2..=len {
            let next: Option<Band> = match &self.mults {
                Some(mults) => {
                    let d: i32 = band.ifin
                        + *mults
                            .value(k)
                            .map_err(|error| array_failure(error, "AppParCurves_LeastSquare"))?;
                    Some(Band {
                        iinit: band.ifin + 1,
                        ifin: d.min(self.resfin),
                        jinit: self.resinit.max(d - self.deg),
                    })
                }
                None => None,
            };
            bands.push(Band { ..band });
            if let Some(next) = next {
                band = next;
            }
        }
        Ok(bands)
    }

    /// `SearchIndex(Index)`: the diagonal addresses of the profile of tA A.
    pub(super) fn search_index(&self, index: &mut IntegerVector<'_>) -> Result<(), Failure> {
        let nincx: i32 = self.resfin - self.resinit + 1;
        *index.change_value(1)? = 1;
        if self.knots.is_none() {
            if self.resinit <= self.resfin {
                for i in 2..=nincx {
                    *index.change_value(i)? = *index.value(i - 1)? + i;
                }
            }
            return Ok(());
        }
        let mut i2: i32 = 1;
        for band in self.bands()? {
            for i in band.iinit..=band.ifin {
                if i2 != 1 && band.jinit <= i {
                    *index.change_value(i2)? = *index.value(i2 - 1)? + i - band.jinit + 1;
                }
                i2 += 1;
            }
        }
        Ok(())
    }

    // TheA = tA A over the unknowns (lower triangle), accumulated point by point on
    // the non-null span of each row; with `rhs`, also tA B2.
    fn normal_matrix(&self, mut rhs: Option<&mut Matrix<'_>>) -> Result<Matrix<'static>, Failure> {
        let mut the_a: Matrix<'static> =
            Matrix::filled(self.resinit, self.resfin, self.resinit, self.resfin, 0.)
                .map_err(|error| array_failure(error, "AppParCurves_LeastSquare::MakeTAA"))?;
        let b2_cols = self.b2.col_number();
        let (a_row_lo, a_col_lo, a_stride) =
            (self.a.lower_row(), self.a.lower_col(), self.a.col_size());
        let a_cells = self.a.cells();
        let (ta_lo, ta_stride) = (the_a.lower_row(), the_a.col_size());
        let ta_cells = the_a.cells_mut();
        for k in self.first_p..=self.last_p {
            let indexdeb: i32 = *self.myindex.value(k)? + 1;
            let (jinit, jfin) = (
                self.resinit.max(indexdeb),
                self.resfin.min(indexdeb + self.deg),
            );
            if jinit > jfin {
                continue;
            }
            let a_row = &a_cells[((k - a_row_lo) as usize) * a_stride..];
            let j0_a = (jinit - a_col_lo) as usize;
            let j0_ta = (jinit - ta_lo) as usize;
            for i in jinit..=jfin {
                let akj: f64 = a_row[(i - a_col_lo) as usize];
                let count = (i - jinit + 1) as usize;
                let ta_off = ((i - ta_lo) as usize) * ta_stride + j0_ta;
                let ta_dst = &mut ta_cells[ta_off..ta_off + count];
                let a_src = &a_row[j0_a..j0_a + count];
                for idx in 0..count {
                    ta_dst[idx] += a_src[idx] * akj;
                }
                if let Some(rhs) = rhs.as_deref_mut() {
                    for j in 1..=b2_cols {
                        rhs[(i, j)] += akj * self.b2[(k, j)];
                    }
                }
            }
        }
        Ok(the_a)
    }

    // AA(i2) = TheA(i, j) in profile order. Returns the number of written entries.
    fn store_profile(&self, the_a: &Matrix<'_>, aa: &mut Vector<'_>) -> Result<i32, Failure> {
        let mut i2: i32 = 1;
        for band in self.bands()? {
            for i in band.iinit..=band.ifin {
                for j in band.jinit..=i {
                    *aa.change_value(i2)? = *the_a.value(i, j)?;
                    i2 += 1;
                }
            }
        }
        Ok(i2 - 1)
    }

    /// `MakeTAA(TheA, TheB)` with a matrix right-hand side.
    pub(super) fn make_taa_blocks(
        &self,
        aa: &mut Vector<'_>,
        tab: &mut Matrix<'_>,
    ) -> Result<(), Failure> {
        let the_a: Matrix<'static> = self.normal_matrix(Some(tab))?;
        self.store_profile(&the_a, aa)?;
        Ok(())
    }
}

/// The per-coordinate right-hand side and tangency columns of the full system.
struct FullRhs {
    b: Vector<'static>,
    v1: Vector<'static>,
    v2: Vector<'static>,
}

impl LeastSquare {
    // myB, myV1, myV2: one row per (coordinate, point) of the fitted points.
    fn full_rhs(&self) -> Result<FullRhs, Failure> {
        let myfirst: i32 = self.a.lower_row();
        let mylast: i32 = myfirst + self.nlignes - 1;
        let mut rhs: FullRhs = FullRhs {
            b: Vector::filled(myfirst, mylast, 0.)?,
            v1: Vector::filled(myfirst, mylast, 0.)?,
            v2: Vector::filled(myfirst, mylast, 0.)?,
        };
        let neq: i32 = self.last_p - self.first_p + 1;
        let (first, last) = (self.first_constraint, self.last_constraint);
        let first_t = first >= Constraint::TangencyPoint;
        let last_t = last >= Constraint::TangencyPoint;
        let total_cols = self.nb_p * 3 + self.nb_p2d * 2;
        if self.first_p <= self.last_p && total_cols > 0 {
            let _ = self.a.value(self.first_p, 1)?;
            let _ = self.a.value(self.last_p, self.nbpoles)?;
            let _ = self.mypoints.value(self.first_p, 1)?;
            let _ = self.mypoints.value(self.last_p, total_cols)?;
            let _ = self.mypoints.value(self.myfirstp, 1)?;
            let _ = self.mypoints.value(self.myfirstp, total_cols)?;
            let _ = self.mypoints.value(self.mylastp, 1)?;
            let _ = self.mypoints.value(self.mylastp, total_cols)?;
            if first_t {
                let _ = self.vec1t.value(1)?;
                let _ = self.vec1t.value(total_cols)?;
            }
            if last_t {
                let _ = self.vec2t.value(1)?;
                let _ = self.vec2t.value(total_cols)?;
            }
            let max_row = myfirst + (total_cols - 1) * neq + (self.last_p - self.first_p);
            let _ = rhs.b.value(myfirst)?;
            let _ = rhs.b.value(max_row)?;
            if first_t {
                let _ = rhs.v1.value(myfirst)?;
                let _ = rhs.v1.value(max_row)?;
            }
            if last_t {
                let _ = rhs.v2.value(myfirst)?;
                let _ = rhs.v2.value(max_row)?;
            }
        }
        let (mut xx, mut yy): (f64, f64) = (0., 0.);
        for i in self.first_p..=self.last_p {
            let (ai2, aid) = (self.a[(i, 2)], self.a[(i, self.nbpoles - 1)]);
            if first >= Constraint::PassPoint {
                xx = self.a[(i, 1)];
            }
            if first_t {
                xx += ai2;
            }
            if last >= Constraint::PassPoint {
                yy = self.a[(i, self.nbpoles)];
            }
            if last_t {
                yy += aid;
            }
            self.point_rows(
                &mut rhs,
                i,
                [myfirst - self.first_p, neq],
                [ai2, aid, xx, yy],
            );
        }
        Ok(rhs)
    }

    // The rows of point i: 3 per 3D point, 2 per 2D point, Neq apart.
    #[inline]
    fn point_rows(
        &self,
        rhs: &mut FullRhs,
        i: i32,
        [mut nrow, neq]: [i32; 2],
        [ai2, aid, xx, yy]: [f64; 4],
    ) {
        let (first, last) = (
            self.first_constraint >= Constraint::TangencyPoint,
            self.last_constraint >= Constraint::TangencyPoint,
        );
        let total_cols = self.nb_p * 3 + self.nb_p2d * 2;
        for col in 1..=total_cols {
            let row: i32 = i + nrow;
            if first {
                rhs.v1[row] = ai2 * self.vec1t[col];
            }
            if last {
                rhs.v2[row] = -aid * self.vec2t[col];
            }
            rhs.b[row] = self.mypoints[(i, col)]
                - xx * self.mypoints[(self.myfirstp, col)]
                - yy * self.mypoints[(self.mylastp, col)];
            nrow += neq;
        }
    }

    /// `MakeTAA(TheA, TheB)` with a vector right-hand side: the full system of every
    /// coordinate block plus the lambda columns.
    pub(super) fn make_taa_full(
        &self,
        the_a: &mut Vector<'_>,
        tab: &mut Vector<'_>,
    ) -> Result<(), Failure> {
        let both: bool = self.first_constraint >= Constraint::TangencyPoint
            && self.last_constraint >= Constraint::TangencyPoint;
        let ninc1: i32 = if both { self.ninc - 1 } else { self.ninc };
        let rhs: FullRhs = self.full_rhs()?;
        let mut the_v1: Vector<'static> = Vector::filled(1, self.ninc, 0.)?;
        let mut the_v2: Vector<'static> = Vector::filled(1, self.ninc, 0.)?;
        let sums: [f64; 5] = self.full_products(&rhs, [&mut the_v1, &mut the_v2], tab)?;
        self.lambda_entries(sums, ninc1, [&mut the_v1, &mut the_v2], tab)?;
        self.copy_blocks(the_a)?;
        self.lambda_columns(the_a, ninc1, [&the_v1, &the_v2])
    }

    // tA myB into tab, tA myV1 and tA myV2 into TheV1, TheV2, and the lambda sums
    // [taf1, taf2, taf3, tab1, tab2].
    fn full_products(
        &self,
        rhs: &FullRhs,
        [the_v1, the_v2]: [&mut Vector<'_>; 2],
        tab: &mut Vector<'_>,
    ) -> Result<[f64; 5], Failure> {
        let (first, last) = (
            self.first_constraint >= Constraint::TangencyPoint,
            self.last_constraint >= Constraint::TangencyPoint,
        );
        let (neq, nincx) = (
            self.last_p - self.first_p + 1,
            self.resfin - self.resinit + 1,
        );
        let [mut taf1, mut taf2, mut taf3, mut tab1, mut tab2] = [0.; 5];
        let (mut v1, mut v2): (f64, f64) = (0., 0.);
        // Validate loop-invariant vector bounds once so the inner loop indexes directly.
        if self.first_p <= self.last_p && self.na > 0 {
            let max_nb = (self.na - 1) * neq + (self.last_p + self.a.lower_row() - self.first_p);
            let min_nb = self.a.lower_row();
            let _ = rhs.b.value(min_nb)?;
            let _ = rhs.b.value(max_nb)?;
            if first {
                let _ = rhs.v1.value(min_nb)?;
                let _ = rhs.v1.value(max_nb)?;
            }
            if last {
                let _ = rhs.v2.value(min_nb)?;
                let _ = rhs.v2.value(max_nb)?;
            }
            let max_u = (self.na - 1) * nincx + (self.resfin - self.resinit + 1);
            if max_u >= 1 {
                let _ = tab.value(1)?;
                let _ = tab.value(max_u)?;
                if first {
                    let _ = the_v1.value(1)?;
                    let _ = the_v1.value(max_u)?;
                }
                if last {
                    let _ = the_v2.value(1)?;
                    let _ = the_v2.value(max_u)?;
                }
            }
            if self.resinit <= self.resfin {
                let _ = self.a.value(self.first_p, self.resinit)?;
                let _ = self.a.value(self.last_p, self.resfin)?;
            }
        }
        let a_row_lo = self.a.lower_row();
        let a_col_lo = self.a.lower_col();
        let a_stride = self.a.col_size();
        let a_cells = self.a.cells();
        let b_lo = rhs.b.lower();
        let b_slice = rhs.b.as_slice();
        let v1_slice = rhs.v1.as_slice();
        let v2_slice = rhs.v2.as_slice();
        let tab_lo = tab.lower();
        let tab_slice = tab.as_mut_slice();
        let tv1_lo = the_v1.lower();
        let tv1_slice = the_v1.as_mut_slice();
        let tv2_lo = the_v2.lower();
        let tv2_slice = the_v2.as_mut_slice();
        for k in self.first_p..=self.last_p {
            let indexdeb: i32 = *self.myindex.value(k)? + 1;
            let (jinit, jfin) = (
                self.resinit.max(indexdeb),
                self.resfin.min(indexdeb + self.deg),
            );
            let k1: i32 = k + a_row_lo - self.first_p;
            let a_row = &a_cells[((k - a_row_lo) as usize) * a_stride..];
            let j_len = (jfin - jinit + 1).max(0) as usize;
            let a_span = &a_row[(jinit - a_col_lo) as usize..(jinit - a_col_lo) as usize + j_len];
            for i in 0..self.na {
                let nb_idx = (i * neq + k1 - b_lo) as usize;
                if first {
                    v1 = v1_slice[nb_idx];
                }
                if last {
                    v2 = v2_slice[nb_idx];
                }
                let b: f64 = b_slice[nb_idx];
                let u0 = i * nincx - self.resinit + 1 + jinit;
                if j_len > 0 {
                    let tab_span =
                        &mut tab_slice[(u0 - tab_lo) as usize..(u0 - tab_lo) as usize + j_len];
                    if first && last {
                        let tv1_span =
                            &mut tv1_slice[(u0 - tv1_lo) as usize..(u0 - tv1_lo) as usize + j_len];
                        let tv2_span =
                            &mut tv2_slice[(u0 - tv2_lo) as usize..(u0 - tv2_lo) as usize + j_len];
                        for idx in 0..j_len {
                            let akj = a_span[idx];
                            tv1_span[idx] += akj * v1;
                            tv2_span[idx] += akj * v2;
                            tab_span[idx] += akj * b;
                        }
                    } else if first {
                        let tv1_span =
                            &mut tv1_slice[(u0 - tv1_lo) as usize..(u0 - tv1_lo) as usize + j_len];
                        for idx in 0..j_len {
                            let akj = a_span[idx];
                            tv1_span[idx] += akj * v1;
                            tab_span[idx] += akj * b;
                        }
                    } else if last {
                        let tv2_span =
                            &mut tv2_slice[(u0 - tv2_lo) as usize..(u0 - tv2_lo) as usize + j_len];
                        for idx in 0..j_len {
                            let akj = a_span[idx];
                            tv2_span[idx] += akj * v2;
                            tab_span[idx] += akj * b;
                        }
                    } else {
                        for idx in 0..j_len {
                            tab_span[idx] += a_span[idx] * b;
                        }
                    }
                }
                if first {
                    taf1 += v1 * v1;
                    tab1 += v1 * b;
                }
                if last {
                    taf2 += v2 * v2;
                    tab2 += v2 * b;
                }
                if first && last {
                    taf3 += v1 * v2;
                }
            }
        }
        Ok([taf1, taf2, taf3, tab1, tab2])
    }

    fn lambda_entries(
        &self,
        [taf1, taf2, taf3, tab1, tab2]: [f64; 5],
        ninc1: i32,
        [the_v1, the_v2]: [&mut Vector<'_>; 2],
        tab: &mut Vector<'_>,
    ) -> Result<(), Failure> {
        let (first, last) = (
            self.first_constraint >= Constraint::TangencyPoint,
            self.last_constraint >= Constraint::TangencyPoint,
        );
        if first {
            *the_v1.change_value(ninc1)? = taf1;
            *tab.change_value(ninc1)? = tab1;
        }
        if last {
            *the_v2.change_value(self.ninc)? = taf2;
            *tab.change_value(self.ninc)? = tab2;
        }
        if first && last {
            *the_v2.change_value(ninc1)? = taf3;
        }
        Ok(())
    }

    // TheA starts with NA copies of the block profile (one per coordinate).
    fn copy_blocks(&self, the_a: &mut Vector<'_>) -> Result<(), Failure> {
        if self.resinit > self.resfin || self.na <= 0 {
            return Ok(());
        }
        let block_matrix: Matrix<'static> = self.normal_matrix(None)?;
        let block_len: i32 = self.store_profile(&block_matrix, the_a)?;
        if self.na > 1 && block_len > 0 {
            let total = self.na * block_len;
            let _ = the_a.value(1)?;
            let _ = the_a.value(total)?;
            let mut dst = block_len + 1;
            for _ in 1..self.na {
                for src in 1..=block_len {
                    the_a[dst] = the_a[src];
                    dst += 1;
                }
            }
        }
        Ok(())
    }

    // The last one or two columns of TheA: TheV1 and TheV2.
    fn lambda_columns(
        &self,
        the_a: &mut Vector<'_>,
        ninc1: i32,
        [the_v1, the_v2]: [&Vector<'_>; 2],
    ) -> Result<(), Failure> {
        let (first, last) = (
            self.first_constraint >= Constraint::TangencyPoint,
            self.last_constraint >= Constraint::TangencyPoint,
        );
        let (length, ninc) = (the_a.length(), self.ninc);
        if first && last {
            for j in 1..=ninc1 {
                *the_a.change_value(length - 2 * ninc + j + 1)? = *the_v1.value(j)?;
            }
            for j in 1..=ninc {
                *the_a.change_value(length - ninc + j)? = *the_v2.value(j)?;
            }
        } else if first {
            for j in 1..=ninc {
                *the_a.change_value(length - ninc + j)? = *the_v1.value(j)?;
            }
        } else if last {
            for j in 1..=ninc {
                *the_a.change_value(length - ninc + j)? = *the_v2.value(j)?;
            }
        }
        Ok(())
    }
}
