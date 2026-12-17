/// Match the Python benchmark IDs by appending the stable ABI to the name.
pub fn bench_name(name: &str) -> String {
    cfg_select! {
        not(Py_LIMITED_API) => name.to_owned(),
        all(Py_LIMITED_API, not(Py_GIL_DISABLED)) => format!("{name}[abi3]"),
        all(Py_LIMITED_API, Py_GIL_DISABLED) => format!("{name}[abi3t]"),
    }
}
