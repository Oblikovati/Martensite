//! Regression and preview-latency benchmark tests for Issue #739.
use super::*;
use crate::surface_sketch::attachment::{
    CylinderFaceAttachment, FaceAttachmentId, SupportRevision,
};
use crate::surface_sketch::{
    CylinderFeatureKind, CylinderSupport, NormalSense, SurfaceRegionId, WrappedNormalOptions,
    WrappedNormalRequest, WrappedRegionSelection, WrappedVolumePolicy,
};
use martensite_tkbo::profile_extrusion::{
    DisplayTolerance, LoopUse, PlanarProofWorkLimit, ProfileCurve, ProfileCurveId, ProfileLoop,
    ProfilePlane, ProfileVertex, ProfileVertexId, Resolution, SketchProfile, ToleranceCap,
};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeCylinder;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use std::num::NonZeroUsize;
use std::time::Instant;

const PREVIEW_RADIUS: f64 = 2.0;

fn preview_resolution_739() -> Resolution {
    let display = DisplayTolerance {
        chordal: 1.0e-3,
        angular: 0.1,
    };
    Resolution::new(
        1.0e-6,
        1.0e-7,
        1.0e-9,
        display,
        ToleranceCap::Refuse(1.0e-5),
    )
}

fn cylinder_side_face_739(body: &Shape) -> Face {
    let mut faces = Explorer::new(body, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while faces.more() {
        let face = topods::face(faces.current()).unwrap();
        let surface = BRepAdaptorSurface::with_face(&face, false).unwrap();
        if surface.get_type().unwrap() == SurfaceType::Cylinder {
            return face;
        }
        faces.next().unwrap();
    }
    panic!("cylinder body missing cylindrical face");
}

fn capture_preview_cylinder_739() -> CylinderFaceAttachment {
    let mut maker = BRepPrimAPIMakeCylinder::new(PREVIEW_RADIUS, 10.0);
    let body = maker.shape().unwrap().clone();
    let face = cylinder_side_face_739(&body);
    CylinderFaceAttachment::capture(
        FaceAttachmentId(1),
        SupportRevision(1),
        &body,
        &face,
        preview_resolution_739(),
    )
    .unwrap()
}

fn rectangle_grid_profile_739(
    count: u64,
    skew: f64,
) -> (SketchProfile, Vec<WrappedRegionSelection>) {
    let (mut vertices, mut curves, mut selections) = (Vec::new(), Vec::new(), Vec::new());
    for index in 0..count {
        append_parallelogram_739(index, skew, &mut vertices, &mut curves, &mut selections);
    }
    let plane = ProfilePlane::world_xy();
    (
        SketchProfile {
            plane,
            vertices,
            curves,
        },
        selections,
    )
}

fn append_parallelogram_739(
    index: u64,
    skew: f64,
    vertices: &mut Vec<ProfileVertex>,
    curves: &mut Vec<ProfileCurve>,
    selections: &mut Vec<WrappedRegionSelection>,
) {
    let first = 1 + 100 * index;
    let low = [
        0.5 + 0.8 * (index % 4) as f64,
        1.0 + 1.5 * (index / 4) as f64,
    ];
    let corners = [
        [0.0, 0.0],
        [0.4, skew],
        [0.4 + skew, 0.6 + skew],
        [skew, 0.6],
    ];
    for (corner, [x, y]) in corners.into_iter().enumerate() {
        let corner = corner as u64;
        vertices.push(ProfileVertex {
            id: ProfileVertexId(first + corner),
            point: [low[0] + x, low[1] + y],
        });
        curves.push(ProfileCurve::Line {
            id: ProfileCurveId(first + 10 + corner),
            start: ProfileVertexId(first + corner),
            end: ProfileVertexId(first + (corner + 1) % 4),
        });
    }
    let uses = (0..4)
        .map(|side| LoopUse {
            curve: ProfileCurveId(first + 10 + side),
            reversed: false,
        })
        .collect();
    selections.push(WrappedRegionSelection {
        region: SurfaceRegionId(index + 1),
        outer: ProfileLoop { uses },
        holes: Vec::new(),
    });
}

fn preview_request_739(count: u64, skew: f64) -> WrappedNormalRequest {
    let (profile, selections) = rectangle_grid_profile_739(count, skew);
    WrappedNormalRequest {
        profile,
        selections,
        support: CylinderSupport {
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            radial: [1.0, 0.0, 0.0],
            radius: PREVIEW_RADIUS,
            chart_origin: 0.0,
            normal: NormalSense::Outward,
        },
        depths: [0.0, 0.1],
        options: WrappedNormalOptions {
            spatial_error: 1.0e-5,
            planar_work: PlanarProofWorkLimit::CurrentDefault,
            maximum_fit_level: 8,
            volume: WrappedVolumePolicy::Report,
        },
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[test]
fn small_rectangle_boss_on_full_cylinder_replays_exact_certificate_739() {
    let attachment = capture_preview_cylinder_739();
    let sew = attachment.record().resolution.sew;
    let single = verify_preview_replay_739(&attachment, 1, 0.0, Some(10));
    assert_eq!(fnv1a_64(single.encoded_brep()), 0x602af6a4_4e97210c);
    assert_preview_report_bounds_739(single.attachment_report(), 10, sew);
    let tilted = verify_preview_replay_739(&attachment, 1, 0.08, None);
    let tilted_faces = tilted.attachment_report().side_faces;
    assert!(tilted_faces >= 10);
    assert_preview_report_bounds_739(tilted.attachment_report(), tilted_faces, sew);
    let quad = verify_preview_replay_739(&attachment, 4, 0.0, Some(40));
    assert_preview_report_bounds_739(quad.attachment_report(), 40, sew);
}

fn verify_preview_replay_739(
    attachment: &CylinderFaceAttachment,
    count: u64,
    skew: f64,
    expected_faces: Option<usize>,
) -> CertifiedCylinderFeatureResult {
    let (rev, kind, req) = (
        SupportRevision(1),
        CylinderFeatureKind::Boss,
        preview_request_739(count, skew),
    );
    let serial = attachment
        .apply_certified_wrapped_profile_with_worker_limit(
            rev,
            kind,
            &req,
            planar(),
            NonZeroUsize::MIN,
            || false,
        )
        .unwrap();
    let parallel = attachment
        .apply_certified_wrapped_profile(rev, kind, &req, planar())
        .unwrap();
    assert_ordered(serial.validation());
    if let Some(faces) = expected_faces {
        assert_eq!(serial.attachment_report().side_faces, faces);
    }
    assert_bit_identical_results_739(&serial, &parallel);
    serial
}

fn assert_bit_identical_results_739(
    left: &CertifiedCylinderFeatureResult,
    right: &CertifiedCylinderFeatureResult,
) {
    assert_eq!(left.encoded_brep(), right.encoded_brep());
    assert_eq!(left.history(), right.history());
    assert_eq!(left.authored_history(), right.authored_history());
    assert_eq!(left.validation(), right.validation());
    assert_eq!(
        report_bits_739(left.attachment_report()),
        report_bits_739(right.attachment_report())
    );
}

fn report_bits_739(report: &CertifiedCylinderAttachmentReport) -> ([u64; 9], usize) {
    let words = [
        report.requested_spatial_error.to_bits(),
        report.requested_sew_limit.to_bits(),
        report.effective_fit_ceiling.to_bits(),
        report.authored_fit_upper.to_bits(),
        report.normal_storage_upper.to_bits(),
        report.authored_to_stored_upper.to_bits(),
        report.seam_residual_upper.to_bits(),
        report.exposed_cap_residual_upper.to_bits(),
        report.stock_boundary_residual_upper.to_bits(),
    ];
    (words, report.side_faces)
}

fn assert_preview_report_bounds_739(
    report: &CertifiedCylinderAttachmentReport,
    expected_faces: usize,
    expected_sew: f64,
) {
    assert_eq!(report.side_faces, expected_faces);
    assert_eq!(
        report.requested_spatial_error.to_bits(),
        1.0e-5_f64.to_bits()
    );
    assert_eq!(report.requested_sew_limit.to_bits(), expected_sew.to_bits());
    assert!(report.effective_fit_ceiling > 0.0 && report.effective_fit_ceiling < 1.0e-5);
    assert!(
        report.authored_fit_upper > 0.0
            && report.authored_fit_upper <= report.effective_fit_ceiling
    );
    assert!(report.normal_storage_upper > 0.0 && report.normal_storage_upper <= 1.0e-5);
    assert!(report.authored_to_stored_upper > 0.0 && report.authored_to_stored_upper <= 1.0e-5);
    assert!(report.seam_residual_upper > 0.0 && report.seam_residual_upper <= expected_sew);
    assert!(report.exposed_cap_residual_upper > 0.0 && report.exposed_cap_residual_upper <= 1.0e-5);
    assert!(
        report.stock_boundary_residual_upper >= 0.0
            && report.stock_boundary_residual_upper <= expected_sew
    );
}

#[test]
#[ignore = "release benchmark for issue #739 (1, 4, and 16 rectangles on cylinder)"]
fn certified_wrapped_rectangles_739_benchmark() {
    let attachment = capture_preview_cylinder_739();
    let revision = SupportRevision(1);
    for (label, count, skew, runs) in [
        ("rect-1", 1_u64, 0.0, 5_usize),
        ("tilted-1", 1_u64, 0.08, 5_usize),
        ("rect-4", 4_u64, 0.0, 3_usize),
        ("rect-16", 16_u64, 0.0, 3_usize),
    ] {
        let req = preview_request_739(count, skew);
        let mut samples_ms = Vec::with_capacity(runs);
        let mut last = None;
        for _ in 0..runs {
            let start = Instant::now();
            let res = attachment
                .apply_certified_wrapped_profile_with_worker_limit(
                    revision,
                    CylinderFeatureKind::Boss,
                    &req,
                    planar(),
                    NonZeroUsize::MIN,
                    || false,
                )
                .unwrap();
            samples_ms.push(start.elapsed().as_secs_f64() * 1e3);
            assert_ordered(res.validation());
            last = Some(res);
        }
        samples_ms.sort_by(f64::total_cmp);
        let res = last.unwrap();
        let rep = res.attachment_report();
        println!(
            "{label:<10} min {:>7.2} ms  med {:>7.2} ms  faces {:>3}  brep_hash {:016x}  report {:?}",
            samples_ms[0],
            samples_ms[runs / 2],
            rep.side_faces,
            fnv1a_64(res.encoded_brep()),
            rep
        );
    }
}
