//! The end sections of the contours with a corner setback (#698): each one at the
//! setback measured by arc length along the contour edge from the vertex.
use super::statics::{SurfType, calcul_p2d_on_surf, calcul_param, surf_index};
use super::{Corner, indices};
use crate::chfi_ds::lock;
use crate::chfi3d::builder::{ChFi3dBuilder, spine_of};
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

impl ChFi3dBuilder {
    /// The setbacks of the contours at the vertex, after the meetings of the neighbours:
    /// each one becomes the guide parameter of the end section of its contour; then no
    /// neighbours meet and the plate joins the ends.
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
            c.oksea.iter_mut().for_each(|m| *m = false);
            c.inters = false;
        }
        Ok(())
    }

    /// The arc length from the vertex, along the contour edge, of the section of the
    /// contour `ic` at the guide parameter `t` (its contact point on the side `jf`).
    fn section_abscissa(&self, c: &Corner, ic: usize, edge: &Edge, t: f64) -> Result<f64, Failure> {
        let (_, icmoins) = indices(c.nedge, ic);
        let sd = c.i[ic][icmoins];
        let p2 = calcul_p2d_on_surf(c.cd(ic)?, c.jf[ic], sd, t)?;
        let p = self.surface_value(surf_index(c, ic, sd, SurfType::Surface)?, p2.x(), p2.y())?;
        edge_abscissa(edge, &c.v1, p)
    }

    /// The guide parameter of the section at the arc length `setback` from the vertex
    /// along the contour `ic`, by bisection over its surface data nearest to the vertex.
    /// A decline when the setback is nearer to the vertex than the end of that surface
    /// data (where the blend meets a neighbour) or beyond its far end.
    fn setback_param(&self, c: &Corner, ic: usize, setback: f64) -> Result<f64, Failure> {
        let first = c.sens[ic] == 1;
        let spine = spine_of(c.cd(ic)?)?;
        let edge = {
            let g = lock(&spine);
            let nb = g.nb_edges();
            g.edges(if first { 1 } else { nb })?.clone()
        };
        let (_, icmoins) = indices(c.nedge, ic);
        let sd = c.i[ic][icmoins];
        let near = calcul_param(c.cd(ic)?, c.jf[ic], sd, first)?;
        let far = calcul_param(c.cd(ic)?, c.jf[ic], sd, !first)?;
        let (dn, df) = (
            self.section_abscissa(c, ic, &edge, near)?,
            self.section_abscissa(c, ic, &edge, far)?,
        );
        if setback < dn || setback > df {
            return Err(setback_decline(&format!(
                "setback = {setback} along contour {ic}, expected between {dn} (where the blend meets its neighbours) and {df} (the end of its first surface)"
            )));
        }
        let (icplus, _) = indices(c.nedge, ic);
        for (met, t) in [
            (c.oksea[ic], c.p[ic][icplus]),
            (c.oksea[icmoins], c.p[ic][icmoins]),
        ] {
            let dm = if met {
                self.section_abscissa(c, ic, &edge, t)?
            } else {
                0.
            };
            if setback < dm {
                return Err(setback_decline(&format!(
                    "setback = {setback} along contour {ic} is nearer to the vertex than its meeting with a neighbour at {dm}, expected at least {dm}"
                )));
            }
        }
        let (mut lo, mut hi) = (near, far);
        for _ in 0..BISECTION_STEPS {
            let mid = 0.5 * (lo + hi);
            if self.section_abscissa(c, ic, &edge, mid)? < setback {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Ok(0.5 * (lo + hi))
    }
}
