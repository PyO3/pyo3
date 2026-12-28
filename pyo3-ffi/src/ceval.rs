use crate::object::PyObject;
use crate::pytypedefs::PyThreadState;
use core::ffi::{c_char, c_int, c_void};

extern_libpython! {
    pub fn PyEval_EvalCode(
        arg1: *mut PyObject,
        arg2: *mut PyObject,
        arg3: *mut PyObject,
    ) -> *mut PyObject;

    pub fn PyEval_EvalCodeEx(
        co: *mut PyObject,
        globals: *mut PyObject,
        locals: *mut PyObject,
        args: *const *mut PyObject,
        argc: c_int,
        kwds: *const *mut PyObject,
        kwdc: c_int,
        defs: *const *mut PyObject,
        defc: c_int,
        kwdefs: *mut PyObject,
        closure: *mut PyObject,
    ) -> *mut PyObject;

    #[cfg(not(Py_3_13))]
    #[deprecated(note = "Python 3.9")]
    pub fn PyEval_CallObjectWithKeywords(
        func: *mut PyObject,
        obj: *mut PyObject,
        kwargs: *mut PyObject,
    ) -> *mut PyObject;
}

#[cfg(not(Py_3_13))]
#[deprecated(note = "Python 3.9")]
#[inline]
pub unsafe fn PyEval_CallObject(func: *mut PyObject, arg: *mut PyObject) -> *mut PyObject {
    #[allow(deprecated)]
    PyEval_CallObjectWithKeywords(func, arg, core::ptr::null_mut())
}

extern_libpython! {
    #[cfg(not(Py_3_13))]
    #[deprecated(note = "Python 3.9")]
    pub fn PyEval_CallFunction(obj: *mut PyObject, format: *const c_char, ...) -> *mut PyObject;
    #[cfg(not(Py_3_13))]
    #[deprecated(note = "Python 3.9")]
    pub fn PyEval_CallMethod(
        obj: *mut PyObject,
        methodname: *const c_char,
        format: *const c_char,
        ...
    ) -> *mut PyObject;
    pub fn PyEval_GetBuiltins() -> *mut PyObject;
    pub fn PyEval_GetGlobals() -> *mut PyObject;
    pub fn PyEval_GetLocals() -> *mut PyObject;
    pub fn PyEval_GetFrame() -> *mut crate::PyFrameObject;

    #[cfg(Py_3_13)]
    #[cfg_attr(PyPy, link_name = "PyPyEval_GetFrameBuiltins")]
    pub fn PyEval_GetFrameBuiltins() -> *mut PyObject;
    #[cfg(Py_3_13)]
    #[cfg_attr(PyPy, link_name = "PyPyEval_GetFrameGlobals")]
    pub fn PyEval_GetFrameGlobals() -> *mut PyObject;
    #[cfg(Py_3_13)]
    #[cfg_attr(PyPy, link_name = "PyPyEval_GetFrameLocals")]
    pub fn PyEval_GetFrameLocals() -> *mut PyObject;

    pub fn Py_AddPendingCall(
        func: Option<extern "C" fn(arg1: *mut c_void) -> c_int>,
        arg: *mut c_void,
    ) -> c_int;
    pub fn Py_MakePendingCalls() -> c_int;

    pub fn Py_SetRecursionLimit(arg1: c_int);
    pub fn Py_GetRecursionLimit() -> c_int;

    pub fn Py_EnterRecursiveCall(arg1: *const c_char) -> c_int;
    pub fn Py_LeaveRecursiveCall();

    pub fn PyEval_GetFuncName(arg1: *mut PyObject) -> *const c_char;
    pub fn PyEval_GetFuncDesc(arg1: *mut PyObject) -> *const c_char;

    pub fn PyEval_EvalFrame(arg1: *mut crate::PyFrameObject) -> *mut PyObject;
    pub fn PyEval_EvalFrameEx(f: *mut crate::PyFrameObject, exc: c_int) -> *mut PyObject;

    pub fn PyEval_SaveThread() -> *mut PyThreadState;

    #[cfg(not(Py_3_13))]
    #[deprecated(
        note = "Deprecated in Python 3.9, this function always returns true in Python 3.7 or newer."
    )]
    pub fn PyEval_ThreadsInitialized() -> c_int;
    #[cfg(not(Py_3_16))]
    #[deprecated(
        note = "Deprecated in Python 3.9, this function does nothing in Python 3.7 or newer."
    )]
    pub fn PyEval_InitThreads();
    #[cfg(not(Py_3_13))]
    #[deprecated(note = "Deprecated in Python 3.2")]
    pub fn PyEval_AcquireLock();
    #[cfg(not(Py_3_13))]
    #[deprecated(note = "Deprecated in Python 3.2")]
    pub fn PyEval_ReleaseLock();
    pub fn PyEval_AcquireThread(tstate: *mut PyThreadState);
    pub fn PyEval_ReleaseThread(tstate: *mut PyThreadState);
}

// PyEval_RestoreThread calls take_gil, which calls pthread_exit on non-main threads
// during interpreter finalization on Python < 3.14. Redirect to the "safe" version that hangs instead,
// as Python 3.14 does.
// See https://github.com/rust-lang/rust/issues/135929
// C-unwind only supported (and necessary) since 1.71. Python 3.14+ does not do
// pthread_exit from PyEval_RestoreThread (https://github.com/python/cpython/issues/87135).
#[cfg(not(any(Py_3_14, target_arch = "wasm32")))]
mod raw {
    use crate::pytypedefs::PyThreadState;
    extern_libpython! { "C-unwind" {
        pub fn PyEval_RestoreThread(tstate: *mut PyThreadState);
    }}
}

#[cfg(any(Py_3_14, target_arch = "wasm32"))]
extern_libpython! {
    pub fn PyEval_RestoreThread(tstate: *mut PyThreadState);
}

#[cfg(not(any(Py_3_14, target_arch = "wasm32")))]
pub unsafe extern "C" fn PyEval_RestoreThread(tstate: *mut PyThreadState) {
    // Same note as in PyGILState_Ensure
    let guard = crate::impl_::HangThread;
    raw::PyEval_RestoreThread(tstate);
    core::mem::forget(guard);
}

// skipped Py_BEGIN_ALLOW_THREADS
// skipped Py_BLOCK_THREADS
// skipped Py_UNBLOCK_THREADS
// skipped Py_END_ALLOW_THREADS
// skipped FVC_MASK
// skipped FVC_NONE
// skipped FVC_STR
// skipped FVC_REPR
// skipped FVC_ASCII
// skipped FVS_MASK
// skipped FVS_HAVE_SPEC
