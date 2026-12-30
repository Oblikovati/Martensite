//! Operation-local per-face pcurve cache avoiding repeated `BRepTool::curve_on_plane` projections.
use martensite_tkbrep::brep::{BRepTool, EdgePCurve};
use martensite_tkbrep::topods::{Edge, EdgeView, FaceView, Shape, face};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomPlane, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::toploc::Location;

struct CachedEdgePCurve {
    edge: Edge,
    forward: Option<EdgePCurve>,
    reversed: Option<EdgePCurve>,
}

impl CachedEdgePCurve {
    fn new(edge: Edge) -> Self {
        Self {
            edge,
            forward: None,
            reversed: None,
        }
    }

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

/// Operation-local cache of edge pcurves on one face's `(surface, location)`.
pub(crate) struct FacePCurves {
    surface: Handle<dyn GeomSurface>,
    location: Location,
    planar: bool,
    entries: Vec<CachedEdgePCurve>,
}

impl FacePCurves {
    pub(crate) fn for_shape(shape: &Shape) -> Result<Option<Self>, Failure> {
        let topo_face = face(shape)?;
        let (surface, location) = BRepTool::surface_with_location(&topo_face)?;
        if surface.is_null() {
            return Ok(None);
        }
        Ok(Some(Self {
            planar: is_planar_surface(&surface),
            surface,
            location,
            entries: Vec::with_capacity(4),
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
        let (surface, location) = BRepTool::surface_with_location(on_face)?;
        if !self.matches_surface(&surface, &location) {
            return curve_on_located_surface(edge, on_face.orientation(), &surface, &location);
        }
        self.lookup_or_compute(edge, on_face.orientation() == Orientation::Reversed)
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
        if let Some(entry) = self.entries.iter().find(|item| item.edge.is_same(&query))
            && let Some(cached) = entry.slot(reversed_slot)
        {
            return Ok(cached.clone());
        }
        let found = BRepTool::curve_on_surface(&query, &self.surface, &self.location)?;
        self.insert_cached(query, reversed_slot, found.clone());
        Ok(found)
    }

    fn insert_cached(&mut self, query: Edge, reversed_slot: bool, found: EdgePCurve) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|item| item.edge.is_same(&query))
        {
            entry.store(reversed_slot, found);
            return;
        }
        let mut entry = CachedEdgePCurve::new(query);
        entry.store(reversed_slot, found);
        self.entries.push(entry);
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
