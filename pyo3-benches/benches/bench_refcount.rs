mod bench_utils;

use std::hint::black_box;

use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};

use pyo3::{prelude::*, types::PyList};

// Use many objects, to avoid a loop-carried store-to-load dependency on a single refcount.
const LEN: usize = 1024;

fn clone_drop_all(b: &mut Bencher<'_>, objs: &[Bound<'_, PyAny>]) {
    b.iter(|| {
        for obj in black_box(objs) {
            drop(obj.clone());
        }
    });
}

fn bench_clone_drop_owned(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let objs: Vec<_> = (0..LEN).map(|_| PyList::empty(py).into_any()).collect();
        clone_drop_all(b, &objs);
    });
}

fn bench_clone_drop_shared(b: &mut Bencher<'_>) {
    let objs = std::thread::spawn(|| {
        Python::attach(|py| {
            (0..LEN)
                .map(|_| PyList::empty(py).into_any().unbind())
                .collect::<Vec<_>>()
        })
    })
    .join()
    .unwrap();
    Python::attach(|py| {
        let objs: Vec<_> = objs.into_iter().map(|obj| obj.into_bound(py)).collect();
        clone_drop_all(b, &objs);
    });
}

fn bench_clone_drop_immortal(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let objs: Vec<_> = (0..LEN).map(|_| py.None().into_bound(py)).collect();
        clone_drop_all(b, &objs);
    });
}

fn criterion_benchmark(criterion: &mut Criterion) {
    let mut c = bench_utils::Benchmarks(criterion);
    c.bench_function("clone_drop_owned", bench_clone_drop_owned);
    c.bench_function("clone_drop_shared", bench_clone_drop_shared);
    c.bench_function("clone_drop_immortal", bench_clone_drop_immortal);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
