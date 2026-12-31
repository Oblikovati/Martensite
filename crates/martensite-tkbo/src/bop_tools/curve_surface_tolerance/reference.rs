use martensite_tkbrep::{
    brep::{BRepCurveRepresentation, BRepGCurve, access::edge_tshape},
    topods::Edge,
};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::{geom2d::Geom2dCurve, geom2d_adaptor::Geom2dAdaptorCurve};
use martensite_tkg3d::{
    adaptor3d::{Adaptor3dCurve, Adaptor3dCurveOnSurface},
    geom::{GeomCurve, GeomSurface},
    geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface},
};
pub(super) struct ReferenceCurve {
    pub representation: Handle<dyn BRepCurveRepresentation>,
    pub adaptor: Handle<dyn Adaptor3dCurve>,
    pub range: (f64, f64),
}
pub(super) fn reference_curve(edge: &Edge) -> Result<Option<ReferenceCurve>, Failure> {
    let topology = edge_tshape(edge, "CorrectCurveOnSurface")?;
    if !topology.same_range() && topology.same_parameter() {
        return Ok(None);
    }
    let Some(representation) =
        topology.with_curves(|curves| select_reference(curves, topology.degenerated()))?
    else {
        return Ok(None);
    };
    let parametric: Handle<dyn BRepGCurve> = representation.cast();
    let range = parametric.range();
    if range.1 <= range.0 {
        return Ok(None);
    }
    let adaptor = adapt_reference(&representation, range)?;
    Ok(Some(ReferenceCurve {
        representation,
        adaptor,
        range,
    }))
}
fn select_reference(
    curves: &[Handle<dyn BRepCurveRepresentation>],
    degenerated: bool,
) -> Result<Option<Handle<dyn BRepCurveRepresentation>>, Failure> {
    let mut spatial = None;
    let mut count = 0usize;
    for curve in curves {
        if curve.is_curve3d() {
            count += 1;
            if count > 1 {
                return Ok(None);
            }
            spatial = Some(curve);
        }
    }
    let Some(spatial) = spatial else {
        return Ok(None);
    };
    if !spatial.curve3d()?.is_null() {
        return Ok((!degenerated).then(|| spatial.clone()));
    }
    if degenerated {
        return Ok(None);
    }
    Ok(curves
        .iter()
        .find(|curve| curve.is_curve_on_surface())
        .cloned())
}
fn adapt_reference(
    representation: &Handle<dyn BRepCurveRepresentation>,
    range: (f64, f64),
) -> Result<Handle<dyn Adaptor3dCurve>, Failure> {
    let loc = representation.location();
    if representation.is_curve3d() {
        let c3d = representation.curve3d()?;
        let curve: Handle<dyn GeomCurve> = if loc.is_identity() {
            c3d
        } else {
            c3d.transformed(loc.transformation())?.cast()
        };
        return Ok(
            Handle::new(GeomAdaptorCurve::with_range(&curve, range.0, range.1)?).into_upcast(),
        );
    }
    let surf = representation.surface()?;
    let surface: Handle<dyn GeomSurface> = if loc.is_identity() {
        surf
    } else {
        surf.transformed(loc.transformation())?.cast()
    };
    Ok(curve_on_surface(&representation.pcurve()?, &surface, range)?.into_upcast())
}
pub(super) fn curve_on_surface(
    curve: &Handle<dyn Geom2dCurve>,
    surface: &Handle<dyn GeomSurface>,
    range: (f64, f64),
) -> Result<Handle<Adaptor3dCurveOnSurface>, Failure> {
    let curve = Handle::new(Geom2dAdaptorCurve::with_range(curve, range.0, range.1)?).into_upcast();
    let surface = Handle::new(GeomAdaptorSurface::with_surface(surface)?).into_upcast();
    Ok(Handle::new(Adaptor3dCurveOnSurface::with_curve(
        &curve, &surface,
    )?))
}
