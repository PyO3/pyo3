#[cfg(all(Py_3_15, not(Py_LIMITED_API)))]
pub use crate::PyBytesWriter;

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_Create(
        size: crate::Py_ssize_t,
    ) -> *mut PyBytesWriter {

        if size < 0 {
            crate::PyErr_SetString(crate::PyExc_ValueError, c"size must be >= 0".as_ptr());
            return core::ptr::null_mut();
        }

        let writer: *mut PyBytesWriter = crate::PyMem_Malloc(core::mem::size_of::<PyBytesWriter>()).cast();
        if writer.is_null() {
            crate::PyErr_NoMemory();
            return core::ptr::null_mut();
        }

        (*writer).obj = core::ptr::null_mut();
        (*writer).size = 0;

        if size >= 1 {
            if _PyBytesWriter_Resize_impl(writer, size, 0) < 0 {
                PyBytesWriter_Discard(writer);
                return core::ptr::null_mut();
            }

            (*writer).size = size;
        }

        writer
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_Discard(writer: *mut PyBytesWriter) -> () {
        if writer.is_null() {
            return;
        }

        crate::Py_XDECREF((*writer).obj);
        crate::PyMem_Free(writer.cast());
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_Finish(writer: *mut PyBytesWriter) -> *mut crate::PyObject {
        PyBytesWriter_FinishWithSize(writer, (*writer).size)
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_FinishWithSize(writer: *mut PyBytesWriter, size: crate::Py_ssize_t) -> *mut crate::PyObject {
        if size < 0 || size > (*writer).size {
            crate::PyErr_SetString(crate::PyExc_ValueError, c"size out of range".as_ptr());
            PyBytesWriter_Discard(writer);
            return core::ptr::null_mut();
        }

        let result = if size == 0 {
            crate::PyBytes_FromStringAndSize(c"".as_ptr(), 0)
        } else if (*writer).obj.is_null() {
            crate::PyBytes_FromStringAndSize(PyBytesWriter_GetData(writer).cast(), size)
        } else {
            if size != crate::PyBytes_Size((*writer).obj) && crate::_PyBytes_Resize(&mut (*writer).obj, size) < 0 {
                PyBytesWriter_Discard(writer);
                return core::ptr::null_mut();
            }
            core::mem::replace(&mut (*writer).obj, core::ptr::null_mut())
        };

        PyBytesWriter_Discard(writer);
        result
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_GetData(writer: *mut PyBytesWriter) -> *mut core::ffi::c_void {
        if (*writer).obj.is_null() {
            (&raw mut (*writer).small_buffer).cast()
        } else {
            crate::PyBytes_AsString((*writer).obj).cast()
        }
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_GetSize(writer: *mut PyBytesWriter) -> crate::Py_ssize_t {
        (*writer).size
    }
);

#[cfg(not(Py_LIMITED_API))]
compat_function!(
    originally_defined_for(all(Py_3_15, not(Py_LIMITED_API)));

    #[inline]
    pub unsafe fn PyBytesWriter_Resize(writer: *mut PyBytesWriter, size: crate::Py_ssize_t) -> core::ffi::c_int {
        if size < 0 {
            crate::PyErr_SetString(crate::PyExc_ValueError, c"size must be >= 0".as_ptr());
            return -1;
        }
        if _PyBytesWriter_Resize_impl(writer, size, 1) < 0 {
            return -1;
        }
        (*writer).size = size;
        0
    }
);

#[repr(C)]
#[cfg(not(any(Py_3_15, Py_LIMITED_API)))]
pub struct PyBytesWriter {
    // NB this buffer is not always initialized, avoiding `MaybeUninit` keeps
    // the code looking "more like" the C API but we have to be careful to not
    // take references to it.
    small_buffer: [core::ffi::c_char; 256],
    obj: *mut crate::PyObject,
    size: crate::Py_ssize_t,
}

#[inline]
#[cfg(not(any(Py_3_15, Py_LIMITED_API)))]
unsafe fn _PyBytesWriter_Resize_impl(
    writer: *mut PyBytesWriter,
    mut size: crate::Py_ssize_t,
    resize: core::ffi::c_int,
) -> core::ffi::c_int {
    let overallocate = resize;
    assert!(size >= 0);

    let allocated = if (*writer).obj.is_null() {
        // TODO: can use `core::mem::size_of_val_raw` with MSRV above 1.99
        const fn size_of_val_raw<T>(_: *const T) -> usize {
            core::mem::size_of::<T>()
        }

        size_of_val_raw(&raw const (*writer).small_buffer) as _
    } else {
        crate::PyBytes_Size((*writer).obj)
    };

    if size <= allocated {
        return 0;
    }

    if overallocate > 0 {
        #[cfg(windows)]
        if size <= (crate::PY_SSIZE_T_MAX - size / 2) {
            size += size / 2;
        }

        #[cfg(not(windows))]
        if size <= (crate::PY_SSIZE_T_MAX - size / 4) {
            size += size / 4;
        }
    }

    // NB don't use `_PyBytes_Resize` here because it will destroy the buffer on error, which
    // diverges from the behavior of `PyBytesWriter_Resize` in CPython. So just always allocate
    // a fresh buffer and copy over.
    let obj = crate::PyBytes_FromStringAndSize(core::ptr::null(), size);
    if obj.is_null() {
        return -1;
    }

    if (*writer).size > 0 {
        core::ptr::copy_nonoverlapping(
            PyBytesWriter_GetData(writer).cast(),
            crate::PyBytes_AsString(obj),
            (*writer).size as usize,
        );
    }
    crate::Py_XDECREF(core::mem::replace(&mut (*writer).obj, obj));

    0
}
