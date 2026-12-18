//! Test for [#220](https://github.com/PyO3/pyo3/issues/220)

use pyo3::prelude::*;

#[pymodule(gil_used = false)]
pub mod subclassing {
    use pyo3::prelude::*;
    #[cfg(not(any(Py_LIMITED_API, GraalPy)))]
    use pyo3::types::PyDict;

    #[pyclass(subclass)]
    pub struct Subclassable {}

    #[pymethods]
    impl Subclassable {
        #[new]
        fn new() -> Self {
            Subclassable {}
        }

        fn __str__(&self) -> &'static str {
            "Subclassable"
        }
    }

    // `#[new]` returns an existing object, so calling a Python subclass gives an instance of this class
    #[pyclass(subclass)]
    pub struct SubclassableReturningExisting {}

    #[pymethods]
    impl SubclassableReturningExisting {
        #[new]
        fn new(py: Python<'_>) -> PyResult<Py<Self>> {
            Py::new(py, Self {})
        }
    }

    #[pyclass(extends = Subclassable)]
    pub struct Subclass {}

    #[pymethods]
    impl Subclass {
        #[new]
        fn new() -> PyClassInitializer<Self> {
            PyClassInitializer::from(Subclassable::new()).add_subclass(Self {})
        }

        fn __str__(&self) -> &'static str {
            "Subclass"
        }
    }

    #[cfg(not(any(Py_LIMITED_API, GraalPy)))]
    #[pyclass(extends = PyDict)]
    pub struct SubDict {}

    #[cfg(not(any(Py_LIMITED_API, GraalPy)))]
    #[pymethods]
    impl SubDict {
        #[new]
        fn new() -> Self {
            Self {}
        }

        fn __str__(&self) -> &'static str {
            "SubDict"
        }
    }
}
