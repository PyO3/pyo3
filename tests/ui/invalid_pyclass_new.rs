//@revisions: default nostd inspect
//@[default,nostd] no-experimental-inspect
//@[inspect] with-experimental-inspect
//@[default,inspect] with-std
//@[nostd] no-std

use pyo3::prelude::*;

#[pyclass]
struct InvalidNewReturn;

struct Invalid;

#[pymethods]
impl InvalidNewReturn {
    #[new]
    fn new() -> Invalid {
        //~^ ERROR: `Invalid` cannot be used as the return value for `#[new]` methods
        Invalid
    }
}

fn main() {}
