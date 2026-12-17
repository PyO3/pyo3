use std::hint::black_box;

use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};
use pyo3_benches::bench_name;

use pyo3::prelude::*;

use pyo3::intern;

fn getattr_direct(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let sys = &py.import("sys").unwrap();

        b.iter(|| black_box(sys).getattr("version").unwrap());
    });
}

fn getattr_intern(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let sys = &py.import("sys").unwrap();

        b.iter(|| black_box(sys).getattr(intern!(py, "version")).unwrap());
    });
}

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function(&bench_name("getattr_direct"), getattr_direct);
    c.bench_function(&bench_name("getattr_intern"), getattr_intern);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
