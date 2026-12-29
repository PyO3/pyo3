use codspeed_criterion_compat::{Bencher, Criterion};

pub struct Benchmarks<'a>(pub &'a mut Criterion);

impl Benchmarks<'_> {
    #[track_caller]
    pub fn bench_function(&mut self, name: &str, f: impl FnMut(&mut Bencher<'_>)) {
        self.0.bench_function(&bench_name(name), f);
    }
}

/// Match the Python benchmark IDs by appending the stable ABI to the name.
pub fn bench_name(name: &str) -> String {
    cfg_select! {
        not(Py_LIMITED_API) => name.to_owned(),
        all(Py_LIMITED_API, not(Py_GIL_DISABLED)) => format!("{name}[abi3]"),
        all(Py_LIMITED_API, Py_GIL_DISABLED) => format!("{name}[abi3t]"),
    }
}
