// Each face obtains its algorithm through the configured factory.

//! Run one factory-selected triangulation strategy per face.
use crate::imesh_data::{FaceHandle, MeshModel, Status};
use crate::imesh_tools::{MeshAlgo, MeshAlgoFactory, MeshParameters, ModelAlgo};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::{ProgressRange, ProgressScope};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkmath::geom_abs::SurfaceType;
use std::sync::{Mutex, PoisonError};

type WorkerAlgoSlots = [Option<Handle<dyn MeshAlgo>>; 11];

#[derive(Default)]
struct WorkerAlgoPool(Mutex<Vec<WorkerAlgoSlots>>);

impl WorkerAlgoPool {
    fn take(&self) -> WorkerAlgoSlots {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
            .unwrap_or_default()
    }
    fn recycle(&self, slots: WorkerAlgoSlots) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(slots);
    }
}

fn surface_slot(surface_type: SurfaceType) -> usize {
    match surface_type {
        SurfaceType::Plane => 0,
        SurfaceType::Cylinder => 1,
        SurfaceType::Cone => 2,
        SurfaceType::Sphere => 3,
        SurfaceType::Torus => 4,
        SurfaceType::BezierSurface => 5,
        SurfaceType::BSplineSurface => 6,
        SurfaceType::SurfaceOfRevolution => 7,
        SurfaceType::SurfaceOfExtrusion => 8,
        SurfaceType::OffsetSurface => 9,
        SurfaceType::OtherSurface => 10,
    }
}

/// Each face that is neither failed nor
/// reused is meshed by the algorithm the factory gives for its surface type; a
/// failure marks the face status and processing continues with the other faces.
///
/// ```
/// use martensite_tkernel::standard::Handle;
/// use martensite_tkmesh::brep_mesh::{BRepMeshFaceDiscret, BRepMeshMeshAlgoFactory};
/// let discret = BRepMeshFaceDiscret::new(&Handle::new(BRepMeshMeshAlgoFactory::new()).into_upcast());
/// assert!(!discret.algo_factory().is_null());
/// ```
pub struct BRepMeshFaceDiscret {
    algo_factory: Handle<dyn MeshAlgoFactory>,
}
impl_transient!(BRepMeshFaceDiscret, "BRepMesh_FaceDiscret", dyn ModelAlgo, interfaces: [dyn ModelAlgo]);

impl BRepMeshFaceDiscret {
    /// Use the supplied factory to select each face algorithm; `BRepMeshFaceDiscret::new(&factory)`.
    pub fn new(algo_factory: &Handle<dyn MeshAlgoFactory>) -> Self {
        Self {
            algo_factory: algo_factory.clone(),
        }
    }

    /// `myAlgoFactory`; `discret.algo_factory()`.
    pub fn algo_factory(&self) -> &Handle<dyn MeshAlgoFactory> {
        &self.algo_factory
    }

    fn caches_builtin_factory(&self) -> bool {
        self.algo_factory
            .is_instance_name("BRepMesh_MeshAlgoFactory")
            || self
                .algo_factory
                .is_instance_name("BRepMesh_DelabellaMeshAlgoFactory")
    }

    /// `process(theFaceIndex, theRange)`: the native exception boundary of one face.
    fn process(
        &self,
        face: &FaceHandle,
        parameters: &MeshParameters,
        range: &ProgressRange<'_>,
        slots: Option<&mut WorkerAlgoSlots>,
    ) -> Result<(), Failure> {
        if face.status().is_set(Status::Failure) || face.status().is_set(Status::Reused) {
            return Ok(());
        }
        if self.process_face(face, parameters, range, slots).is_err() {
            face.status().set_status(Status::Failure);
        }
        Ok(())
    }

    /// The try block of `process`: the algorithm of the surface type, Failure when the
    /// factory has none, UserBreak when cancelled.
    fn process_face(
        &self,
        face: &FaceHandle,
        parameters: &MeshParameters,
        range: &ProgressRange<'_>,
        slots: Option<&mut WorkerAlgoSlots>,
    ) -> Result<(), Failure> {
        let factory = self.algo_factory.get().ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                "BRepMesh_FaceDiscret: algorithm factory=null; expected a factory",
            )
        })?;
        let surface_type = face.get_surface().get_type()?;
        let algo = select_algo(factory, surface_type, parameters, slots)?;
        let Some(algo) = algo.get() else {
            face.status().set_status(Status::Failure);
            return Ok(());
        };
        if !range.more() {
            face.status().set_status(Status::UserBreak);
            return Ok(());
        }
        algo.perform(face, parameters, range)
    }
}

fn select_algo(
    factory: &dyn MeshAlgoFactory,
    surface_type: SurfaceType,
    parameters: &MeshParameters,
    slots: Option<&mut WorkerAlgoSlots>,
) -> Result<Handle<dyn MeshAlgo>, Failure> {
    let Some(slots) = slots else {
        return factory.get_algo(surface_type, parameters);
    };
    let slot = &mut slots[surface_slot(surface_type)];
    if let Some(existing) = slot {
        return Ok(existing.clone());
    }
    let created = factory.get_algo(surface_type, parameters)?;
    *slot = Some(created.clone());
    Ok(created)
}

impl ModelAlgo for BRepMeshFaceDiscret {
    /// `performInternal`: one progress range per face; false for a null model or a
    /// user break.
    fn perform_internal(
        &self,
        model: &Handle<dyn MeshModel>,
        parameters: &MeshParameters,
        range: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        if model.is_null() {
            return Ok(false);
        }
        let faces_nb = model.faces_nb();
        if faces_nb <= 0 {
            return Ok(range.more());
        }
        let use_cache = self.caches_builtin_factory();
        let scope = ProgressScope::with_literal(range, "Face Discret", f64::from(faces_nb), false);
        if parameters.in_parallel && faces_nb > 1 {
            return self.perform_parallel(model, faces_nb, parameters, range, &scope, use_cache);
        }
        self.perform_serial(model, faces_nb, parameters, range, &scope, use_cache)
    }
}

impl BRepMeshFaceDiscret {
    fn perform_parallel(
        &self,
        model: &Handle<dyn MeshModel>,
        faces_nb: i32,
        parameters: &MeshParameters,
        range: &ProgressRange<'_>,
        scope: &ProgressScope<'_>,
        use_cache: bool,
    ) -> Result<bool, Failure> {
        if !scope.more() {
            for index in 0..faces_nb {
                model
                    .get_face(index)?
                    .status()
                    .set_status(Status::UserBreak);
            }
            return Ok(false);
        }
        // Collect independent face handles in canonical 0..faces_nb order and discretize
        // in parallel; each face writes only to its own triangulation, preserving
        // deterministic face-order merge (#55).
        let faces: Vec<FaceHandle> = (0..faces_nb)
            .map(|index| model.get_face(index))
            .collect::<Result<_, _>>()?;
        let pool = WorkerAlgoPool::default();
        crate::model_parallel::model_items(faces, true, |face| {
            let mut slots = use_cache.then(|| pool.take());
            let outcome =
                self.process(&face, parameters, &ProgressRange::default(), slots.as_mut());
            if let Some(slots) = slots {
                pool.recycle(slots);
            }
            outcome
        })?;
        Ok(range.more())
    }

    fn perform_serial(
        &self,
        model: &Handle<dyn MeshModel>,
        faces_nb: i32,
        parameters: &MeshParameters,
        range: &ProgressRange<'_>,
        scope: &ProgressScope<'_>,
        use_cache: bool,
    ) -> Result<bool, Failure> {
        let mut slots = use_cache.then(WorkerAlgoSlots::default);
        let ranges: Vec<ProgressRange<'_>> = (0..faces_nb).map(|_| scope.next(1.0)).collect();
        for (index, face_range) in ranges.iter().enumerate() {
            if !scope.more() {
                break;
            }
            let face_scope = ProgressScope::unnamed(face_range, 1.0, false);
            self.process(
                &model.get_face(index as i32)?,
                parameters,
                &face_scope.next(1.0),
                slots.as_mut(),
            )?;
        }
        Ok(range.more())
    }
}
