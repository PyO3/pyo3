mod bench_utils;

use std::hint::black_box;

use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};
use rust_decimal::Decimal;

use pyo3::prelude::*;
use pyo3::types::PyDict;

fn decimal_via_extract(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let locals = PyDict::new(py);
        py.run(
            cr#"
import decimal
py_dec = decimal.Decimal("0.0")
"#,
            None,
            Some(&locals),
        )
        .unwrap();
        let py_dec = locals.get_item("py_dec").unwrap().unwrap();

        b.iter(|| black_box(&py_dec).extract::<Decimal>().unwrap());
    })
}

fn criterion_benchmark(criterion: &mut Criterion) {
    let mut c = bench_utils::Benchmarks(criterion);
    c.bench_function("decimal_via_extract", decimal_via_extract);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
