#![cfg(wip_feature_std)]

use pyo3::{
    prelude::*,
    sync::PyOnceLock,
    types::{PyDate, PyModule},
};

fn install_bad_datetime_module(py: Python<'_>) {
    // This test binary only exercises import failures, so all tests can share
    // the same empty module, even when they run in parallel.
    static INSTALLED: PyOnceLock<()> = PyOnceLock::new();
    INSTALLED.get_or_init(py, || {
        let modules = py.import("sys").unwrap().getattr("modules").unwrap();
        // Empty module containing no capsule causes `PyDateTime_IMPORT` to fail.
        modules
            .set_item("datetime", PyModule::new(py, "datetime").unwrap())
            .unwrap();
    });
}

#[test]
#[cfg_attr(
    Py_LIMITED_API,
    should_panic(expected = "module 'datetime' has no attribute 'date'")
)]
fn test_bad_datetime_module_constructor_error() {
    Python::attach(|py| {
        install_bad_datetime_module(py);

        let err = PyDate::new(py, 2018, 1, 1).unwrap_err();
        let expected = if cfg!(Py_3_16) {
            "PyCapsule_Import \"datetime.datetime_CAPI\" is not valid"
        } else {
            "module 'datetime' has no attribute 'datetime_CAPI'"
        };
        assert!(err.to_string().contains(expected), "{err}");
    });
}

#[test]
#[cfg_attr(
    Py_LIMITED_API,
    should_panic(expected = "module 'datetime' has no attribute 'date'")
)]
fn test_bad_datetime_module_type_check() {
    Python::attach(|py| {
        install_bad_datetime_module(py);

        // Type checking under invalid datetime module returns false rather than
        // panicking.
        assert!(!py.None().bind(py).is_instance_of::<PyDate>());
        assert!(!PyErr::occurred(py));
    });
}

#[test]
#[cfg_attr(
    not(Py_LIMITED_API),
    should_panic(expected = "Failed to import the datetime C API")
)]
#[cfg_attr(
    Py_LIMITED_API,
    should_panic(expected = "module 'datetime' has no attribute 'date'")
)]
fn test_bad_datetime_module_get_type_panic() {
    Python::attach(|py| {
        install_bad_datetime_module(py);

        py.get_type::<PyDate>();
    });
}
