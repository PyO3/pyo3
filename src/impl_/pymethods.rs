// TODO https://github.com/PyO3/pyo3/issues/5487
#![allow(clippy::undocumented_unsafe_blocks)]

use pyo3_ffi::Py_TPFLAGS_HEAPTYPE;

use crate::exceptions::PyStopAsyncIteration;
use crate::impl_::callback::IntoPyCallbackOutput;
#[cfg(feature = "experimental-inspect")]
use crate::impl_::introspection::PyReturnType;
use crate::impl_::panic::PanicTrap;
use crate::impl_::pyclass::PyClassDict as _;
#[cfg(feature = "experimental-inspect")]
use crate::inspect::PyStaticExpr;
use crate::instance::PyBorrowedUnbound;
use crate::internal::get_slot::{TP_BASE, TP_CLEAR, TP_TRAVERSE};
use crate::internal::pyclass_init::PyClassInit;
use crate::internal::state::ForbidAttaching;
use crate::pycell::impl_::PyClassObjectLayout;
use crate::pyclass::gc::{PyClassTraverseGuard, PyTraverseError, PyVisit, make_traverse_result};
use crate::types::PyType;
use crate::{Borrowed, Bound, Py, PyAny, PyClass, PyErr, PyResult, Python, ffi};
use core::ffi::CStr;
use core::ffi::{c_int, c_void};
use core::fmt;
use core::ptr::{NonNull, null_mut};

use super::pyclass::PyClassImpl;
use super::trampoline;

/// `PyMethodDefType` represents different types of Python callable objects.
/// It is used by the `#[pymethods]` attribute.
#[derive(Copy, Clone)]
pub enum PyMethodDefType {
    /// Represents a class method (might be `classmethod` or `staticmethod`, depends on `ml_flags`)
    Method(PyMethodDef),
    /// Represents class attribute, used by `#[attribute]`
    ClassAttribute(PyClassAttributeDef),
    /// Represents getter descriptor, used by `#[getter]`
    Getter(PyGetterDef),
    /// Represents setter descriptor, used by `#[setter]` and `#[deleter]`
    Setter(PySetterDef),
    /// Represents deleter descriptor, used by `#[deleter]`
    Deleter(PyDeleterDef),
    /// Represents a struct member
    StructMember(ffi::PyMemberDef),
}

#[derive(Copy, Clone, Debug)]
pub enum PyMethodType {
    PyCFunction(ffi::PyCFunction),
    PyCFunctionWithKeywords(ffi::PyCFunctionWithKeywords),
    #[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
    PyCFunctionFastWithKeywords(ffi::PyCFunctionFastWithKeywords),
}

pub type PyClassAttributeFactory = for<'p> fn(Python<'p>) -> PyResult<Py<PyAny>>;

#[derive(Copy, Clone, Debug)]
pub struct PyMethodDef {
    pub(crate) ml_name: &'static CStr,
    pub(crate) ml_meth: PyMethodType,
    pub(crate) ml_flags: c_int,
    pub(crate) ml_doc: &'static CStr,
}

#[derive(Copy, Clone)]
pub struct PyClassAttributeDef {
    pub(crate) name: &'static CStr,
    pub(crate) meth: PyClassAttributeFactory,
}

#[derive(Copy, Clone)]
pub struct PyGetterDef {
    pub(crate) name: &'static CStr,
    pub(crate) meth: Getter,
    pub(crate) doc: Option<&'static CStr>,
}

#[derive(Copy, Clone)]
pub struct PySetterDef {
    pub(crate) name: &'static CStr,
    pub(crate) meth: Setter,
    pub(crate) doc: Option<&'static CStr>,
}

#[derive(Copy, Clone)]
pub struct PyDeleterDef {
    pub(crate) name: &'static CStr,
    pub(crate) meth: Deleter,
    pub(crate) doc: Option<&'static CStr>,
}

/// Abstraction around fastcall calling convention, which is only available in Python 3.10 and up,
/// can inline this directly into the proc macro when Python 3.10 support dropped
#[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
#[macro_export]
#[doc(hidden)]
macro_rules! maybe_define_fastcall_function_with_keywords {
    ($name:ident, $py:ident, $slf:ident, $args:ident, $nargs:ident, $kwargs:ident, $body:block) => {
        #[allow(non_snake_case)]
        unsafe fn $name<'py>(
            $py: $crate::Python<'py>,
            $slf: *mut $crate::ffi::PyObject,
            $args: *const *mut $crate::ffi::PyObject,
            $nargs: $crate::ffi::Py_ssize_t,
            $kwargs: *mut $crate::ffi::PyObject
        ) -> $crate::PyResult<*mut $crate::ffi::PyObject> $body
    };
}

/// On older abi3 versions, required to use varargs calling convention
#[cfg(not(any(Py_3_10, not(Py_LIMITED_API))))]
#[macro_export]
#[doc(hidden)]
macro_rules! maybe_define_fastcall_function_with_keywords {
    ($name:ident, $py:ident, $slf:ident, $args:ident, $nargs:ident, $kwargs:ident, $body:block) => {
        #[allow(non_snake_case)]
        unsafe fn $name<'py>(
            $py: $crate::Python<'py>,
            $slf: *mut $crate::ffi::PyObject,
            $args: *mut $crate::ffi::PyObject,
            $kwargs: *mut $crate::ffi::PyObject
        ) -> $crate::PyResult<*mut $crate::ffi::PyObject> $body
    };
}

pub use crate::maybe_define_fastcall_function_with_keywords;

#[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
#[macro_export]
#[doc(hidden)]
macro_rules! maybe_extract_arguments_fastcall {
    ($description:ident, $py:ident, $args:ident, $nargs:ident, $kwargs:ident, $args_array:ident, $args_handler:ty, $kwargs_handler:ty) => {
        // SAFETY: guaranteed by the proc macro that all args to extract_arguments_fastcall are valid
        unsafe {
            $description.extract_arguments_fastcall::<$args_handler, $kwargs_handler>(
                $py,
                $args,
                $nargs,
                $kwargs,
                &mut $args_array,
            )
        }
    };
}

#[cfg(not(any(Py_3_10, not(Py_LIMITED_API))))]
#[macro_export]
#[doc(hidden)]
macro_rules! maybe_extract_arguments_fastcall {
    ($description:ident, $py:ident, $args:ident, $nargs:ident, $kwargs:ident, $args_array:ident, $args_handler:ty, $kwargs_handler:ty) => {
        // SAFETY: guaranteed by the proc macro that all args to extract_arguments_tuple_dict are valid
        unsafe {
            $description.extract_arguments_tuple_dict::<$args_handler, $kwargs_handler>(
                $py,
                $args,
                $kwargs,
                &mut $args_array,
            )
        }
    };
}

pub use crate::maybe_extract_arguments_fastcall;

impl PyMethodDef {
    /// Define a function that takes no arguments.
    pub const fn noargs(
        ml_name: &'static CStr,
        cfunction: ffi::PyCFunction,
        ml_doc: &'static CStr,
    ) -> Self {
        Self {
            ml_name,
            ml_meth: PyMethodType::PyCFunction(cfunction),
            ml_flags: ffi::METH_NOARGS,
            ml_doc,
        }
    }

    /// Define a function that takes arbitrary arguments as a tuple and dict.
    pub const fn cfunction_with_keywords(
        ml_name: &'static CStr,
        cfunction: ffi::PyCFunctionWithKeywords,
        ml_doc: &'static CStr,
    ) -> Self {
        Self {
            ml_name,
            ml_meth: PyMethodType::PyCFunctionWithKeywords(cfunction),
            ml_flags: ffi::METH_VARARGS | ffi::METH_KEYWORDS,
            ml_doc,
        }
    }

    /// Define a function that takes arbitrary arguments as a C-style array and tuple of keyword arguments.
    #[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
    pub const fn fastcall_cfunction_with_keywords(
        ml_name: &'static CStr,
        cfunction: ffi::PyCFunctionFastWithKeywords,
        ml_doc: &'static CStr,
    ) -> Self {
        Self {
            ml_name,
            ml_meth: PyMethodType::PyCFunctionFastWithKeywords(cfunction),
            ml_flags: ffi::METH_FASTCALL | ffi::METH_KEYWORDS,
            ml_doc,
        }
    }

    /// Abstraction over fastcall to fall back to varargs on older Python versions.
    pub const fn maybe_fastcall_cfunction_with_keywords(
        ml_name: &'static CStr,
        #[cfg(any(Py_3_10, not(Py_LIMITED_API)))] cfunction: ffi::PyCFunctionFastWithKeywords,
        // on older abi3 versions, Fastcall not supported
        #[cfg(not(any(Py_3_10, not(Py_LIMITED_API))))] cfunction: ffi::PyCFunctionWithKeywords,
        ml_doc: &'static CStr,
    ) -> Self {
        #[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
        {
            Self::fastcall_cfunction_with_keywords(ml_name, cfunction, ml_doc)
        }

        #[cfg(not(any(Py_3_10, not(Py_LIMITED_API))))]
        {
            Self::cfunction_with_keywords(ml_name, cfunction, ml_doc)
        }
    }

    pub const fn flags(mut self, flags: c_int) -> Self {
        self.ml_flags |= flags;
        self
    }

    pub const fn into_raw(self) -> ffi::PyMethodDef {
        let meth = match self.ml_meth {
            PyMethodType::PyCFunction(meth) => ffi::PyMethodDefPointer { PyCFunction: meth },
            PyMethodType::PyCFunctionWithKeywords(meth) => ffi::PyMethodDefPointer {
                PyCFunctionWithKeywords: meth,
            },
            #[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
            PyMethodType::PyCFunctionFastWithKeywords(meth) => ffi::PyMethodDefPointer {
                PyCFunctionFastWithKeywords: meth,
            },
        };

        ffi::PyMethodDef {
            ml_name: self.ml_name.as_ptr(),
            ml_meth: meth,
            ml_flags: self.ml_flags,
            ml_doc: self.ml_doc.as_ptr(),
        }
    }
}

impl PyClassAttributeDef {
    /// Define a class attribute.
    pub const fn new(name: &'static CStr, meth: PyClassAttributeFactory) -> Self {
        Self { name, meth }
    }
}

// Manual implementation because `Python<'_>` does not implement `Debug` and
// trait bounds on `fn` compiler-generated derive impls are too restrictive.
impl fmt::Debug for PyClassAttributeDef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PyClassAttributeDef")
            .field("name", &self.name)
            .finish()
    }
}

/// Class getter / setters
pub(crate) type Getter =
    for<'py> unsafe fn(Python<'py>, NonNull<ffi::PyObject>) -> PyResult<*mut ffi::PyObject>;
pub(crate) type Setter = for<'py> unsafe fn(
    Python<'py>,
    NonNull<ffi::PyObject>,
    NonNull<ffi::PyObject>,
) -> PyResult<c_int>;
pub(crate) type Deleter =
    for<'py> unsafe fn(Python<'py>, NonNull<ffi::PyObject>) -> PyResult<c_int>;

impl PyGetterDef {
    /// Define a getter.
    pub const fn new(name: &'static CStr, getter: Getter, doc: Option<&'static CStr>) -> Self {
        Self {
            name,
            meth: getter,
            doc,
        }
    }
}

impl PySetterDef {
    /// Define a setter.
    pub const fn new(name: &'static CStr, setter: Setter, doc: Option<&'static CStr>) -> Self {
        Self {
            name,
            meth: setter,
            doc,
        }
    }
}

impl PyDeleterDef {
    /// Define a deleter.
    pub const fn new(name: &'static CStr, deleter: Deleter, doc: Option<&'static CStr>) -> Self {
        Self {
            name,
            meth: deleter,
            doc,
        }
    }
}

/// Calls an implementation of __traverse__ for tp_traverse
///
/// NB cannot accept `'static` visitor, this is a sanity check below:
///
/// ```rust,compile_fail
/// use pyo3::prelude::*;
/// use pyo3::pyclass::{PyTraverseError, PyVisit};
///
/// #[pyclass]
/// struct Foo;
///
/// #[pymethods]
/// impl Foo {
///     fn __traverse__(&self, _visit: PyVisit<'static>) -> Result<(), PyTraverseError> {
///         Ok(())
///     }
/// }
/// ```
///
/// Elided lifetime should compile ok:
///
/// ```rust,no_run
/// use pyo3::prelude::*;
/// use pyo3::pyclass::{PyTraverseError, PyVisit};
///
/// #[pyclass]
/// struct Foo;
///
/// #[pymethods]
/// impl Foo {
///     fn __traverse__(&self, _visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
///         Ok(())
///     }
/// }
/// ```
#[doc(hidden)]
pub unsafe extern "C" fn tp_traverse<T>(
    slf: *mut ffi::PyObject,
    visit: ffi::visitproc,
    arg: *mut c_void,
) -> c_int
where
    T: PyClass,
{
    // It is important the implementation of `__traverse__` cannot safely access the interpreter,
    // c.f. https://github.com/PyO3/pyo3/issues/3165, and hence we do not expose our Python
    // token to the user code and forbid safe methods for attaching.
    // (This includes enforcing the `&self` method receiver as e.g. `PyRef<Self>` could
    // reconstruct a Python token via `PyRef::py`.)
    //
    // The traversal lives in `traverse_impl` so that it can return early: `trap` is armed until
    // `disarm` below, and dropping it armed panics, which aborts out of `tp_traverse`.
    let trap = PanicTrap::new("uncaught panic inside __traverse__ handler");
    let lock = ForbidAttaching::during_traverse();

    // SAFETY: Python will always call `tp_traverse` with a non-null pointer
    // to a valid instance of `T`. The borrowed lifetime `'a` is only passed to
    // `traverse_impl`; it does not widen outside this function call.
    let slf = unsafe {
        PyBorrowedUnbound::from_non_null(NonNull::new_unchecked(slf)).cast_unchecked::<T>()
    };

    let call_traverse_impl =
        move || unsafe { traverse_impl::<T>(slf, visit, arg, tp_traverse::<T>) };

    let retval = cfg_select! {
        all(panic = "unwind", wip_feature_std) => {
            std::panic::catch_unwind(core::panic::AssertUnwindSafe(call_traverse_impl))
        },

        _ => Ok::<_, core::convert::Infallible>(call_traverse_impl()),
    };

    let retval = match retval {
        Ok(Ok(())) => 0,
        Ok(Err(traverse_error)) => traverse_error.into_inner(),
        Err(_err) => -1,
    };

    // Drop lock before trap just in case dropping lock panics
    drop(lock);
    trap.disarm();
    retval
}

/// Visits the base type, the instance `__dict__` and the pyclass's own data, stopping as soon as
/// one of them returns non-zero.
///
/// # Safety
/// - `slf` must be a valid pointer to an instance of `T`.
/// - Must only be called from `tp_traverse`, which holds the `PanicTrap` and `ForbidAttaching`
///   lock this relies on.
unsafe fn traverse_impl<'a, T>(
    slf: PyBorrowedUnbound<'a, T>,
    visit: ffi::visitproc,
    arg: *mut c_void,
    current_traverse: ffi::traverseproc,
) -> Result<(), PyTraverseError>
where
    T: PyClass,
{
    unsafe { call_super_traverse(slf.as_ptr(), visit, arg, current_traverse) }?;

    // The `__dict__` is not Rust data, so it is visited without the thread and borrow checks
    // below: it must stay reachable to the GC even when the pyclass data cannot be traversed.
    make_traverse_result(unsafe {
        T::Layout::contents_during_gc(slf)
            .dict
            .traverse_dict(visit, arg)
    })?;

    // If we cannot safely obtain Rust state to traverse, we cannot traverse the object.
    let Some(guard) = PyClassTraverseGuard::<T>::try_from_class_object(slf) else {
        return Ok(());
    };

    // SAFETY: `visit` and `arg` are a pair from the Python interpreter, `'a` is bound here to
    // the anonymous lifetime of `__traverse__` and so can't be promoted to `'static` by construction.
    let visit = unsafe { PyVisit::new(visit, arg) };

    T::__traverse__(&guard, visit)
}

/// Call super-type traverse method, if necessary.
///
/// Adapted from <https://github.com/cython/cython/blob/7acfb375fb54a033f021b0982a3cd40c34fb22ac/Cython/Utility/ExtensionTypes.c#L386>
///
/// TODO: There are possible optimizations over looking up the base type in this way
/// - if the base type is known in this module, can potentially look it up directly in module state
///   (when we have it)
/// - if the base type is a Python builtin, can jut call the C function directly
/// - if the base type is a PyO3 type defined in the same module, can potentially do similar to
///   tp_alloc where we solve this at compile time
unsafe fn call_super_traverse(
    obj: *mut ffi::PyObject,
    visit: ffi::visitproc,
    arg: *mut c_void,
    current_traverse: ffi::traverseproc,
) -> Result<(), PyTraverseError> {
    // SAFETY: it's OK to make a PyBorrowedUnbound because gc is running and the type object
    //         will not be modified.
    let mut ty =
        unsafe { PyBorrowedUnbound::from_type_ptr(NonNull::new_unchecked(ffi::Py_TYPE(obj))) };
    let this_type = ty;
    let mut traverse: Option<ffi::traverseproc>;

    // First find the current type by the current_traverse function
    loop {
        traverse = ty.get_slot(TP_TRAVERSE);
        if traverse_eq(traverse, current_traverse) {
            break;
        }
        let base_ty = ty.get_slot(TP_BASE);
        match NonNull::new(base_ty) {
            Some(base_ty) => ty = unsafe { PyBorrowedUnbound::from_type_ptr(base_ty) },
            // FIXME: return an error if current type not in the MRO? Should be impossible.
            None => return Ok(()),
        }
    }

    // Get first base which has a different traverse function
    while traverse_eq(traverse, current_traverse) {
        let base_ty = ty.get_slot(TP_BASE);
        match NonNull::new(base_ty) {
            Some(base_ty) => ty = unsafe { PyBorrowedUnbound::from_type_ptr(base_ty) },
            None => break,
        }
        traverse = ty.get_slot(TP_TRAVERSE);
    }

    // If the base with a different traverse is not a heap type, this type is responsible
    // for traversing the type object of this heap type (all PyO3 types are heap types).
    //
    // See also <https://github.com/python/cpython/blob/10a84540c2c2533e31f5f0649cc4e4afdd991ba2/Objects/typeobject.c#L2574-L2583>
    // which demonstrates CPython's expectation that the base heap type is responsible
    // for the traversal of the instance's type object.
    if unsafe { ffi::PyType_HasFeature(ty.as_type_ptr(), Py_TPFLAGS_HEAPTYPE) } == 0 {
        // If the base does not exist or is not a heap type, we are responsible for
        // traversing the type object now (all PyO3 types are heap types).
        debug_assert_eq!(
            unsafe { ffi::PyType_HasFeature(this_type.as_type_ptr(), Py_TPFLAGS_HEAPTYPE) },
            1
        );
        make_traverse_result(unsafe { visit(this_type.as_ptr(), arg) })?;
    }

    // If we found a type with a different traverse function, call it
    if let Some(traverse) = traverse {
        return make_traverse_result(unsafe { traverse(obj, visit, arg) });
    }

    // FIXME same question as cython: what if the current type is not in the MRO?
    Ok(())
}

fn traverse_eq(f: Option<ffi::traverseproc>, g: ffi::traverseproc) -> bool {
    let Some(f) = f else { return false };
    core::ptr::fn_addr_eq(f, g)
}

/// Calls an implementation of __clear__ for tp_clear
pub unsafe fn _call_clear<T>(
    slf: *mut ffi::PyObject,
    impl_: for<'py> unsafe fn(Python<'py>, *mut ffi::PyObject) -> PyResult<()>,
    current_clear: ffi::inquiry,
) -> c_int
where
    T: PyClass,
{
    unsafe {
        trampoline::trampoline(move |py| {
            let super_retval = call_super_clear(py, slf, current_clear);
            if super_retval != 0 {
                return Err(PyErr::fetch(py));
            }
            impl_(py, slf)?;

            // Clear the `__dict__`, breaking any reference cycle through the instance's
            // attributes.
            //
            // SAFETY: `slf` is a valid instance of `T`. A shared reference suffices: clearing
            // the `__dict__` never touches the pyclass data, so needs no borrow check.
            let class_object: &<T as PyClassImpl>::Layout = &*slf.cast();
            class_object.contents().dict.clear_dict(py);

            Ok(0)
        })
    }
}

/// `tp_clear` for a `#[pyclass]` which defines no `__clear__` of its own: calls the base type
/// and clears the instance `__dict__` (if it is a `#[pyclass(dict)]`).
pub unsafe extern "C" fn synthesized_clear<T>(slf: *mut ffi::PyObject) -> c_int
where
    T: PyClass,
{
    unsafe { _call_clear::<T>(slf, |_, _| Ok(()), synthesized_clear::<T>) }
}

/// Call super-type traverse method, if necessary.
///
/// Adapted from <https://github.com/cython/cython/blob/7acfb375fb54a033f021b0982a3cd40c34fb22ac/Cython/Utility/ExtensionTypes.c#L386>
///
/// TODO: There are possible optimizations over looking up the base type in this way
/// - if the base type is known in this module, can potentially look it up directly in module state
///   (when we have it)
/// - if the base type is a Python builtin, can jut call the C function directly
/// - if the base type is a PyO3 type defined in the same module, can potentially do similar to
///   tp_alloc where we solve this at compile time
unsafe fn call_super_clear(
    py: Python<'_>,
    obj: *mut ffi::PyObject,
    current_clear: ffi::inquiry,
) -> c_int {
    let mut ty = unsafe { PyType::from_borrowed_type_ptr(py, ffi::Py_TYPE(obj)) };
    let mut clear: Option<ffi::inquiry>;

    // First find the current type by the current_clear function
    loop {
        clear = ty.get_slot(TP_CLEAR);
        if clear_eq(clear, current_clear) {
            break;
        }
        let base = ty.get_slot(TP_BASE);
        if base.is_null() {
            // FIXME: return an error if current type not in the MRO? Should be impossible.
            return 0;
        }
        ty = unsafe { PyType::from_borrowed_type_ptr(py, base) };
    }

    // Get first base which has a different clear function
    while clear_eq(clear, current_clear) {
        let base = ty.get_slot(TP_BASE);
        if base.is_null() {
            break;
        }
        ty = unsafe { PyType::from_borrowed_type_ptr(py, base) };
        clear = ty.get_slot(TP_CLEAR);
    }

    // If we found a type with a different clear function, call it
    if let Some(clear) = clear {
        return unsafe { clear(obj) };
    }

    // FIXME same question as cython: what if the current type is not in the MRO?
    0
}

fn clear_eq(f: Option<ffi::inquiry>, g: ffi::inquiry) -> bool {
    let Some(f) = f else { return false };
    core::ptr::fn_addr_eq(f, g)
}

// `__next__` and `__anext__` may say "iteration is over" by returning `None`, written either as
// `Option<T>` or as `Result<Option<T>, E>`. The slot conversion and the `experimental-inspect`
// type hint both read that off the same wrapper: the inherent items below match those two shapes
// and win over the blanket fallback impls, which cover every other return type. The sync and the
// async wrapper come from one macro so they cannot drift apart either.
macro_rules! iter_next_output {
    ($wrapper:ident, $convert_fallback:ident, $type_fallback:ident, exhausted: $exhausted:expr) => {
        pub struct $wrapper<T>(pub T);

        // The conversion bound sits on the method rather than on the impl, so that a return type
        // which cannot be converted at all is reported as the missing `IntoPyCallbackOutput`
        // rather than as this trait not being implemented.
        pub trait $convert_fallback {
            type Value;

            fn convert<'py, Target>(self, py: Python<'py>) -> PyResult<Target>
            where
                Self::Value: IntoPyCallbackOutput<'py, Target>;
        }

        impl<Value> $convert_fallback for $wrapper<Value> {
            type Value = Value;

            #[inline]
            fn convert<'py, Target>(self, py: Python<'py>) -> PyResult<Target>
            where
                Value: IntoPyCallbackOutput<'py, Target>,
            {
                self.0.convert(py)
            }
        }

        #[cfg(feature = "experimental-inspect")]
        pub trait $type_fallback {
            const OUTPUT_TYPE: PyStaticExpr;
        }

        #[cfg(feature = "experimental-inspect")]
        impl<T: PyReturnType> $type_fallback for $wrapper<T> {
            const OUTPUT_TYPE: PyStaticExpr = <T as PyReturnType>::OUTPUT_TYPE;
        }

        impl<Value> $wrapper<Option<Value>> {
            #[inline]
            pub fn convert<'py>(self, py: Python<'py>) -> PyResult<*mut ffi::PyObject>
            where
                Value: IntoPyCallbackOutput<'py, *mut ffi::PyObject>,
            {
                match self.0 {
                    Some(value) => value.convert(py),
                    None => $exhausted,
                }
            }
        }

        #[cfg(feature = "experimental-inspect")]
        impl<Value: PyReturnType> $wrapper<Option<Value>> {
            pub const OUTPUT_TYPE: PyStaticExpr = <Value as PyReturnType>::OUTPUT_TYPE;
        }

        impl<Value, Error> $wrapper<Result<Option<Value>, Error>> {
            #[inline]
            pub fn convert<'py>(self, py: Python<'py>) -> PyResult<*mut ffi::PyObject>
            where
                Value: IntoPyCallbackOutput<'py, *mut ffi::PyObject>,
                Error: Into<PyErr>,
            {
                match self.0 {
                    Ok(Some(value)) => value.convert(py),
                    Ok(None) => $exhausted,
                    Err(err) => Err(err.into()),
                }
            }
        }

        #[cfg(feature = "experimental-inspect")]
        impl<Value: PyReturnType, Error> $wrapper<Result<Option<Value>, Error>> {
            pub const OUTPUT_TYPE: PyStaticExpr = <Value as PyReturnType>::OUTPUT_TYPE;
        }
    };
}

iter_next_output!(
    IterNextOutput,
    IterNextConvertFallback,
    IterNextTypeFallback,
    exhausted: Ok(null_mut())
);

// Unlike `tp_iternext`, `am_anext` has no "returned null, no error set" convention: doing that
// makes CPython raise `SystemError: error return without exception set`, so exhaustion has to be
// signalled by raising `StopAsyncIteration` directly.
iter_next_output!(
    AsyncIterNextOutput,
    AsyncIterNextConvertFallback,
    AsyncIterNextTypeFallback,
    exhausted: Err(PyStopAsyncIteration::new_err(()))
);

/// Re-exported so that `#[new]` generated code can resolve the type tag for `tp_new_impl`
pub use crate::internal::pyclass_init::tp_new_resolver;
/// Re-exported so that `#[new]` introspection can resolve the type hint of `__new__`
#[cfg(feature = "experimental-inspect")]
pub use crate::internal::pyclass_init::{
    NewObject, NewObjectInResult, NewOutputFallback, NewReturned, new_output_type,
};

#[expect(
    private_bounds,
    reason = "`PyClassInit` is not a public trait, bound exist for diagnostics"
)]
/// # SAFETY
/// - `cls` must be the type object for `ClassT` (or a subclass)
pub unsafe fn tp_new_impl<'py, InitializerT, ClassT>(
    py: Python<'py>,
    initializer: InitializerT,
    cls: *mut ffi::PyTypeObject,
) -> PyResult<*mut ffi::PyObject>
where
    InitializerT: PyClassInit<'py, ClassT>,
{
    // SAFETY: caller has guaranteed `cls` is the correct object
    unsafe { initializer.init(Borrowed::from_ptr_unchecked(py, cls.cast()).cast_unchecked()) }
        .map(Bound::into_ptr)
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports, reason = "conditionally used")]
    use crate::platform::prelude::*;

    #[test]
    #[cfg(feature = "experimental-inspect")]
    fn iter_next_output_type() {
        use super::{AsyncIterNextOutput, AsyncIterNextTypeFallback as _};
        use super::{IterNextOutput, IterNextTypeFallback as _};
        use crate::PyResult;

        // `None` ends the iteration instead of being yielded, so it is not part of the type
        for hint in [
            IterNextOutput::<Option<usize>>::OUTPUT_TYPE,
            IterNextOutput::<PyResult<Option<usize>>>::OUTPUT_TYPE,
            AsyncIterNextOutput::<Option<usize>>::OUTPUT_TYPE,
            AsyncIterNextOutput::<PyResult<Option<usize>>>::OUTPUT_TYPE,
            // and a return type without that encoding is left as it is
            IterNextOutput::<PyResult<usize>>::OUTPUT_TYPE,
            AsyncIterNextOutput::<usize>::OUTPUT_TYPE,
        ] {
            assert_eq!(hint.to_string(), "builtins.int");
        }

        // only the outermost `Option` is the one meaning "iteration is over"
        assert_eq!(
            IterNextOutput::<Vec<Option<usize>>>::OUTPUT_TYPE.to_string(),
            "builtins.list[builtins.int | None]"
        );
    }

    #[test]
    #[cfg(feature = "experimental-inspect")]
    fn new_output_type() {
        use super::{NewObject, NewObjectInResult, NewOutputFallback as _, NewReturned};
        use crate::type_object::PyTypeInfo;
        use crate::{Bound, Py, PyClassInitializer, PyResult};

        #[crate::pyclass(crate = "crate", subclass)]
        struct Class;

        // the same expression as the one `#[pymethods]` generates for `__new__`
        macro_rules! hint {
            ($t:ty) => {
                super::new_output_type(
                    NewObject::<Class, $t>::VALUE || NewObjectInResult::<Class, $t>::VALUE,
                    NewReturned::<$t>::OUTPUT_TYPE,
                )
                .to_string()
            };
        }

        // The integration stubs cover direct Self, PyResult<Self>, a bare initializer,
        // and PyResult<Py<Self>>. Check the remaining return shapes here.
        let typing_self = if cfg!(Py_3_11) {
            "typing.Self"
        } else {
            "typing_extensions.Self"
        };
        assert_eq!(hint!(PyResult<PyClassInitializer<Class>>), typing_self);

        // any other value, such as an existing object, is returned as it is
        let class = <Class as PyTypeInfo>::TYPE_HINT.to_string();
        assert_eq!(hint!(Py<Class>), class);
        assert_eq!(hint!(Bound<'static, Class>), class);
        assert_eq!(hint!(PyResult<i32>), "builtins.int");
    }

    #[test]
    #[cfg(any(Py_3_10, not(Py_LIMITED_API)))]
    fn test_fastcall_function_with_keywords() {
        use super::PyMethodDef;
        use crate::impl_::pyfunction::PyFunctionDef;
        use crate::types::PyAnyMethods;
        use crate::{Python, ffi};

        Python::attach(|py| {
            let def =
                PyFunctionDef::from_method_def(PyMethodDef::fastcall_cfunction_with_keywords(
                    c"test",
                    accepts_no_arguments,
                    c"doc",
                ));
            // leak to make it 'static
            // deliberately done at runtime to have coverage of `PyFunctionDef::from_method_def`
            let def = Box::leak(Box::new(def));

            unsafe extern "C" fn accepts_no_arguments(
                _slf: *mut ffi::PyObject,
                _args: *const *mut ffi::PyObject,
                nargs: ffi::Py_ssize_t,
                kwargs: *mut ffi::PyObject,
            ) -> *mut ffi::PyObject {
                assert_eq!(nargs, 0);
                assert!(kwargs.is_null());
                unsafe { Python::assume_attached().None().into_ptr() }
            }

            let f = def.create_py_c_function(py, None).unwrap();

            f.call0().unwrap();
        });
    }
}
