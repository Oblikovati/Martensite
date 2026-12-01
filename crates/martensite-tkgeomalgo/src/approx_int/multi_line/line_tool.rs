//! `ApproxInt_MultiLineTool.lxx`: the static tool of the AppParCurves generics over the
//! multi-line, as its `LineTool` implementation.
use super::ApproxIntMultiLine;
use crate::approx_int::line::ApproxIntLine;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Failure;
use martensite_tkgeombase::app_par_curves::LineTool;
use martensite_tkgeombase::approx::Status;
use martensite_tkmath::gp::{Point2, Point3, Vector2, Vector3};
use martensite_tkmath::math::Matrix;

impl<L: ApproxIntLine> LineTool for ApproxIntMultiLine<L> {
    fn first_point(&self) -> i32 {
        ApproxIntMultiLine::first_point(self)
    }
    fn last_point(&self) -> Result<i32, Failure> {
        Ok(ApproxIntMultiLine::last_point(self))
    }
    fn nb_p2d(&self) -> Result<i32, Failure> {
        Ok(ApproxIntMultiLine::nb_p2d(self))
    }
    fn nb_p3d(&self) -> Result<i32, Failure> {
        Ok(ApproxIntMultiLine::nb_p3d(self))
    }
    fn value_3d(&self, index: i32, points: &mut Array1<'_, Point3>) -> Result<(), Failure> {
        ApproxIntMultiLine::value_3d(self, index, points)
    }
    fn value_2d(&self, index: i32, points2d: &mut Array1<'_, Point2>) -> Result<(), Failure> {
        ApproxIntMultiLine::value_2d(self, index, points2d)
    }
    fn value(
        &self,
        index: i32,
        points: &mut Array1<'_, Point3>,
        points2d: &mut Array1<'_, Point2>,
    ) -> Result<(), Failure> {
        ApproxIntMultiLine::value(self, index, points, points2d)
    }
    fn tangency_3d(&self, index: i32, tangents: &mut Array1<'_, Vector3>) -> Result<bool, Failure> {
        ApproxIntMultiLine::tangency_3d(self, index, tangents)
    }
    fn tangency_2d(
        &self,
        index: i32,
        tangents2d: &mut Array1<'_, Vector2>,
    ) -> Result<bool, Failure> {
        ApproxIntMultiLine::tangency_2d(self, index, tangents2d)
    }
    fn tangency(
        &self,
        index: i32,
        tangents: &mut Array1<'_, Vector3>,
        tangents2d: &mut Array1<'_, Vector2>,
    ) -> Result<bool, Failure> {
        ApproxIntMultiLine::tangency(self, index, tangents, tangents2d)
    }
    // The three `Curvature` members of the tool answer false: the line has no
    // curvature.
    fn curvature_3d(&self, _: i32, _: &mut Array1<'_, Vector3>) -> Result<bool, Failure> {
        Ok(false)
    }
    fn curvature_2d(&self, _: i32, _: &mut Array1<'_, Vector2>) -> Result<bool, Failure> {
        Ok(false)
    }
    fn curvature(
        &self,
        _: i32,
        _: &mut Array1<'_, Vector3>,
        _: &mut Array1<'_, Vector2>,
    ) -> Result<bool, Failure> {
        Ok(false)
    }
    // `WhatStatus(ML, I1, I2)` ignores the indices.
    fn what_status(&self, _: i32, _: i32) -> Result<Status, Failure> {
        Ok(ApproxIntMultiLine::what_status(self))
    }
    fn make_ml_between(&self, i1: i32, i2: i32, nb_p_min: i32) -> Result<Self, Failure> {
        ApproxIntMultiLine::make_ml_between(self, i1, i2, nb_p_min)
    }
    fn make_ml_one_more_point(
        &self,
        i1: i32,
        i2: i32,
        index_bad: i32,
    ) -> Result<Option<Self>, Failure> {
        ApproxIntMultiLine::make_ml_one_more_point(self, i1, i2, index_bad)
    }
    fn read_points_into(
        &self,
        first: i32,
        last: i32,
        nb_p: i32,
        nb_p2d: i32,
        out: &mut Matrix<'_>,
    ) -> Result<bool, Failure> {
        if first > last || nb_p != self.nbp3d || nb_p2d != self.nbp2d {
            return Ok(false);
        }
        let line = self.line("Value")?;
        let total_cols = nb_p * 3 + nb_p2d * 2;
        if total_cols <= 0 {
            return Ok(true);
        }
        let _ = out.value(first, 1)?;
        let _ = out.value(last, total_cols)?;
        let row_lo = out.lower_row();
        let col_lo = out.lower_col();
        let stride = out.col_size();
        let col0 = (1 - col_lo) as usize;
        let o = self.offsets;
        let p2d_on_first = self.p2d_on_first;
        let cells = out.cells_mut();
        let filled = line.with_points_slice(|pts| {
            let start = usize::try_from(first - 1).ok()?;
            let end = usize::try_from(last).ok()?;
            let slice = pts.get(start..end)?;
            for (offset, pt) in slice.iter().enumerate() {
                let j = first + offset as i32;
                let base = ((j - row_lo) as usize) * stride + col0;
                let mut col = base;
                if nb_p > 0 {
                    let p = pt.value();
                    cells[col] = p.x() + o.xo;
                    cells[col + 1] = p.y() + o.yo;
                    cells[col + 2] = p.z() + o.zo;
                    col += 3;
                }
                if nb_p2d > 0 {
                    let (u1, v1, u2, v2) = pt.parameters();
                    if nb_p2d == 1 {
                        if p2d_on_first {
                            cells[col] = u1 + o.u1o;
                            cells[col + 1] = v1 + o.v1o;
                        } else {
                            cells[col] = u2 + o.u2o;
                            cells[col + 1] = v2 + o.v2o;
                        }
                    } else {
                        cells[col] = u1 + o.u1o;
                        cells[col + 1] = v1 + o.v1o;
                        cells[col + 2] = u2 + o.u2o;
                        cells[col + 3] = v2 + o.v2o;
                    }
                }
            }
            Some(())
        })?;
        Ok(filled.flatten().is_some())
    }
}
