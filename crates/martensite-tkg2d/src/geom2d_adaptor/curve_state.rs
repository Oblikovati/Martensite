//! The locked state of `Geom2dAdaptorCurve`: the loaded curve, its kind, its bounds
//! and the kind-specific evaluation data (`CurveDataVariant`).
use super::curve::Geom2dAdaptorCurve;
use crate::geom2d::errors::{construction, no_such_object, null_object};
use crate::geom2d::{
    Geom2dBSplineCurve, Geom2dBezierCurve, Geom2dCircle, Geom2dCurve, Geom2dEllipse,
    Geom2dHyperbola, Geom2dLine, Geom2dOffsetCurve, Geom2dParabola, Geom2dTrimmedCurve,
};
use crate::geom2d_eval::RepCurveDesc;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle, RuntimeTyped, Transient};
use martensite_tkmath::bsplclib::Cache;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::gp::{Circle2, Ellipse2, Hyperbola2, Line2, Parabola2};

/// Offset curve data (`OffsetData`): an adaptor on the basis over the same bounds.
pub(super) struct OffsetData {
    pub(super) basis_adaptor: Handle<Geom2dAdaptorCurve>,
    pub(super) offset: f64,
    pub(super) eval_rep: Handle<dyn RepCurveDesc>,
}
/// Bezier data (`BezierData`): the curve, its lazily built span cache and the
/// evaluation representation it had when it was loaded.
pub(super) struct BezierData {
    pub(super) curve: Handle<Geom2dBezierCurve>,
    pub(super) cache: Option<Cache>,
    pub(super) eval_rep: Handle<dyn RepCurveDesc>,
}
/// B-spline data (`BSplineData`), as `BezierData`.
pub(super) struct BSplineData {
    pub(super) curve: Handle<Geom2dBSplineCurve>,
    pub(super) cache: Option<Cache>,
    pub(super) eval_rep: Handle<dyn RepCurveDesc>,
}
/// Kind-specific evaluation data (`CurveDataVariant`); `None` is `std::monostate`.
pub(super) enum CurveData {
    None,
    Line(Line2),
    Circle(Circle2),
    Ellipse(Ellipse2),
    Hyperbola(Hyperbola2),
    Parabola(Parabola2),
    Offset(OffsetData),
    Bezier(BezierData),
    BSpline(BSplineData),
}
impl CurveData {
    // The defined file-local hasEvalRep: a representation recorded at load time.
    pub(super) fn has_eval_rep(&self) -> bool {
        match self {
            CurveData::Bezier(data) => data.eval_rep.is_some(),
            CurveData::BSpline(data) => data.eval_rep.is_some(),
            CurveData::Offset(data) => data.eval_rep.is_some(),
            _ => false,
        }
    }
}

/// The fields of one `Geom2dAdaptorCurve`.
pub(super) struct AdaptorState {
    pub(super) curve: Handle<dyn Geom2dCurve>,
    pub(super) type_curve: CurveType,
    pub(super) first: f64,
    pub(super) last: f64,
    pub(super) data: CurveData,
}
impl Default for AdaptorState {
    fn default() -> Self {
        Self {
            curve: Handle::default(),
            type_curve: CurveType::OtherCurve,
            first: 0.0,
            last: 0.0,
            data: CurveData::None,
        }
    }
}
impl AdaptorState {
    /// The loaded curve; internally a null one is dereferenced; `state.curve()?`.
    pub(super) fn curve(&self) -> Result<&dyn Geom2dCurve, Failure> {
        self.curve.get().ok_or_else(|| {
            null_object("Geom2dAdaptor_Curve: no curve is loaded; expected Load() first")
        })
    }
}

/// `Reset`: back to the default-constructed state; `reset(&mut state)`.
pub(super) fn reset(state: &mut AdaptorState) {
    *state = AdaptorState::default();
}

/// The public `Load(C)`: the curve's own bounds; `load_whole(&mut state, &curve)?`.
pub(super) fn load_whole(
    state: &mut AdaptorState,
    curve: &Handle<dyn Geom2dCurve>,
) -> Result<(), Failure> {
    let Some(source) = curve.get() else {
        return Err(null_object(
            "Geom2dAdaptor_Curve::Load: null curve; expected a curve",
        ));
    };
    load(
        state,
        curve,
        source.first_parameter(),
        source.last_parameter(),
    )
}

/// The public `Load(C, UFirst, ULast)`: a null-object failure for a null curve and
/// a construction-error failure when `u_first > u_last + precision::confusion()`;
/// `load_range(&mut state, &curve, 0.0, 1.0)?`.
pub(super) fn load_range(
    state: &mut AdaptorState,
    curve: &Handle<dyn Geom2dCurve>,
    u_first: f64,
    u_last: f64,
) -> Result<(), Failure> {
    if curve.is_null() {
        return Err(null_object(
            "Geom2dAdaptor_Curve::Load: null curve; expected a curve",
        ));
    }
    if u_first > u_last + precision::confusion() {
        return Err(construction(&format!(
            "Geom2dAdaptor_Curve::Load: UFirst = {u_first} > ULast = {u_last}; \
             expected UFirst <= ULast + Precision::Confusion()"
        )));
    }
    load(state, curve, u_first, u_last)
}

// The private `load`: a new curve resets the data; the same curve only drops the caches.
fn load(
    state: &mut AdaptorState,
    curve: &Handle<dyn Geom2dCurve>,
    first: f64,
    last: f64,
) -> Result<(), Failure> {
    state.first = first;
    state.last = last;
    if state.curve == *curve {
        drop_caches(&mut state.data);
        return Ok(());
    }
    state.curve = curve.clone();
    state.data = CurveData::None;
    classify(state, curve, first, last)
}

fn drop_caches(data: &mut CurveData) {
    match data {
        CurveData::BSpline(bspline) => bspline.cache = None,
        CurveData::Bezier(bezier) => bezier.cache = None,
        _ => {}
    }
}

// Kind and data from the exact dynamic type via a single `dynamic_type()` pointer dispatch.
fn classify(
    state: &mut AdaptorState,
    curve: &Handle<dyn Geom2dCurve>,
    first: f64,
    last: f64,
) -> Result<(), Failure> {
    let Some(dt) = curve.dynamic_type() else {
        state.type_curve = CurveType::OtherCurve;
        state.data = CurveData::None;
        return Ok(());
    };
    let (kind, data): (CurveType, CurveData) = if std::ptr::eq(dt, Geom2dLine::static_type()) {
        let line = borrow_curve::<Geom2dLine>(curve)?;
        (CurveType::Line, CurveData::Line(line.lin2d()))
    } else if std::ptr::eq(dt, Geom2dBSplineCurve::static_type()) {
        (CurveType::BSplineCurve, bspline_data(curve))
    } else if std::ptr::eq(dt, Geom2dCircle::static_type()) {
        let circle = borrow_curve::<Geom2dCircle>(curve)?;
        (CurveType::Circle, CurveData::Circle(circle.circ2d()?))
    } else if std::ptr::eq(dt, Geom2dTrimmedCurve::static_type()) {
        let trimmed = borrow_curve::<Geom2dTrimmedCurve>(curve)?;
        let basis: Handle<dyn Geom2dCurve> = trimmed.basis_curve();
        return load_range(state, &basis, first, last);
    } else if std::ptr::eq(dt, Geom2dEllipse::static_type()) {
        let ellipse = borrow_curve::<Geom2dEllipse>(curve)?;
        (CurveType::Ellipse, CurveData::Ellipse(ellipse.elips2d()?))
    } else if std::ptr::eq(dt, Geom2dBezierCurve::static_type()) {
        (CurveType::BezierCurve, bezier_data(curve))
    } else if std::ptr::eq(dt, Geom2dOffsetCurve::static_type()) {
        (CurveType::OffsetCurve, offset_data(curve, first, last)?)
    } else if std::ptr::eq(dt, Geom2dHyperbola::static_type()) {
        let hyperbola = borrow_curve::<Geom2dHyperbola>(curve)?;
        (
            CurveType::Hyperbola,
            CurveData::Hyperbola(hyperbola.hypr2d()?),
        )
    } else if std::ptr::eq(dt, Geom2dParabola::static_type()) {
        let parabola = borrow_curve::<Geom2dParabola>(curve)?;
        (
            CurveType::Parabola,
            CurveData::Parabola(parabola.parab2d()?),
        )
    } else {
        (CurveType::OtherCurve, CurveData::None)
    };
    state.type_curve = kind;
    state.data = data;
    Ok(())
}

/// Borrow concrete curve state without retaining another owner.
/// `borrow_curve::<Geom2dOffsetCurve>(&state.curve)?`.
pub(super) fn borrow_curve<T: RuntimeTyped + Transient>(
    curve: &Handle<dyn Geom2dCurve>,
) -> Result<&T, Failure> {
    curve.downcast_ref::<T>().ok_or_else(|| {
        let actual = curve.dynamic_type().map_or("null", |kind| kind.name());
        no_such_object(&format!(
            "Geom2dAdaptor_Curve: {actual}; expected {}",
            T::TYPE_NAME
        ))
    })
}

fn bezier_data(curve: &Handle<dyn Geom2dCurve>) -> CurveData {
    let bezier: Handle<Geom2dBezierCurve> = curve.downcast();
    let eval_rep = bezier.eval_representation();
    CurveData::Bezier(BezierData {
        curve: bezier,
        cache: None,
        eval_rep,
    })
}

fn bspline_data(curve: &Handle<dyn Geom2dCurve>) -> CurveData {
    let bspline: Handle<Geom2dBSplineCurve> = curve.downcast();
    let eval_rep = bspline.eval_representation();
    CurveData::BSpline(BSplineData {
        curve: bspline,
        cache: None,
        eval_rep,
    })
}

// A nested adaptor over the basis with the same bounds.
fn offset_data(
    curve: &Handle<dyn Geom2dCurve>,
    first: f64,
    last: f64,
) -> Result<CurveData, Failure> {
    let offset_curve: &Geom2dOffsetCurve = borrow_curve(curve)?;
    let basis: Handle<dyn Geom2dCurve> = offset_curve.basis_curve();
    let basis_adaptor = Handle::new(Geom2dAdaptorCurve::with_range(&basis, first, last)?);
    Ok(CurveData::Offset(OffsetData {
        basis_adaptor,
        offset: offset_curve.offset(),
        eval_rep: offset_curve.eval_representation(),
    }))
}

/// `ShallowCopy` of the state: the curve is shared, a nested offset adaptor is itself
/// shallow-copied, and the caches are left to be rebuilt; `shallow_state(&state)?`.
pub(super) fn shallow_state(state: &AdaptorState) -> Result<AdaptorState, Failure> {
    let data: CurveData = match &state.data {
        CurveData::Offset(offset) => CurveData::Offset(OffsetData {
            basis_adaptor: match offset.basis_adaptor.get() {
                Some(basis) => Handle::new(basis.shallow_adaptor()?),
                None => Handle::default(),
            },
            offset: offset.offset,
            eval_rep: offset.eval_rep.clone(),
        }),
        CurveData::BSpline(bspline) => CurveData::BSpline(BSplineData {
            curve: bspline.curve.clone(),
            cache: None,
            eval_rep: bspline.eval_rep.clone(),
        }),
        CurveData::Bezier(bezier) => CurveData::Bezier(BezierData {
            curve: bezier.curve.clone(),
            cache: None,
            eval_rep: bezier.eval_rep.clone(),
        }),
        CurveData::Line(line) => CurveData::Line(*line),
        CurveData::Circle(circle) => CurveData::Circle(*circle),
        CurveData::Ellipse(ellipse) => CurveData::Ellipse(*ellipse),
        CurveData::Hyperbola(hyperbola) => CurveData::Hyperbola(*hyperbola),
        CurveData::Parabola(parabola) => CurveData::Parabola(*parabola),
        CurveData::None => CurveData::None,
    };
    Ok(AdaptorState {
        curve: state.curve.clone(),
        type_curve: state.type_curve,
        first: state.first,
        last: state.last,
        data,
    })
}
