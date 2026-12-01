//! Data-exchange serialization benchmarks (`tkbrep`, `tkdeobj`, `tkdeply`, `tkdestl`, `tkdestep`, `tkdeiges`).
use std::hint::black_box;
use std::path::PathBuf;

use martensite_tkbrep::{
    bintools::{self, WriteOptions},
    brep_tools,
};
use martensite_tkdeobj::rw_obj::RwObjObjWriterContext;
use martensite_tkdeply::rw_ply::RwPlyPlyWriterContext;
use martensite_tkernel::{
    message::ProgressRange,
    ncollection::{IndexedDataMap, Vec2, Vec3, Vec4},
    storage::IoStream,
    tcollection::AsciiString,
};
use martensite_tkmath::gp::Point3;

use crate::fixtures::Fixtures;
use crate::runner::BenchRunner;

pub fn run(runner: &mut BenchRunner, fixtures: &Fixtures) {
    runner.run("tkbrep::brep_tools::write (ASCII, meshed)", || {
        let mut s = IoStream::from_bytes(Vec::with_capacity(262_144));
        brep_tools::write(&fixtures.meshed_filleted, &mut s, &ProgressRange::default()).unwrap();
        black_box(s.tellp());
    });

    runner.run("tkbrep::bintools::write (Binary, meshed)", || {
        let mut s = IoStream::from_bytes(Vec::with_capacity(262_144));
        bintools::write(
            &fixtures.meshed_filleted,
            &mut s,
            WriteOptions::default(),
            &ProgressRange::default(),
        )
        .unwrap();
        black_box(s.tellp());
    });

    let tmp_dir = std::env::temp_dir();
    let obj_file = tmp_dir.join("martensite_xtask_bench.obj");
    let ply_file = tmp_dir.join("martensite_xtask_bench.ply");
    let obj_path = AsciiString::new(&obj_file.to_string_lossy());
    let ply_path = AsciiString::new(&ply_file.to_string_lossy());

    runner.run("tkdeobj::RwObjWriterContext (25k v+vn+vt)", || {
        let mut w = RwObjObjWriterContext::new(&obj_path);
        assert!(w.is_opened());
        for i in 0..25_000 {
            let f = i as f32 * 0.0137;
            w.write_vertex(&Vec3::new(f, f * 1.5 - 10.0, f * 0.25 + 3.0));
            w.write_normal(&Vec3::new(0.57735, 0.57735, 0.57735));
            w.write_tex_coord(&Vec2::new(f * 0.01, 1.0 - f * 0.01));
        }
        assert!(w.close());
    });

    let empty_info = IndexedDataMap::<AsciiString, AsciiString>::default();
    runner.run("tkdeply::RwPlyWriterContext (25k verts)", || {
        let mut w = RwPlyPlyWriterContext::new();
        w.set_normals(true);
        w.set_tex_coords(true);
        w.set_colors(true);
        assert!(w.open(&ply_path, None));
        assert!(w.write_header(25_000, 0, &empty_info));
        for i in 0..25_000 {
            let f = i as f64 * 0.0137;
            w.write_vertex(
                &Point3::new(f, f * 1.5 - 10.0, f * 0.25 + 3.0),
                &Vec3::new(0.57735, 0.57735, 0.57735),
                &Vec2::new(f as f32 * 0.01, 1.0 - f as f32 * 0.01),
                &Vec4::new(200, 150, 100, 255),
            )
            .unwrap();
        }
        assert!(w.close(false));
    });

    cleanup_files(&[obj_file, ply_file]);
}

fn cleanup_files(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}
