//! The end sections of the contours with a corner setback (#698): each one at the
//! setback measured by arc length along the contour edge from the vertex.
use super::statics::{SurfType, calcul_p2d_on_surf, calcul_param, surf_index};
use super::{Corner, indices};
use crate::chfi_ds::lock;
use crate::chfi3d::builder::{ChFi3dBuilder, spine_of};
use crate::chfi3d::index_of_surf_data;
use crate::chfi3d::setback::{setback_decline, setback_of};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topods::{Edge, Vertex};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkgeomalgo::geom_api::ProjectPointOnCurve;
use martensite_tkgeombase::cpnts::AbscissaPoint;
use martensite_tkmath::gp::Point3;

/// The bisection steps of the end-section search; each halves the guide interval, so 60
/// steps reach the resolution of a double on any interval.
const BISECTION_STEPS: usize = 60;

/// The contour surface data, side and spine edge probed during a setback search.
struct SetbackProbe<'a> {
    ic: usize,
    edge: &'a Edge,
    sd: i32,
    side: i32,
}

/// The arc length along `edge` from `vertex` to the projection of `p` on the edge.
fn edge_abscissa(edge: &Edge, vertex: &Vertex, p: Point3) -> Result<f64, Failure> {
    let (curve, first, last) = BRepTool::curve(edge)?;
    let proj = ProjectPointOnCurve::with_range(p, &curve, first, last)?;
    let u = proj.lower_distance_parameter()?;
    let uv = BRepTool::parameter(vertex, edge)?;
    let adaptor = BRepAdaptorCurve::with_edge(edge)?;
    let a: &dyn Adaptor3dCurve = &adaptor;
    AbscissaPoint::length_between(a, uv.min(u), uv.max(u))
}

/// The spine edge of contour `ic` incident to the corner vertex.
fn contour_end_edge(c: &Corner, ic: usize) -> Result<Edge, Failure> {
    let spine = spine_of(c.cd(ic)?)?;
    let g = lock(&spine);
    let idx = if c.sens[ic] == 1 { 1 } else { g.nb_edges() };
    Ok(g.edges(idx)?.clone())
}

/// Drops meeting flags on gaps adjacent to any contour with a setback, preserving
/// meetings between pairs of contours where neither has a setback (#698).
fn clear_setback_meetings(c: &mut Corner) {
    c.met[..c.nedge].copy_from_slice(&c.oksea[..c.nedge]);
    for ic in 0..c.nedge {
        if c.setback[ic].is_none() {
            continue;
        }
        let (_, icmoins) = indices(c.nedge, ic);
        c.oksea[ic] = false;
        c.oksea[icmoins] = false;
        c.inters = false;
    }
}

impl ChFi3dBuilder {
    /// The setbacks of the contours at the vertex, after the meetings of the neighbours:
    /// each one becomes the guide parameter of the end section of its contour, and the
    /// gaps adjacent to setback contours are opened for the plate corner.
    pub(super) fn read_setbacks(&self, c: &mut Corner) -> Result<(), Failure> {
        let mut any = false;
        for ic in 0..c.nedge {
            let Some(st) = c.cd[ic].as_ref() else {
                continue;
            };
            let Some(setback) = setback_of(st, &c.v1)? else {
                continue;
            };
            c.setback[ic] = Some(self.setback_param(c, ic, setback)?);
            any = true;
        }
        if any {
            clear_setback_meetings(c);
        }
        Ok(())
    }

    /// The arc length from the vertex, along `probe.edge`, of the section of contour
    /// `probe.ic` at guide parameter `t`.
    fn section_abscissa(
        &self,
        c: &Corner,
        probe: &SetbackProbe<'_>,
        t: f64,
    ) -> Result<f64, Failure> {
        let p2 = calcul_p2d_on_surf(c.cd(probe.ic)?, probe.side, probe.sd, t)?;
        let surf = surf_index(c, probe.ic, probe.sd, SurfType::Surface)?;
        let p = self.surface_value(surf, p2.x(), p2.y())?;
        edge_abscissa(probe.edge, &c.v1, p)
    }

    /// Ensures `setback` lies within the first surface data of contour `probe.ic`.
    fn validate_setback_range(
        &self,
        c: &Corner,
        probe: &SetbackProbe<'_>,
        (near, far): (f64, f64),
        setback: f64,
    ) -> Result<(), Failure> {
        let dn = self.section_abscissa(c, probe, near)?;
        let df = self.section_abscissa(c, probe, far)?;
        if (dn..=df).contains(&setback) {
            return Ok(());
        }
        Err(setback_decline(&format!(
            "setback = {setback} along contour {}, expected between {dn} (where the blend meets its neighbours) and {df} (the end of its first surface)",
            probe.ic
        )))
    }

    /// Ensures `setback` is not nearer to the vertex than any meeting of contour `ic`
    /// with its neighbouring contours.
    fn validate_setback_meetings(
        &self,
        c: &Corner,
        ic: usize,
        edge: &Edge,
        setback: f64,
    ) -> Result<(), Failure> {
        let (icplus, icmoins) = indices(c.nedge, ic);
        let meetings = [
            (c.oksea[ic], c.i[ic][icplus], c.jf[ic], c.p[ic][icplus]),
            (
                c.oksea[icmoins],
                c.i[ic][icmoins],
                3 - c.jf[ic],
                c.p[ic][icmoins],
            ),
        ];
        for (met, sd, side, t) in meetings {
            if !met {
                continue;
            }
            let probe = SetbackProbe { ic, edge, sd, side };
            let dm = self.section_abscissa(c, &probe, t)?;
            if setback < dm {
                return Err(setback_decline(&format!(
                    "setback = {setback} along contour {ic} is nearer to the vertex than its meeting with a neighbour at {dm}, expected at least {dm}"
                )));
            }
        }
        Ok(())
    }

    /// Bisects `[lo, hi]` on `probe` to find the guide parameter at arc length `setback`.
    fn bisect_setback(
        &self,
        c: &Corner,
        probe: &SetbackProbe<'_>,
        (mut lo, mut hi): (f64, f64),
        setback: f64,
    ) -> Result<f64, Failure> {
        for _ in 0..BISECTION_STEPS {
            let mid = 0.5 * (lo + hi);
            if self.section_abscissa(c, probe, mid)? < setback {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Ok(0.5 * (lo + hi))
    }

    /// The guide parameter of the section at the arc length `setback` from the vertex
    /// along contour `ic`, by bisection over its surface data nearest to the vertex.
    fn setback_param(&self, c: &Corner, ic: usize, setback: f64) -> Result<f64, Failure> {
        let first = c.sens[ic] == 1;
        let edge = contour_end_edge(c, ic)?;
        let sd = index_of_surf_data(&c.v1, c.cd(ic)?)?.0;
        let probe = SetbackProbe {
            ic,
            edge: &edge,
            sd,
            side: c.jf[ic],
        };
        let near = calcul_param(c.cd(ic)?, probe.side, sd, first)?;
        let far = calcul_param(c.cd(ic)?, probe.side, sd, !first)?;
        self.validate_setback_range(c, &probe, (near, far), setback)?;
        self.validate_setback_meetings(c, ic, &edge, setback)?;
        self.bisect_setback(c, &probe, (near, far), setback)
    }
}
