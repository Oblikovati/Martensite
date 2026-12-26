//! `ChFi3dFilBuilder`: the fillet builder. It owns the fields of the root builder
//! ([`ChFi3dBuilder`]) and the shape of the sections, and implements the virtual members
//! of the root ([`ChFi3dBuilderOps`]) with the fillet functions of BlendFunc and
//! BRepBlend: constant radius, or a law of evolution of the radius.
mod boolean_blends;
mod boolean_blends_swallow;
mod contours;
mod extent;
mod functions;
mod perform;
mod perform_rst;
mod simul;
mod simul_rst;
mod split;
mod three_corner;
mod three_corner_fill;
mod three_corner_write;
mod two_corner;
mod two_corner_diff;
mod two_corner_fill;
mod two_corner_write;

use super::builder::spine_of;
use super::builder::{ChFi3dBuilder, ChFi3dBuilderOps, RstCall, SurfCall, SurfOut};
use super::fillet_shape::{FilletSectionMode, FilletShape};
use super::mixed_corner::MixedCornerOrder;
use crate::blend_func::{SECTION_LAW_DECLINE, SectionLaw, SectionShape};
use crate::brep_blend::WalkingDomain;
use crate::chfi_ds::{ElSpine, FilSpine, SpineHandle, StripeHandle, SurfDataHandle, lock};
use martensite_tkbool::top_ope_brep_ds::{TopOpeBRepDSDataStructure, TopOpeBRepDSHDataStructure};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Shape, Vertex};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::State;
use martensite_tkmath::math::Vector;
use std::sync::MutexGuard;

/// The fillet builder (`ChFi3dFilBuilder`): the root builder and the shape of the
/// sections of the fillets.
///
/// ```
/// use martensite_tkfillet::chfi3d::{ChFi3dFilBuilder, FilletShape};
/// use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
/// use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
/// let solid = BRepPrimAPIMakeBox::from_sizes(1., 1., 1.)?.shape()?.clone();
/// let b = ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2)?;
/// assert_eq!(b.get_fillet_shape(), FilletShape::Rational);
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
pub struct ChFi3dFilBuilder {
    pub(crate) base: ChFi3dBuilder,
    /// `myShape`: the shape of the sections (BlendFuncSectionShape).
    pub(crate) section_shape: SectionShape,
    /// Ordering policy at alternating mixed-concavity vertices (#699).
    pub(crate) mixed_corner_order: MixedCornerOrder,
    /// Whether the caller explicitly called `set_mixed_corner_order` (#699).
    pub(crate) mixed_corner_order_explicit: bool,
    /// Cross-section mode for constant- and variable-radius contours (#699).
    pub(crate) section_mode: FilletSectionMode,
}

/// StandardConstructionError: the spine of a contour is not a fillet spine.
pub(crate) fn not_fillet_spine(message: &str) -> Failure {
    Failure::with_message("Standard_ConstructionError", message)
}

/// The fillet spine of `spine` (`occ::down_cast<ChFiDSFilSpine>`), locked;
/// StandardConstructionError with `message` when it is not a fillet spine.
pub(crate) fn fil_spine<'a>(
    guard: &'a MutexGuard<'_, dyn crate::chfi_ds::SpineObject>,
    message: &str,
) -> Result<&'a FilSpine, Failure> {
    guard
        .as_fil_spine()
        .ok_or_else(|| not_fillet_spine(message))
}

/// Whether the spine of the contour is a fillet spine of constant radius, and that
/// radius (`fsp->IsConstant()`, `fsp->Radius()`; the radius is 0 when not constant).
pub(crate) fn constant_radius(spine: &SpineHandle, message: &str) -> Result<Option<f64>, Failure> {
    let g = lock(spine);
    let fsp = fil_spine(&g, message)?;
    if fsp.is_constant() {
        return Ok(Some(fsp.radius()?));
    }
    Ok(None)
}

/// The section law of the contour of `spine` (#698); circular for a chamfer spine;
/// `section_law_of(&spine)`.
pub(crate) fn section_law_of(spine: &SpineHandle) -> SectionLaw {
    lock(spine)
        .as_fil_spine()
        .map_or(SectionLaw::Circular, FilSpine::section_law)
}

/// The asymmetric setback distances `(d1, d2)` of `spine`, if configured (#699);
/// `setback_distances_of(&spine)`.
pub(crate) fn setback_distances_of(spine: &SpineHandle) -> Option<(f64, f64)> {
    lock(spine)
        .as_fil_spine()
        .and_then(FilSpine::setback_distances)
}

/// A named decline when the contour of `spine` has a non-circular section law or
/// asymmetric setback distances and `operation` builds symmetric circular sections only
/// (#698, #699); `require_circular_law(&spine, "x")?`.
pub(crate) fn require_circular_law(spine: &SpineHandle, operation: &str) -> Result<(), Failure> {
    if let Some((d1, d2)) = setback_distances_of(spine) {
        return Err(Failure::with_message(
            SECTION_LAW_DECLINE,
            &format!(
                "{operation}: asymmetric setbacks ({d1}, {d2}) are not supported, expected a symmetric circular fillet"
            ),
        ));
    }
    let law = section_law_of(spine);
    if law.is_circular() {
        return Ok(());
    }
    Err(Failure::with_message(
        SECTION_LAW_DECLINE,
        &format!(
            "{operation}: section law {law:?} is not supported, expected SectionLaw::Circular"
        ),
    ))
}

/// Whether the contours of all `stripes` have symmetric circular sections, the only ones
/// the closed-form corners (torus, sphere) and the rolling-ball corner walk join (#698, #699).
pub(crate) fn stripes_circular(stripes: &[StripeHandle]) -> Result<bool, Failure> {
    for st in stripes {
        let sp = spine_of(st)?;
        if !section_law_of(&sp).is_circular() || setback_distances_of(&sp).is_some() {
            return Ok(false);
        }
    }
    Ok(true)
}

impl ChFi3dFilBuilder {
    /// `ChFi3dFilBuilder(S, FShape, Ta)`: the fillet builder of `s` with the shape of
    /// its sections and the angular tolerance `ta`;
    /// `ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2)?`.
    pub fn new(s: &Shape, fshape: FilletShape, ta: f64) -> Result<Self, Failure> {
        let mut b = Self {
            base: ChFi3dBuilder::new(s, ta)?,
            section_shape: SectionShape::Rational,
            mixed_corner_order: MixedCornerOrder::Decline,
            mixed_corner_order_explicit: false,
            section_mode: FilletSectionMode::default(),
        };
        b.set_fillet_shape(fshape);
        Ok(b)
    }

    /// The fields of the root builder; `b.builder_base().is_done()`.
    pub fn builder_base(&self) -> &ChFi3dBuilder {
        &self.base
    }

    /// The fields of the root builder, mutable; `b.builder_base_mut().set_params(...)`.
    pub fn builder_base_mut(&mut self) -> &mut ChFi3dBuilder {
        &mut self.base
    }

    /// `SetFilletShape(FShape)`: the shape of the sections;
    /// `b.set_fillet_shape(FilletShape::Polynomial)`.
    pub fn set_fillet_shape(&mut self, fshape: FilletShape) {
        self.section_shape = match fshape {
            FilletShape::Rational => SectionShape::Rational,
            FilletShape::QuasiAngular => SectionShape::QuasiAngular,
            FilletShape::Polynomial => SectionShape::Polynomial,
        };
    }

    /// `GetFilletShape()`: the shape of the sections (rational for a linear one);
    /// `b.get_fillet_shape()`.
    pub fn get_fillet_shape(&self) -> FilletShape {
        match self.section_shape {
            SectionShape::QuasiAngular => FilletShape::QuasiAngular,
            SectionShape::Polynomial => FilletShape::Polynomial,
            _ => FilletShape::Rational,
        }
    }

    /// Sets the resolution order at alternating mixed-concavity vertices (#699);
    /// `b.set_mixed_corner_order(MixedCornerOrder::ConvexFirst)`.
    pub fn set_mixed_corner_order(&mut self, order: MixedCornerOrder) {
        self.mixed_corner_order = order;
        self.mixed_corner_order_explicit = true;
    }

    /// Returns the resolution order at alternating mixed-concavity vertices (#699);
    /// `b.mixed_corner_order()`.
    pub fn mixed_corner_order(&self) -> MixedCornerOrder {
        self.mixed_corner_order
    }

    /// Selects the cross-section definition for constant- and variable-radius fillets
    /// (`NormalSection` or `RollingBall`); `b.set_section_mode(FilletSectionMode::RollingBall)`.
    pub fn set_section_mode(&mut self, mode: FilletSectionMode) {
        self.section_mode = mode;
    }

    /// Returns the active fillet cross-section mode; `b.section_mode()`.
    pub fn section_mode(&self) -> FilletSectionMode {
        self.section_mode
    }

    /// `Compute()`: the fillets of all the contours, the corners and the result;
    /// `b.compute()?`.
    pub fn compute(&mut self) -> Result<(), Failure> {
        if self.try_compute_mixed_corner()? {
            return Ok(());
        }
        if !self.base.my_list_stripe.is_empty() {
            self.base.update_tolesp()?;
            match super::convex_polyhedron::try_compute_convex_polyhedron(self) {
                Ok(Some(result)) => {
                    self.base.reset()?;
                    self.base.my_ds = Handle::new(TopOpeBRepDSHDataStructure::new());
                    self.base.ds = TopOpeBRepDSDataStructure::new();
                    self.base.ds_moved = true;
                    self.base.my_shape_result = result;
                    self.base.done = true;
                    self.base.hasresult = false;
                    return Ok(());
                }
                Ok(None) => {}
                Err(err) => {
                    self.base.done = false;
                    self.base.hasresult = false;
                    return Err(err);
                }
            }
        }
        self.compute_with_boolean_blends()
    }
}

impl ChFi3dBuilderOps for ChFi3dFilBuilder {
    fn base(&self) -> &ChFi3dBuilder {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ChFi3dBuilder {
        &mut self.base
    }
    fn simul_kpart(&self, sd: &SurfDataHandle) -> Result<(), Failure> {
        self.simul_kpart_impl(sd)
    }
    fn simul_surf(
        &mut self,
        data: &mut SurfDataHandle,
        call: &SurfCall<'_>,
        out: &mut SurfOut,
    ) -> Result<bool, Failure> {
        self.simul_surf_impl(data, call, out)
    }
    fn simul_surf_rst1(
        &mut self,
        data: &mut SurfDataHandle,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.simul_surf_on_rst(data, call, out, decroch, true)
    }
    fn simul_surf_rst2(
        &mut self,
        data: &mut SurfDataHandle,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.simul_surf_on_rst(data, call, out, decroch, false)
    }
    fn simul_surf_rst_rst(
        &mut self,
        data: &mut SurfDataHandle,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.simul_surf_rst_rst_impl(data, call, out, decroch)
    }
    fn perform_surf(
        &mut self,
        data: &mut Vec<SurfDataHandle>,
        call: &SurfCall<'_>,
        out: &mut SurfOut,
    ) -> Result<bool, Failure> {
        self.perform_surf_impl(data, call, out)
    }
    fn perform_surf_rst1(
        &mut self,
        data: &mut Vec<SurfDataHandle>,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.perform_surf_on_rst(data, call, out, decroch, true)
    }
    fn perform_surf_rst2(
        &mut self,
        data: &mut Vec<SurfDataHandle>,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.perform_surf_on_rst(data, call, out, decroch, false)
    }
    fn perform_surf_rst_rst(
        &mut self,
        data: &mut Vec<SurfDataHandle>,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        self.perform_surf_rst_rst_impl(data, call, out, decroch)
    }
    fn perform_two_corner(&mut self, index: i32) -> Result<(), Failure> {
        self.perform_two_corner_impl(index)
    }
    fn perform_three_corner(&mut self, index: i32) -> Result<(), Failure> {
        self.perform_three_corner_impl(index)
    }
    fn extent_one_corner(&mut self, v: &Vertex, s: &StripeHandle) -> Result<(), Failure> {
        self.extent_one_corner_impl(v, s)
    }
    fn extent_two_corner(&mut self, v: &Vertex, ls: &[StripeHandle]) -> Result<(), Failure> {
        self.extent_two_corner_impl(v, ls)
    }
    fn extent_three_corner(&mut self, v: &Vertex, ls: &[StripeHandle]) -> Result<(), Failure> {
        self.extent_three_corner_impl(v, ls)
    }
    fn perform_first_section(
        &self,
        s: &SpineHandle,
        hguide: &Handle<ElSpine>,
        choix: i32,
        surfaces: (&Handle<BRepAdaptorSurface>, &Handle<BRepAdaptorSurface>),
        domains: (&WalkingDomain, &WalkingDomain),
        par: f64,
        soldep: &mut Vector<'static>,
    ) -> Result<(bool, State, State), Failure> {
        self.perform_first_section_impl(s, hguide, choix, surfaces, domains, par, soldep)
    }
    fn perform_first_section_surf_rst(
        &self,
        s: &SpineHandle,
        hguide: &Handle<ElSpine>,
        choix: i32,
        surf_side: (
            &Handle<BRepAdaptorSurface>,
            martensite_tkg3d::top_abs::Orientation,
            &WalkingDomain,
        ),
        rst_side: (
            &Handle<BRepAdaptorSurface>,
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d>,
            &Handle<BRepAdaptorSurface>,
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d>,
        ),
        par: f64,
        soldep: &mut Vector<'static>,
    ) -> Result<bool, Failure> {
        self.perform_first_section_surf_rst_impl(s, hguide, choix, surf_side, rst_side, par, soldep)
    }
    fn set_regul(&mut self) -> Result<(), Failure> {
        self.set_regul_impl()
    }
}
