use codspeed_criterion_compat::{Bencher, Criterion, criterion_group, criterion_main};
use pyo3_benches::bench_name;

use pyo3::{prelude::*, pyclass::CompareOp, Python};

#[pyclass]
struct OrderedDunderMethods(i64);

#[pymethods]
impl OrderedDunderMethods {
    fn __lt__(&self, other: &Self) -> bool {
        self.0 < other.0
    }

    fn __le__(&self, other: &Self) -> bool {
        self.0 <= other.0
    }

    fn __eq__(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    fn __ne__(&self, other: &Self) -> bool {
        self.0 != other.0
    }

    fn __gt__(&self, other: &Self) -> bool {
        self.0 > other.0
    }

    fn __ge__(&self, other: &Self) -> bool {
        self.0 >= other.0
    }
}

#[pyclass]
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct OrderedRichcmp(i64);

#[pymethods]
impl OrderedRichcmp {
    fn __richcmp__(&self, other: &Self, op: CompareOp) -> bool {
        op.matches(self.cmp(other))
    }
}

fn bench_ordered_dunder_methods(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let obj1 = &Bound::new(py, OrderedDunderMethods(0)).unwrap().into_any();
        let obj2 = &Bound::new(py, OrderedDunderMethods(1)).unwrap().into_any();

        b.iter(|| obj2.gt(obj1).unwrap());
    });
}

fn bench_ordered_richcmp(b: &mut Bencher<'_>) {
    Python::attach(|py| {
        let obj1 = &Bound::new(py, OrderedRichcmp(0)).unwrap().into_any();
        let obj2 = &Bound::new(py, OrderedRichcmp(1)).unwrap().into_any();

        b.iter(|| obj2.gt(obj1).unwrap());
    });
}

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function(
        &bench_name("ordered_dunder_methods"),
        bench_ordered_dunder_methods,
    );
    c.bench_function(&bench_name("ordered_richcmp"), bench_ordered_richcmp);
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
