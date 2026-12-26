//! The contours of the fillet builder and their radii: constant, by edge, by vertex,
//! by `(parameter, radius)` pairs or by laws; and the simulation of a contour.
use super::{ChFi3dFilBuilder, not_fillet_spine};
use crate::blend_func::{SECTION_LAW_DECLINE, SectionLaw};
use crate::chfi_ds::{CircSection, FilSpine, SpineHandle, Stripe, lock, shared};
use crate::chfi3d::builder::ChFi3dBuilderOps;
use crate::chfi3d::setback::setback_decline;
use crate::chfi3d::{concave_side, conexfaces};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Edge, Face, Vertex};
use martensite_tkernel::ncollection::HArray1;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkmath::gp::Xy;

/// Matched edge and adjacent face pair for `set_setbacks` side orientation.
struct ContourFaceMatch {
    first_edge: Edge,
    edge: Edge,
    faces: (Face, Face),
}

/// Standard_OutOfRange for the contour index `ic` outside `1..=nb`.
fn contour_out_of_range(ic: i32, nb: i32) -> Failure {
    Failure::out_of_range(&format!("contour {ic}, expected 1..={nb}"))
}

/// Validates finite, positive setback distances `(d1, d2)` with `SECTION_LAW_DECLINE`.
fn validate_setback_distances(d1: f64, d2: f64) -> Result<(), Failure> {
    if d1.is_finite() && d1 > 0. && d2.is_finite() && d2 > 0. {
        return Ok(());
    }
    Err(Failure::with_message(
        SECTION_LAW_DECLINE,
        &format!("setback distances = ({d1}, {d2}), expected finite distances > 0.0"),
    ))
}

/// The concave-side choice of `e` with face `f1` first and `f2` second.
fn concave_choice(f1: &Face, f2: &Face, e: &Edge) -> Result<i32, Failure> {
    let (sb1, sb2) = (
        BRepAdaptorSurface::with_face(f1, true)?,
        BRepAdaptorSurface::with_face(f2, true)?,
    );
    Ok(concave_side(&sb1, &sb2, e)?.0)
}

impl ChFi3dFilBuilder {
    /// The fillet spine of the contour `ic` when `ic <= NbElements()`, edited by `f`
    /// (StandardConstructionError when it is not a fillet spine); None out of range.
    fn with_fil_spine<R>(
        &self,
        ic: i32,
        f: impl FnOnce(&mut FilSpine) -> Result<R, Failure>,
    ) -> Result<Option<R>, Failure> {
        if ic > self.base.nb_elements() {
            return Ok(None);
        }
        let sp: SpineHandle = self
            .base
            .value(ic)?
            .ok_or_else(|| not_fillet_spine("ChFi3dFilBuilder: contour without spine"))?;
        let mut g = lock(&sp);
        let fsp = g
            .as_fil_spine_mut()
            .ok_or_else(|| not_fillet_spine("ChFi3dFilBuilder: not a fillet spine"))?;
        Ok(Some(f(fsp)?))
    }

    /// `Add(E)`: a contour of the tangent edges through `e`, when `e` is an edge of the
    /// shape not yet in a contour; `b.add(&edge)?`.
    pub fn add(&mut self, e: &Edge) -> Result<(), Failure> {
        if self.base.contains(e)? != 0 || !self.base.my_ef_map.contains(e.as_ref()) {
            return Ok(());
        }
        let spine: SpineHandle = shared(FilSpine::with_tolerance(self.base.tolesp));
        let mut stripe = Stripe::new();
        *stripe.change_spine() = Some(spine.clone());
        let mut e_wnt = e.clone();
        e_wnt.set_orientation(Orientation::Forward);
        lock(&spine).set_edges(&e_wnt);
        if self.base.perform_element(&spine, -1., &Face::default())? {
            self.base.perform_extremity(&spine)?;
            lock(&spine).load()?;
            self.base.my_list_stripe.push(shared(stripe));
        }
        Ok(())
    }

    /// `Add(Radius, E)`: the contour through `e` with the constant radius `radius` on
    /// `e`; `b.add_with_radius(2.0, &edge)?`.
    pub fn add_with_radius(&mut self, radius: f64, e: &Edge) -> Result<(), Failure> {
        self.add(e)?;
        let ic = self.base.contains(e)?;
        if ic != 0 {
            self.set_radius_on_edge(radius, ic, e)?;
        }
        Ok(())
    }

    /// Adds a contour through `e` with asymmetric setback distance `d1` on reference face
    /// `f` and `d2` on the opposite adjacent face (#699); declines with
    /// `SECTION_LAW_DECLINE` when either distance is not finite and positive, and returns
    /// `Standard_DomainError` when `f` is not adjacent to `e`;
    /// `b.add_with_setbacks(1.0, 3.0, &edge, &face)?`.
    pub fn add_with_setbacks(
        &mut self,
        d1: f64,
        d2: f64,
        e: &Edge,
        f: &Face,
    ) -> Result<(), Failure> {
        validate_setback_distances(d1, d2)?;
        if self.base.contains(e)? != 0 || !self.base.my_ef_map.contains(e.as_ref()) {
            return Ok(());
        }
        let (f1, f2) = conexfaces(e, &self.base.my_ef_map)?;
        if !f1.is_same(f) && !f2.is_same(f) {
            return Err(Failure::with_message(
                "Standard_DomainError",
                "add_with_setbacks: reference face is not adjacent to the edge, expected one of its two adjacent faces",
            ));
        }
        let spine: SpineHandle = shared(FilSpine::with_tolerance(self.base.tolesp));
        let mut stripe = Stripe::new();
        *stripe.change_spine() = Some(spine.clone());
        let mut e_wnt = e.clone();
        e_wnt.set_orientation(Orientation::Forward);
        lock(&spine).set_edges(&e_wnt);
        if self.base.perform_element(&spine, -1., f)? {
            self.base.perform_extremity(&spine)?;
            lock(&spine).load()?;
            if let Some(fsp) = lock(&spine).as_fil_spine_mut() {
                fsp.set_setback_distances(d1, d2)?;
            }
            self.base.my_list_stripe.push(shared(stripe));
        }
        Ok(())
    }

    /// Sets asymmetric setback distances `(d1, d2)` on contour `ic`, with `d1` on face `f`
    /// and `d2` on the opposite face (swapped when `f` lies on the opposite side relative
    /// to the contour's first edge) (#699); `b.set_setbacks(1.0, 3.0, 1, &face)?`.
    pub fn set_setbacks(&mut self, d1: f64, d2: f64, ic: i32, f: &Face) -> Result<(), Failure> {
        validate_setback_distances(d1, d2)?;
        let nb = self.base.nb_elements();
        if !(1..=nb).contains(&ic) {
            return Err(contour_out_of_range(ic, nb));
        }
        let sp = self
            .base
            .value(ic)?
            .ok_or_else(|| not_fillet_spine("ChFi3dFilBuilder: contour without spine"))?;
        let matched = self.find_contour_face(&sp, f)?;
        let (mut ff1, mut ff2) = conexfaces(&matched.first_edge, &self.base.my_ef_map)?;
        if ff2.is_same(&self.base.first_face_of(&matched.first_edge)?.into_shape()) {
            std::mem::swap(&mut ff1, &mut ff2);
        }
        let ((f1, f2), e) = (matched.faces, matched.edge);
        let same_side = concave_choice(&ff1, &ff2, &matched.first_edge)? % 2
            == concave_choice(&f1, &f2, &e)? % 2;
        let (a, b) = if same_side { (d1, d2) } else { (d2, d1) };
        self.with_fil_spine(ic, |fsp| fsp.set_setback_distances(a, b))?;
        Ok(())
    }

    /// The asymmetric setback distances `(d1, d2)` of contour `ic`, or `None` when symmetric
    /// (#699); `b.setback_distances(1)?`.
    pub fn setback_distances(&self, ic: i32) -> Result<Option<(f64, f64)>, Failure> {
        self.with_fil_spine(ic, |f| Ok(f.setback_distances()))?
            .ok_or_else(|| contour_out_of_range(ic, self.base.nb_elements()))
    }

    /// Finds the first edge of `sp` adjacent to `f`, returning the contour's first edge,
    /// the matched edge, and `(f, opposite_face)`.
    fn find_contour_face(&self, sp: &SpineHandle, f: &Face) -> Result<ContourFaceMatch, Failure> {
        let g = lock(sp);
        let first_edge = g.edges(1)?.clone();
        for i in 1..=g.nb_edges() {
            let edge = g.edges(i)?.clone();
            let (f1, f2) = conexfaces(&edge, &self.base.my_ef_map)?;
            if f1.is_same(f) {
                return Ok(ContourFaceMatch {
                    first_edge,
                    edge,
                    faces: (f1, f2),
                });
            }
            if f2.is_same(f) {
                return Ok(ContourFaceMatch {
                    first_edge,
                    edge,
                    faces: (f2, f1),
                });
            }
        }
        Err(Failure::with_message(
            "Standard_DomainError",
            "set_setbacks: reference face is not common to any edge of the contour, expected an adjacent face",
        ))
    }

    /// `SetRadius(C, IC, IinC)`: the law of evolution of the radius of the contour `ic`;
    /// `b.set_radius_law(&law, 1, 1)?`.
    pub fn set_radius_law(
        &mut self,
        c: &Handle<dyn LawFunction>,
        ic: i32,
        iinc: i32,
    ) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| {
            f.set_radius_law(c, iinc);
            Ok(())
        })?;
        Ok(())
    }

    /// The section law of the contour `ic` (#698); Standard_OutOfRange naming `ic`
    /// when there is no such contour; `b.set_section_law(SectionLaw::CurvatureContinuous, 1)?`.
    pub fn set_section_law(&mut self, law: SectionLaw, ic: i32) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| {
            f.set_section_law(law);
            Ok(())
        })?
        .ok_or_else(|| contour_out_of_range(ic, self.base.nb_elements()))
    }

    /// The corner setback of the contour `ic` at its end vertex `v` (#698): the blend
    /// stops at `distance` from `v` and the corner patch fills the rest. A decline named
    /// `SETBACK_DECLINE` for a distance that is not positive or a vertex that does not
    /// end the contour; `b.set_setback(1, &vertex, 8.0)?`.
    pub fn set_setback(&mut self, ic: i32, v: &Vertex, distance: f64) -> Result<(), Failure> {
        let nb = self.base.nb_elements();
        self.with_fil_spine(ic, |f| {
            let ends = (f.first_vertex()?, f.last_vertex()?);
            if !ends.0.is_same(v) && !ends.1.is_same(v) {
                return Err(setback_decline(&format!(
                    "setback at a vertex that does not end contour {ic}, expected one of its two end vertices"
                )));
            }
            f.set_setback(v, distance)
        })?
        .ok_or_else(|| contour_out_of_range(ic, nb))
    }

    /// The section law of the contour `ic` (#698); Standard_OutOfRange naming `ic`
    /// when there is no such contour; `b.section_law(1)?`.
    pub fn section_law(&self, ic: i32) -> Result<SectionLaw, Failure> {
        self.with_fil_spine(ic, |f| Ok(f.section_law()))?
            .ok_or_else(|| contour_out_of_range(ic, self.base.nb_elements()))
    }

    /// `IsConstant(IC)`: the radius of the contour is constant (false out of range);
    /// `b.is_constant(1)?`.
    pub fn is_constant(&self, ic: i32) -> Result<bool, Failure> {
        Ok(self
            .with_fil_spine(ic, |f| Ok(f.is_constant()))?
            .unwrap_or(false))
    }

    /// `Radius(IC)`: the constant radius of the contour (-1 out of range);
    /// `b.radius(1)?`.
    pub fn radius(&self, ic: i32) -> Result<f64, Failure> {
        Ok(self.with_fil_spine(ic, |f| f.radius())?.unwrap_or(-1.))
    }

    /// `ResetContour(IC)`: the radii of the contour forgotten; `b.reset_contour(1)?`.
    pub fn reset_contour(&mut self, ic: i32) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| crate::chfi_ds::SpineObject::reset(f, true))?;
        Ok(())
    }

    /// `SetRadius(Radius, IC, E)`: a constant radius on the edge `e` of the contour;
    /// `b.set_radius_on_edge(2.0, 1, &edge)?`.
    pub fn set_radius_on_edge(&mut self, radius: f64, ic: i32, e: &Edge) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.set_radius_on_edge(radius, e))?;
        Ok(())
    }

    /// `UnSet(IC, E)`: the radius of the edge `e` of the contour forgotten;
    /// `b.unset_on_edge(1, &edge)?`.
    pub fn unset_on_edge(&mut self, ic: i32, e: &Edge) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.unset_radius_on_edge(e))?;
        Ok(())
    }

    /// `SetRadius(Radius, IC, V)`: the radius at the vertex `v` of the contour;
    /// `b.set_radius_on_vertex(2.0, 1, &v)?`.
    pub fn set_radius_on_vertex(
        &mut self,
        radius: f64,
        ic: i32,
        v: &Vertex,
    ) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.set_radius_on_vertex(radius, v))?;
        Ok(())
    }

    /// `UnSet(IC, V)`: the radius at the vertex `v` of the contour forgotten;
    /// `b.unset_on_vertex(1, &v)?`.
    pub fn unset_on_vertex(&mut self, ic: i32, v: &Vertex) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.unset_radius_on_vertex(v))?;
        Ok(())
    }

    /// `SetRadius(UandR, IC, IinC)`: the radius at a relative parameter of the edge
    /// `iinc` of the contour; `b.set_radius_at(Xy::new(0.5, 2.0), 1, 1)?`.
    pub fn set_radius_at(&mut self, u_and_r: Xy, ic: i32, iinc: i32) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.set_radius_at(u_and_r, iinc))?;
        Ok(())
    }

    /// `IsConstant(IC, E)`: the radius on the edge `e` of the contour is constant (false
    /// out of range); `b.is_constant_on_edge(1, &edge)?`.
    pub fn is_constant_on_edge(&self, ic: i32, e: &Edge) -> Result<bool, Failure> {
        let r = self.with_fil_spine(ic, |f| f.is_constant_on_edge(f.index_of_edge(e)))?;
        Ok(r.unwrap_or(false))
    }

    /// `Radius(IC, E)`: the constant radius on the edge `e` (-1 out of range);
    /// `b.radius_on_edge(1, &edge)?`.
    pub fn radius_on_edge(&self, ic: i32, e: &Edge) -> Result<f64, Failure> {
        Ok(self
            .with_fil_spine(ic, |f| f.radius_on_edge(e))?
            .unwrap_or(-1.))
    }

    /// `GetBounds(IC, E, First, Last)`: the bounds of the law on the edge `e`, None when
    /// there is none; `b.get_bounds(1, &edge)?`.
    pub fn get_bounds(&self, ic: i32, e: &Edge) -> Result<Option<(f64, f64)>, Failure> {
        let law = self.get_law(ic, e)?;
        match law.get() {
            Some(l) => Ok(Some(l.bounds()?)),
            None => Ok(None),
        }
    }

    /// `GetLaw(IC, E)`: the law of the radius on the edge `e` (null out of range);
    /// `b.get_law(1, &edge)?`.
    pub fn get_law(&self, ic: i32, e: &Edge) -> Result<Handle<dyn LawFunction>, Failure> {
        let r = self.with_fil_spine(ic, |f| f.change_law(e, |l| l.clone()))?;
        Ok(r.unwrap_or_default())
    }

    /// `SetLaw(IC, E, L)`: the law of the radius on the edge `e`;
    /// `b.set_law(1, &edge, &law)?`.
    pub fn set_law(
        &mut self,
        ic: i32,
        e: &Edge,
        l: &Handle<dyn LawFunction>,
    ) -> Result<(), Failure> {
        self.with_fil_spine(ic, |f| f.change_law(e, |law| *law = l.clone()))?;
        Ok(())
    }

    /// `Simulate(IC)`: the sections of the contour `ic` without the surfaces;
    /// `b.simulate(1)?`.
    pub fn simulate(&mut self, ic: i32) -> Result<(), Failure> {
        let Some(st) = usize::try_from(ic - 1)
            .ok()
            .and_then(|k| self.base.my_list_stripe.get(k))
            .cloned()
        else {
            return Ok(());
        };
        (self as &mut dyn ChFi3dBuilderOps).perform_set_of_surf(&st, true)
    }

    /// `NbSurf(IC)`: the number of surfaces of the simulated contour (0 out of range);
    /// `b.nb_surf(1)`.
    pub fn nb_surf(&self, ic: i32) -> i32 {
        let Some(st) = usize::try_from(ic - 1)
            .ok()
            .and_then(|k| self.base.my_list_stripe.get(k))
        else {
            return 0;
        };
        lock(st)
            .set_of_surf_data()
            .map(|s| lock(s).len() as i32)
            .unwrap_or(0)
    }

    /// `Sect(IC, IS)`: the sections of the surface `is` of the simulated contour (null
    /// out of range or without simulation); `b.sect(1, 1)?`.
    pub fn sect(&self, ic: i32, is: i32) -> Result<Handle<HArray1<CircSection>>, Failure> {
        let Some(st) = usize::try_from(ic - 1)
            .ok()
            .and_then(|k| self.base.my_list_stripe.get(k))
        else {
            return Ok(Handle::default());
        };
        let sd = crate::chfi3d::surf_data_at(st, is)?;
        let simul = lock(&sd).simul();
        Ok(simul.cast())
    }
}
