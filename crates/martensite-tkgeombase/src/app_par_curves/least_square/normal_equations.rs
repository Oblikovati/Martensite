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

impl LeastSquare {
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
        let mut the_v1: Vector<'static> = Vector::filled(1, self.ninc, 0.)?;
        let mut the_v2: Vector<'static> = Vector::filled(1, self.ninc, 0.)?;
        let sums: [f64; 5] = self.full_products([&mut the_v1, &mut the_v2], tab)?;
        self.lambda_entries(sums, ninc1, [&mut the_v1, &mut the_v2], tab)?;
        self.copy_blocks(the_a)?;
        self.lambda_columns(the_a, ninc1, [&the_v1, &the_v2])
    }

    // Fused tA myB into tab, tA myV1 and tA myV2 into TheV1, TheV2, and the lambda sums
    // [taf1, taf2, taf3, tab1, tab2] without materializing temporary FullRhs vectors.
    fn full_products(
        &self,
        [the_v1, the_v2]: [&mut Vector<'_>; 2],
        tab: &mut Vector<'_>,
    ) -> Result<[f64; 5], Failure> {
        let (first_c, last_c) = (self.first_constraint, self.last_constraint);
        let first_p_pass = first_c >= Constraint::PassPoint;
        let last_p_pass = last_c >= Constraint::PassPoint;
        let first = first_c >= Constraint::TangencyPoint;
        let last = last_c >= Constraint::TangencyPoint;
        let nincx = self.resfin - self.resinit + 1;
        let [mut taf1, mut taf2, mut taf3, mut tab1, mut tab2] = [0.; 5];
        if self.first_p > self.last_p || self.na <= 0 {
            return Ok([taf1, taf2, taf3, tab1, tab2]);
        }
        // Validate loop-invariant bounds once so the inner loop indexes slices directly.
        let _ = self.a.value(self.first_p, 1)?;
        let _ = self.a.value(self.last_p, self.nbpoles)?;
        let _ = self.mypoints.value(self.first_p, 1)?;
        let _ = self.mypoints.value(self.last_p, self.na)?;
        let _ = self.mypoints.value(self.myfirstp, 1)?;
        let _ = self.mypoints.value(self.myfirstp, self.na)?;
        let _ = self.mypoints.value(self.mylastp, 1)?;
        let _ = self.mypoints.value(self.mylastp, self.na)?;
        if first {
            let _ = self.vec1t.value(1)?;
            let _ = self.vec1t.value(self.na)?;
        }
        if last {
            let _ = self.vec2t.value(1)?;
            let _ = self.vec2t.value(self.na)?;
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
        let a_row_lo = self.a.lower_row();
        let a_col_lo = self.a.lower_col();
        let a_stride = self.a.col_size();
        let a_cells = self.a.cells();
        let col1 = (1 - a_col_lo) as usize;
        let col2 = (2 - a_col_lo) as usize;
        let col_nm1 = (self.nbpoles - 1 - a_col_lo) as usize;
        let col_n = (self.nbpoles - a_col_lo) as usize;
        let mp_row_lo = self.mypoints.lower_row();
        let mp_col_lo = self.mypoints.lower_col();
        let mp_stride = self.mypoints.col_size();
        let mp_cells = self.mypoints.cells();
        let mp_col0 = (1 - mp_col_lo) as usize;
        let na_usize = self.na as usize;
        let first_mp_row =
            &mp_cells[((self.myfirstp - mp_row_lo) as usize) * mp_stride + mp_col0..][..na_usize];
        let last_mp_row =
            &mp_cells[((self.mylastp - mp_row_lo) as usize) * mp_stride + mp_col0..][..na_usize];
        let v1t_lo = self.vec1t.lower();
        let v1t_slice = self.vec1t.as_slice();
        let v1t_off = (1 - v1t_lo) as usize;
        let v2t_lo = self.vec2t.lower();
        let v2t_slice = self.vec2t.as_slice();
        let v2t_off = (1 - v2t_lo) as usize;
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
            let a_row = &a_cells[((k - a_row_lo) as usize) * a_stride..];
            let (ai2, aid) = (a_row[col2], a_row[col_nm1]);
            let mut xx = if first_p_pass { a_row[col1] } else { 0.0 };
            if first {
                xx += ai2;
            }
            let mut yy = if last_p_pass { a_row[col_n] } else { 0.0 };
            if last {
                yy += aid;
            }
            let mp_row = &mp_cells[((k - mp_row_lo) as usize) * mp_stride + mp_col0..][..na_usize];
            let j_len = (jfin - jinit + 1).max(0) as usize;
            let a_span = &a_row[(jinit - a_col_lo) as usize..(jinit - a_col_lo) as usize + j_len];
            for i in 0..self.na {
                let col = i as usize;
                let v1 = if first {
                    ai2 * v1t_slice[v1t_off + col]
                } else {
                    0.0
                };
                let v2 = if last {
                    -aid * v2t_slice[v2t_off + col]
                } else {
                    0.0
                };
                let b: f64 = mp_row[col] - xx * first_mp_row[col] - yy * last_mp_row[col];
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
            let base = (1 - the_a.lower()) as usize;
            let bl = block_len as usize;
            let slice = the_a.as_mut_slice();
            for block in 1..self.na as usize {
                slice.copy_within(base..base + bl, base + block * bl);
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
