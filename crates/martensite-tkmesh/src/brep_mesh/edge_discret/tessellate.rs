//! Native 3D endpoint replacement and parameter-driven 2D insertion.
use super::*;
use crate::{
    brep_mesh::EdgeParameterProvider,
    imesh_data::{CurveHandle, PCurveHandle, ParametersListArrayAdaptor},
};
use martensite_tkbrep::{
    brep::{BRepTool, EdgePCurve},
    topexp,
};
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkmath::gp::Point3;
impl BRepMeshEdgeDiscret {
    /// Append native endpoints or insert only interior samples; `BRepMeshEdgeDiscret::tessellate_3d(&edge, &tessellator, true)?`.
    pub fn tessellate_3d(
        edge: &EdgeHandle,
        tessellator: &Handle<dyn CurveTessellator>,
        update_ends: bool,
    ) -> Result<(), Failure> {
        let curve = edge.get_curve();
        let (first, last) = topexp::vertices(&edge.get_edge()?, false);
        if first.is_null() || last.is_null() {
            return Ok(());
        }
        if update_ends {
            append_endpoint(&curve, tessellator, 1, &first)?;
        }
        if !edge.get_degenerated() {
            insert_interior(&curve, tessellator, update_ends)?;
        }
        if update_ends {
            append_endpoint(&curve, tessellator, tessellator.points_nb(), &last)?;
        }
        Ok(())
    }
    /// Transfer 3D parameters through each native pcurve; `BRepMeshEdgeDiscret::tessellate_2d(&edge, true)?`.
    pub fn tessellate_2d(edge: &EdgeHandle, update_ends: bool) -> Result<(), Failure> {
        tessellate_2d_resolved(edge, &[], update_ends)
    }
}

pub(super) fn tessellate_2d_resolved(
    edge: &EdgeHandle,
    resolved: &[Option<EdgePCurve>],
    update_ends: bool,
) -> Result<(), Failure> {
    let same_param = edge.get_same_param();
    for index in 0..edge.pcurves_nb() {
        let pcurve = edge.get_pcurve(index)?;
        let cached = resolved.get(index as usize).and_then(Option::as_ref);
        if same_param
            && let Some(found) = cached
            && !found.is_stored
            && let Some(geom2d) = found.pcurve.get()
        {
            transfer_same_param_pcurve(&pcurve, geom2d, &edge.get_curve(), update_ends)?;
            continue;
        }
        tessellate_pcurve(edge, &pcurve, update_ends)?;
    }
    Ok(())
}

fn transfer_same_param_pcurve(
    pcurve: &PCurveHandle,
    geometry: &dyn Geom2dCurve,
    curve: &CurveHandle,
    update_ends: bool,
) -> Result<(), Failure> {
    let (start, end) = if update_ends {
        (0, curve.parameters_nb())
    } else {
        (1, curve.parameters_nb() - 1)
    };
    for index in start..end {
        let parameter = curve.get_parameter(index)?;
        let point = geometry.d0(parameter)?;
        if update_ends {
            pcurve.add_point(point, parameter);
        } else {
            pcurve.insert_point(pcurve.parameters_nb() - 1, point, parameter)?;
        }
    }
    Ok(())
}
fn append_endpoint(
    curve: &CurveHandle,
    tessellator: &Handle<dyn CurveTessellator>,
    index: i32,
    vertex: &martensite_tkbrep::topods::Vertex,
) -> Result<(), Failure> {
    let mut ignored_point = Point3::default();
    let mut parameter = 0.0;
    tessellator.value(index, &mut ignored_point, &mut parameter)?;
    curve.add_point(BRepTool::pnt(vertex)?, parameter);
    Ok(())
}
fn insert_interior(
    curve: &CurveHandle,
    tessellator: &Handle<dyn CurveTessellator>,
    update_ends: bool,
) -> Result<(), Failure> {
    for index in 2..tessellator.points_nb() {
        let mut point = Point3::default();
        let mut parameter = 0.0;
        if !tessellator.value(index, &mut point, &mut parameter)? {
            continue;
        }
        if update_ends {
            curve.add_point(point, parameter);
        } else {
            curve.insert_point(curve.parameters_nb() - 1, point, parameter)?;
        }
    }
    Ok(())
}
fn tessellate_pcurve(
    edge: &EdgeHandle,
    pcurve: &PCurveHandle,
    update_ends: bool,
) -> Result<(), Failure> {
    let curve = edge.get_curve();
    let face = pcurve.get_face().upgrade();
    let array = Handle::new(ParametersListArrayAdaptor::new(curve.upcast()));
    let provider = EdgeParameterProvider::with_edge(edge, pcurve.get_orientation(), &face, array)?;
    transfer_pcurve_parameters(pcurve, &provider, &curve, update_ends)
}
fn transfer_pcurve_parameters(
    pcurve: &PCurveHandle,
    provider: &EdgeParameterProvider,
    curve: &CurveHandle,
    update_ends: bool,
) -> Result<(), Failure> {
    let geometry = provider.get_pcurve()?;
    let (start, end) = if update_ends {
        (0, curve.parameters_nb())
    } else {
        (1, curve.parameters_nb() - 1)
    };
    for index in start..end {
        let parameter = provider.parameter(index, curve.get_point(index)?)?;
        let point = geometry.d0(parameter)?;
        if update_ends {
            pcurve.add_point(point, parameter);
        } else {
            pcurve.insert_point(pcurve.parameters_nb() - 1, point, parameter)?;
        }
    }
    Ok(())
}
