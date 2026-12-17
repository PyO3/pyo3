use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};
use pyo3_benches::bench_name;

use pyo3::types::PySet;
use pyo3::{prelude::*, IntoPyObjectExt};
use std::{
    collections::{BTreeSet, HashSet},
    hint::black_box,
};

fn set_new(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        const LEN: usize = 100_000;
        // Create Python objects up-front, so that the benchmark doesn't need to include
        // the cost of allocating LEN Python integers
        let elements: Vec<Py<PyAny>> = (0..LEN).map(|i| i.into_py_any(py).unwrap()).collect();
        b.iter_with_large_drop(|| PySet::new(py, &elements).unwrap());
    });
}

fn iter_set(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        const LEN: usize = 100_000;
        let set = PySet::new(py, 0..LEN).unwrap();
        let mut sum = 0;
        b.iter(|| {
            for x in &set {
                let i: u64 = x.extract().unwrap();
                sum += i;
            }
        });
    });
}

fn extract_hashset(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        const LEN: usize = 100_000;
        let any = PySet::new(py, 0..LEN).unwrap().into_any();
        b.iter_with_large_drop(|| black_box(&any).extract::<HashSet<u64>>());
    });
}

fn extract_btreeset(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        const LEN: usize = 100_000;
        let any = PySet::new(py, 0..LEN).unwrap().into_any();
        b.iter_with_large_drop(|| black_box(&any).extract::<BTreeSet<u64>>());
    });
}

fn extract_hashbrown_set(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        const LEN: usize = 100_000;
        let any = PySet::new(py, 0..LEN).unwrap().into_any();
        b.iter_with_large_drop(|| black_box(&any).extract::<hashbrown::HashSet<u64>>());
    });
}

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function(&bench_name("set_new"), set_new);
    c.bench_function(&bench_name("iter_set"), iter_set);
    c.bench_function(&bench_name("extract_hashset"), extract_hashset);
    c.bench_function(&bench_name("extract_btreeset"), extract_btreeset);
    c.bench_function(&bench_name("extract_hashbrown_set"), extract_hashbrown_set);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
