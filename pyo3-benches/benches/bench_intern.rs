mod bench_utils;

use std::hint::black_box;

use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};

use pyo3::prelude::*;

use pyo3::intern;
use pyo3::types::PyString;

// Using loops of 256 because `getattr_direct` can trigger allocations (from the new strings
// per lookup) which leads to high volatility. The loop helps to amortize.
const LOOKUPS_PER_SAMPLE: usize = 256;

fn getattr_direct(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let sys = &py.import("sys").unwrap();

        b.iter(|| {
            for _ in 0..LOOKUPS_PER_SAMPLE {
                let value = black_box(sys).getattr("version").unwrap();
                drop(black_box(value));
            }
        });
    });
}

fn getattr_cached(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let sys = &py.import("sys").unwrap();
        let version = PyString::new(py, "version");

        b.iter(|| {
            for _ in 0..LOOKUPS_PER_SAMPLE {
                let value = black_box(sys).getattr(&version).unwrap();
                drop(black_box(value));
            }
        });
    });
}

fn getattr_intern(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let sys = &py.import("sys").unwrap();

        b.iter(|| {
            for _ in 0..LOOKUPS_PER_SAMPLE {
                let value = black_box(sys).getattr(intern!(py, "version")).unwrap();
                drop(black_box(value));
            }
        });
    });
}

fn criterion_benchmark(criterion: &mut Criterion) {
    let mut c = bench_utils::Benchmarks(criterion);
    c.bench_function("getattr_direct", getattr_direct);
    c.bench_function("getattr_cached", getattr_cached);
    c.bench_function("getattr_intern", getattr_intern);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
