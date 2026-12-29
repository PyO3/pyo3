use crate::PyObject;
#[cfg(not(RustPython))]
use crate::PyTypeObject;

extern_libpython! {
    pub fn Py_GenericAlias(origin: *mut PyObject, args: *mut PyObject) -> *mut PyObject;

    #[cfg(not(RustPython))]
    pub static mut Py_GenericAliasType: PyTypeObject;
}
