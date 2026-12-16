use core::sync::atomic::{AtomicU64, Ordering};
use core::{mem, ptr};
use std::ffi::CString;
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void};

use pyo3_ffi::compat::Py_NewRef;
use pyo3_ffi::*;

#[repr(C)]
pub struct PyId {
    _ob_base: PyObject,
    id: Id,
}

static COUNT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct Id(u64);

impl Id {
    fn new() -> Self {
        Id(COUNT.fetch_add(1, Ordering::Relaxed))
    }
}

unsafe extern "C" fn id_new(
    subtype: *mut PyTypeObject,
    args: *mut PyObject,
    kwds: *mut PyObject,
) -> *mut PyObject {
    if unsafe { PyTuple_Size(args) } != 0 || !kwds.is_null() {
        // We use pyo3-ffi's `c_str!` macro to create null-terminated literals because
        // Rust's string literals are not null-terminated
        // On Rust 1.77 or newer you can use `c"text"` instead.
        unsafe { PyErr_SetString(PyExc_TypeError, c"Id() takes no arguments".as_ptr()) };
        return ptr::null_mut();
    }

    let slf = unsafe { PyType_GenericAlloc(subtype, 0) };

    if slf.is_null() {
        return ptr::null_mut();
    } else {
        let id = Id::new();
        let slf = slf.cast::<PyId>();
        unsafe { (&raw mut (*slf).id).write(id) };
    }

    slf
}

unsafe extern "C" fn id_repr(slf: *mut PyObject) -> *mut PyObject {
    let slf = slf.cast::<PyId>();
    let id = unsafe { (*slf).id.0 };
    let string = format!("Id({})", id);
    unsafe {
        PyUnicode_FromStringAndSize(string.as_ptr().cast::<c_char>(), string.len() as Py_ssize_t)
    }
}

unsafe extern "C" fn id_int(slf: *mut PyObject) -> *mut PyObject {
    let slf = slf.cast::<PyId>();
    let id = unsafe { (*slf).id.0 };
    unsafe { PyLong_FromUnsignedLongLong(id as c_ulonglong) }
}

unsafe extern "C" fn id_richcompare(
    slf: *mut PyObject,
    other: *mut PyObject,
    op: c_int,
) -> *mut PyObject {
    let pytype = unsafe { Py_TYPE(slf) }; // guaranteed to be `sequential.Id`
    if unsafe { Py_TYPE(other) } != pytype {
        return unsafe { Py_NewRef(Py_NotImplemented()) };
    }
    let slf = unsafe { (*slf.cast::<PyId>()).id };
    let other = unsafe { (*other.cast::<PyId>()).id };

    let cmp = match op {
        pyo3_ffi::Py_LT => slf < other,
        pyo3_ffi::Py_LE => slf <= other,
        pyo3_ffi::Py_EQ => slf == other,
        pyo3_ffi::Py_NE => slf != other,
        pyo3_ffi::Py_GT => slf > other,
        pyo3_ffi::Py_GE => slf >= other,
        unrecognized => {
            let msg = CString::new(&*format!(
                "unrecognized richcompare opcode {}",
                unrecognized
            ))
            .unwrap();
            unsafe { PyErr_SetString(PyExc_SystemError, msg.as_ptr()) };
            return ptr::null_mut();
        }
    };

    if cmp {
        unsafe { Py_NewRef(Py_True()) }
    } else {
        unsafe { Py_NewRef(Py_False()) }
    }
}

static mut SLOTS: [PyType_Slot; 6] = [
    PyType_Slot {
        slot: Py_tp_new,
        pfunc: id_new as *mut c_void,
    },
    PyType_Slot {
        slot: Py_tp_doc,
        pfunc: c"An id that is increased every time an instance is created".as_ptr() as *mut c_void,
    },
    PyType_Slot {
        slot: Py_tp_repr,
        pfunc: id_repr as *mut c_void,
    },
    PyType_Slot {
        slot: Py_nb_int,
        pfunc: id_int as *mut c_void,
    },
    PyType_Slot {
        slot: Py_tp_richcompare,
        pfunc: id_richcompare as *mut c_void,
    },
    PyType_Slot {
        slot: 0,
        pfunc: ptr::null_mut(),
    },
];

pub static mut ID_SPEC: PyType_Spec = PyType_Spec {
    name: c"sequential.Id".as_ptr(),
    basicsize: mem::size_of::<PyId>() as c_int,
    itemsize: 0,
    #[cfg(Py_3_10)]
    flags: (Py_TPFLAGS_DEFAULT | Py_TPFLAGS_IMMUTABLETYPE) as c_uint,
    #[cfg(not(Py_3_10))]
    flags: Py_TPFLAGS_DEFAULT as c_uint,
    slots: (&raw mut SLOTS).cast(),
};
