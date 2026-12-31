use super::super::shape_tolerances::{correct_vertices, update_tolerance};
use super::{
    plane::plane_projection,
    reference::{ReferenceCurve, curve_on_surface, reference_curve},
};
use martensite_tkbrep::{
    brep::{
        BRepCurveRepresentation, BRepGCurve, BRepTool,
        access::{edge_tshape, face_tshape},
    },
    topods::{Edge, Face},
    toptools::IndexedMapOfShape,
};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::{adaptor3d::Adaptor3dCurveOnSurface, geom::GeomSurface};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_lib::BRepLibValidateEdge;

struct EdgeValidation<'a> {
    edge: &'a Edge,
    reference: &'a ReferenceCurve,
    base_tolerance: f64,
    needed_tolerance: Option<f64>,
    maximum: f64,
    same_parameter: bool,
    same_range: bool,
}

pub(super) fn correct_edge(
    edge: &Edge,
    face: &Face,
    maximum: f64,
    avoided: &IndexedMapOfShape,
) -> Result<(), Failure> {
    let Some(reference) = reference_curve(edge)? else {
        return Ok(());
    };
    if let Some(needed) = compute_needed_edge_tolerance(edge, face, &reference, maximum)? {
        apply_needed_edge_tolerance(edge, needed, maximum, avoided)?;
    }
    Ok(())
}

pub(super) fn compute_needed_edge_tolerance(
    edge: &Edge,
    face: &Face,
    reference: &ReferenceCurve,
    maximum: f64,
) -> Result<Option<f64>, Failure> {
    let base_tolerance = BRepTool::edge_tolerance(edge)?;
    let mut validation = EdgeValidation {
        edge,
        reference,
        base_tolerance,
        needed_tolerance: None,
        maximum,
        same_parameter: BRepTool::same_parameter(edge)?,
        same_range: BRepTool::same_range(edge)?,
    };
    let topology = face_tshape(face, "CorrectCurveOnSurface")?;
    let surface = topology.surface();
    let location = face
        .location()
        .multiplied(&topology.location())?
        .predivided(edge.location())?;
    validation.check_representations(&surface, &location)?;
    Ok(validation.needed_tolerance)
}

pub(super) fn apply_needed_edge_tolerance(
    edge: &Edge,
    needed: f64,
    maximum: f64,
    avoided: &IndexedMapOfShape,
) -> Result<(), Failure> {
    let current = BRepTool::edge_tolerance(edge)?;
    if needed > current && needed.partial_cmp(&maximum) == Some(std::cmp::Ordering::Less) {
        update_tolerance(edge, needed, avoided)?;
        correct_vertices(edge, avoided)?;
    }
    Ok(())
}

impl EdgeValidation<'_> {
    fn check_representations(
        &mut self,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> Result<(), Failure> {
        let mut found = false;
        for representation in edge_tshape(self.edge, "CorrectCurveOnSurface")?.curves() {
            if representation == self.reference.representation
                || !representation.is_curve_on_surface_at(surface, location)
            {
                continue;
            }
            found = true;
            let parametric: Handle<dyn BRepGCurve> = representation.cast();
            let range = parametric.range();
            if self.same_range && range != self.reference.range {
                return Ok(());
            }
            self.check_representation(&representation, surface, location, range)?;
        }
        if !found && let Some(projected) = plane_projection(self.reference, surface, location)? {
            self.validate(&projected, true)?;
        }
        Ok(())
    }

    fn check_representation(
        &mut self,
        representation: &Handle<dyn BRepCurveRepresentation>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
        range: (f64, f64),
    ) -> Result<(), Failure> {
        let moved: Handle<dyn GeomSurface> = if location.is_identity() {
            surface.clone()
        } else {
            surface.transformed(location.transformation())?.cast()
        };
        let curve = curve_on_surface(&representation.pcurve()?, &moved, range)?;
        self.validate(&curve, self.same_parameter)?;
        if representation.is_curve_on_closed_surface() {
            let second = curve_on_surface(&representation.pcurve2()?, &moved, range)?;
            self.validate(&second, self.same_parameter)?;
        }
        Ok(())
    }

    fn validate(
        &mut self,
        curve: &Handle<Adaptor3dCurveOnSurface>,
        same_parameter: bool,
    ) -> Result<(), Failure> {
        let mut validation =
            BRepLibValidateEdge::new(&self.reference.adaptor, curve, same_parameter);
        validation.process()?;
        let mut candidate = self.needed_tolerance.unwrap_or(self.base_tolerance);
        validation.update_tolerance(&mut candidate);
        if !validation.is_done()
            || validation.check_tolerance(self.base_tolerance)?
            || candidate.partial_cmp(&self.maximum) != Some(std::cmp::Ordering::Less)
        {
            return Ok(());
        }
        self.needed_tolerance = Some(candidate);
        Ok(())
    }
}
