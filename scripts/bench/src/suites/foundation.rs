//! Foundation (`tkernel`, `tkcdf`) hot-path benchmarks.
use std::hint::black_box;

use martensite_tkcdf::ldom::LdomCharReference;
use martensite_tkernel::{ncollection::DataMap, storage::IoStream};

pub fn run(runner: &mut crate::runner::BenchRunner) {
    runner.run("tkernel::IoStream::insert_real (50k floats)", || {
        let mut s = IoStream::from_bytes(Vec::with_capacity(1_000_000));
        for i in 0..50_000 {
            s.insert_real((i as f64) * 0.1234567890123456 - 2500.0);
            s.insert_bytes(b" ");
        }
        black_box(s.tellp());
    });

    runner.run("tkernel::DataMap::seek (10k hits + 10k misses)", || {
        let mut map = DataMap::<i32, i32>::default();
        map.resize(16_384);
        for i in 0..10_000 {
            map.bind(i, i * 3);
        }
        let mut acc = 0i64;
        for i in 0..20_000 {
            if let Some(&v) = map.seek(&i) {
                acc += i64::from(v);
            }
        }
        black_box(acc);
    });

    let xml_sample: Vec<u8> = (0..10_000)
        .flat_map(|_| {
            b"node_val <tag> \"attr\" & \x01\x02\x1f ok "
                .iter()
                .copied()
        })
        .collect();
    runner.run("tkcdf::LdomCharReference::encode (310KB)", || {
        let mut len = 0;
        let out = LdomCharReference::encode(&xml_sample, &mut len, true);
        black_box(out.len());
    });
}
