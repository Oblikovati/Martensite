//! Operation-local per-face pcurve cache avoiding repeated `BRepTool::curve_on_plane` projections
//! and linear edge-table scans on multi-wire faces.
use martensite_tkbrep::brep::{BRepTool, EdgePCurve};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Edge, EdgeView, Face, FaceView, Shape, face};
use martensite_tkbrep::toptools::ShapeMapHasher;
use martensite_tkernel::ncollection::DataMap;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomPlane, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::toploc::Location;
use std::sync::Arc;

#[derive(Default)]
struct CachedEdgePCurve {
    forward: Option<EdgePCurve>,
    reversed: Option<EdgePCurve>,
}

impl CachedEdgePCurve {
    fn slot(&self, reversed: bool) -> Option<&EdgePCurve> {
        if reversed {
            self.reversed.as_ref()
        } else {
            self.forward.as_ref()
        }
    }

    fn store(&mut self, reversed: bool, found: EdgePCurve) {
        if !found.is_stored {
            self.forward = Some(found.clone());
            self.reversed = Some(found);
            return;
        }
        if reversed {
            self.reversed = Some(found);
        } else {
            self.forward = Some(found);
        }
    }
}

/// Operation-local cache of edge pcurves and seam edges on one face's `(surface, location)`.
pub(crate) struct FacePCurves {
    face_tshape: usize,
    face_location: Location,
    surface: Handle<dyn GeomSurface>,
    location: Location,
    planar: bool,
    entries: DataMap<Shape, CachedEdgePCurve, ShapeMapHasher>,
    seams: Option<Arc<[Edge]>>,
    unrestricted_surface: Option<BRepAdaptorSurface>,
}

impl FacePCurves {
    pub(crate) fn for_shape(shape: &Shape) -> Result<Option<Self>, Failure> {
        let topo_face = face(shape)?;
        let (surface, location) = BRepTool::surface_with_location(&topo_face)?;
        if surface.is_null() {
            return Ok(None);
        }
        Ok(Some(Self {
            face_tshape: topo_face.tshape_address(),
            face_location: topo_face.location().clone(),
            planar: is_planar_surface(&surface),
            surface,
            location,
            entries: DataMap::with_hasher(ShapeMapHasher, 8),
            seams: None,
            unrestricted_surface: None,
        }))
    }

    pub(crate) fn surface(&self) -> &Handle<dyn GeomSurface> {
        &self.surface
    }

    pub(crate) fn location(&self) -> &Location {
        &self.location
    }

    pub(crate) fn is_planar(&self) -> bool {
        self.planar
    }

    pub(crate) fn seam_edges(
        &mut self,
        on_face: &Face,
        compute: impl FnOnce(&Face) -> Result<Vec<Edge>, Failure>,
    ) -> Result<Arc<[Edge]>, Failure> {
        if let Some(seams) = self.seams.as_ref() {
            return Ok(Arc::clone(seams));
        }
        let seams: Arc<[Edge]> = Arc::from(compute(on_face)?);
        self.seams = Some(Arc::clone(&seams));
        Ok(seams)
    }

    pub(crate) fn unrestricted_surface(
        &mut self,
        on_face: &Face,
    ) -> Result<&BRepAdaptorSurface, Failure> {
        if self.unrestricted_surface.is_none() {
            self.unrestricted_surface = Some(BRepAdaptorSurface::with_face(on_face, false)?);
        }
        self.unrestricted_surface.as_ref().ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                "FacePCurves::unrestricted_surface: surface adaptor was not initialized",
            )
        })
    }

    pub(crate) fn resolve(
        cache: Option<&mut Self>,
        edge: &EdgeView<'_>,
        on_face: &FaceView<'_>,
    ) -> Result<EdgePCurve, Failure> {
        let Some(cache) = cache else {
            return BRepTool::curve_on_face(edge, on_face);
        };
        cache.curve_on_face(edge, on_face)
    }

    pub(crate) fn resolve_on_surface(
        cache: Option<&mut Self>,
        edge: &EdgeView<'_>,
        on_face: &FaceView<'_>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> Result<EdgePCurve, Failure> {
        if let Some(cache) = cache
            && cache.matches_surface(surface, location)
        {
            return cache.lookup_or_compute(edge, on_face.orientation() == Orientation::Reversed);
        }
        curve_on_located_surface(edge, on_face.orientation(), surface, location)
    }

    fn curve_on_face(
        &mut self,
        edge: &EdgeView<'_>,
        on_face: &FaceView<'_>,
    ) -> Result<EdgePCurve, Failure> {
        if self.matches_face(on_face) {
            return self.lookup_or_compute(edge, on_face.orientation() == Orientation::Reversed);
        }
        let (surface, location) = BRepTool::surface_with_location(on_face)?;
        if !self.matches_surface(&surface, &location) {
            return curve_on_located_surface(edge, on_face.orientation(), &surface, &location);
        }
        self.lookup_or_compute(edge, on_face.orientation() == Orientation::Reversed)
    }

    fn matches_face(&self, on_face: &FaceView<'_>) -> bool {
        on_face.tshape_address() == self.face_tshape
            && on_face.location().is_equal(&self.face_location)
    }

    fn matches_surface(&self, surface: &Handle<dyn GeomSurface>, location: &Location) -> bool {
        surface.object_address() == self.surface.object_address()
            && location.is_equal(&self.location)
    }

    fn lookup_or_compute(
        &mut self,
        edge: &EdgeView<'_>,
        face_reversed: bool,
    ) -> Result<EdgePCurve, Failure> {
        let mut query = edge.to_edge();
        if face_reversed {
            query.reverse();
        }
        let reversed_slot = query.orientation() == Orientation::Reversed;
        if let Some(entry) = self.entries.seek(&query)
            && let Some(cached) = entry.slot(reversed_slot)
        {
            return Ok(cached.clone());
        }
        let found = BRepTool::curve_on_surface(&query, &self.surface, &self.location)?;
        self.entries
            .try_emplaced(query.into_shape(), CachedEdgePCurve::default)
            .store(reversed_slot, found.clone());
        Ok(found)
    }
}

fn curve_on_located_surface(
    edge: &EdgeView<'_>,
    face_orientation: Orientation,
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
) -> Result<EdgePCurve, Failure> {
    if face_orientation != Orientation::Reversed {
        return BRepTool::curve_on_surface(edge, surface, location);
    }
    let mut local = edge.to_edge();
    local.reverse();
    BRepTool::curve_on_surface(&local, surface, location)
}

fn is_planar_surface(surface: &Handle<dyn GeomSurface>) -> bool {
    match surface.downcast::<GeomRectangularTrimmedSurface>().get() {
        Some(trimmed) => trimmed.basis_surface().downcast::<GeomPlane>().is_some(),
        None => surface.downcast::<GeomPlane>().is_some(),
    }
}
