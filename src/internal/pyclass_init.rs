// TODO https://github.com/PyO3/pyo3/issues/5487
#![allow(clippy::undocumented_unsafe_blocks)]

//! Contains initialization utilities for `#[pyclass]`.
use crate::exceptions::PyTypeError;
use crate::ffi_ptr_ext::FfiPtrExt;
use crate::impl_::pyclass::PyClassBaseType;
use crate::internal::get_slot::TP_NEW;
use crate::types::{PyTuple, PyType, PyTypeMethods};
use crate::{
    IntoPyObject, IntoPyObjectExt, PyClass, PyClassInitializer, PyErr, PyResult, Python, ffi,
};
use crate::{ffi::PyTypeObject, type_object::PyTypeInfo};
#[cfg(feature = "experimental-inspect")]
use crate::{
    impl_::introspection::{PyReturnType, typing_or_extensions_if_not_3_11},
    inspect::PyStaticExpr,
};
use core::marker::PhantomData;

/// Initializer for Python types.
///
/// This trait is used internally for distinguishing `#[pyclass]` and
/// Python native types.
pub(crate) trait PyObjectInit<T>: Sized {
    /// # Safety
    /// - `subtype` must be a valid pointer to a type object of T or a subclass.
    unsafe fn into_new_object(
        self,
        py: Python<'_>,
        subtype: *mut PyTypeObject,
    ) -> PyResult<*mut ffi::PyObject>;
}

/// Initializer for Python native types, like `PyDict`.
pub struct PyNativeTypeInitializer<T: PyTypeInfo>(pub PhantomData<T>);

impl<T: PyTypeInfo> PyObjectInit<T> for PyNativeTypeInitializer<T> {
    unsafe fn into_new_object(
        self,
        py: Python<'_>,
        subtype: *mut PyTypeObject,
    ) -> PyResult<*mut ffi::PyObject> {
        unsafe fn inner(
            py: Python<'_>,
            type_ptr: *mut PyTypeObject,
            subtype: *mut PyTypeObject,
        ) -> PyResult<*mut ffi::PyObject> {
            let tp_new = unsafe {
                type_ptr
                    .cast::<ffi::PyObject>()
                    .assume_borrowed_unchecked(py)
                    .cast_unchecked::<PyType>()
                    .get_slot(TP_NEW)
                    .ok_or_else(|| PyTypeError::new_err("base type without tp_new"))?
            };

            // TODO: make it possible to provide real arguments to the base tp_new
            let obj =
                unsafe { tp_new(subtype, PyTuple::empty(py).as_ptr(), core::ptr::null_mut()) };
            if obj.is_null() {
                Err(PyErr::fetch(py))
            } else {
                Ok(obj)
            }
        }
        unsafe { inner(py, T::type_object_raw(py), subtype) }
    }
}

pub struct TpNewValueTypeResolver<ClassT, ValueT>(TpNewTupleResolver<ClassT, ValueT>);
pub struct TpNewTupleResolver<ClassT, ValueT>(
    ResolveToArbitraryObject,
    PhantomData<(ClassT, ValueT)>,
);
pub struct ResolveToArbitraryObject(());

/// First step of machinery for resolving the type of `#[new]` return values, which is used to
/// implement specialization for the various cases.
///
/// Call `.resolve()` on the returned tag to get the final tag type.
///
/// This resolution step is necessary in order to encode the preference to go via `PyClassInitializer<T>`
/// for new instances of `ClassT`. Without this step, the fallback to `IntoPyObject` conflicts for
/// `ClassT` because that implementation ignores the `cls` parameter for `PyClassInit` (and would
/// therefore be incorrect when instantiating subclasses).
pub fn tp_new_resolver<ClassT, ValueT>(_: &ValueT) -> TpNewValueTypeResolver<ClassT, ValueT> {
    TpNewValueTypeResolver(TpNewTupleResolver(
        ResolveToArbitraryObject(()),
        PhantomData,
    ))
}

impl<ClassT, ValueT> core::ops::Deref for TpNewValueTypeResolver<ClassT, ValueT> {
    type Target = TpNewTupleResolver<ClassT, ValueT>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<ClassT, ValueT> core::ops::Deref for TpNewTupleResolver<ClassT, ValueT> {
    type Target = ResolveToArbitraryObject;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Second stage of machinery for resolving the type of `#[new]` return values. This
/// is the specialized implementation for the case where the return type should be
/// used to build a new class object (`T`, `PyClassInitializer<T>`, `(S, B)` tuples).
#[expect(private_bounds, reason = "internal trait implementation")]
impl<ClassT, ValueT> TpNewValueTypeResolver<ClassT, ValueT>
where
    ClassT: PyClass,
    ValueT: IntoPyClassInitializer<ClassT>,
{
    pub fn resolve(&self, value: ValueT) -> PyClassInitializer<ClassT> {
        value.into_pyclass_initializer()
    }
}

/// All other conversions fall back to IntoPyObject via the deref implementation
impl ResolveToArbitraryObject {
    pub fn resolve<ValueT>(&self, value: ValueT) -> ValueT {
        value
    }
}

/// Type hint of what `__new__` returns, following the same resolution as [`tp_new_resolver`]:
/// a value that initializes a new object (`ClassT`, `PyClassInitializer<ClassT>`, possibly in a
/// `Result`) becomes an instance of `cls`, which may be a Python subclass, hence `typing.Self`.
/// Any other value, for example an existing `Py<ClassT>`, is returned as it is, hence its own
/// type hint.
///
/// Generated code calls it as
/// `new_output_type(NewObject::<C, V>::VALUE || NewObjectInResult::<C, V>::VALUE, NewReturned::<V>::OUTPUT_TYPE)`
/// with [`NewOutputFallback`] in scope, so that each probe falls back to the trait's constant
/// where its inherent one does not apply.
#[cfg(feature = "experimental-inspect")]
pub const fn new_output_type(new_object: bool, returned: PyStaticExpr) -> PyStaticExpr {
    const TYPING_SELF: PyStaticExpr = PyStaticExpr::Attribute {
        value: &typing_or_extensions_if_not_3_11(),
        attr: "Self",
    };
    if new_object { TYPING_SELF } else { returned }
}

/// Whether `ValueT` initializes a new object of `ClassT`
#[cfg(feature = "experimental-inspect")]
pub struct NewObject<ClassT, ValueT>(PhantomData<(ClassT, ValueT)>);

/// Whether `ValueT` is a `Result` whose `Ok` value initializes a new object of `ClassT`
#[cfg(feature = "experimental-inspect")]
pub struct NewObjectInResult<ClassT, ValueT>(PhantomData<(ClassT, ValueT)>);

/// The type hint of `ValueT` returned as it is
#[cfg(feature = "experimental-inspect")]
pub struct NewReturned<ValueT>(PhantomData<ValueT>);

/// The constants of the probes above where their inherent ones do not apply
#[cfg(feature = "experimental-inspect")]
pub trait NewOutputFallback {
    /// The value does not initialize a new object
    const VALUE: bool = false;
    /// Evaluated always, but only used when `VALUE` is true for one of the other probes
    const OUTPUT_TYPE: PyStaticExpr = PyStaticExpr::Constant {
        value: crate::inspect::PyStaticConstant::Ellipsis,
    };
}

#[cfg(feature = "experimental-inspect")]
impl<ClassT, ValueT> NewOutputFallback for NewObject<ClassT, ValueT> {}

#[cfg(feature = "experimental-inspect")]
impl<ClassT, ValueT> NewOutputFallback for NewObjectInResult<ClassT, ValueT> {}

#[cfg(feature = "experimental-inspect")]
impl<ValueT> NewOutputFallback for NewReturned<ValueT> {}

#[cfg(feature = "experimental-inspect")]
#[expect(private_bounds, reason = "internal trait implementation")]
impl<ClassT, ValueT> NewObject<ClassT, ValueT>
where
    ClassT: PyClass,
    ValueT: IntoPyClassInitializer<ClassT>,
{
    /// The value initializes a new object
    pub const VALUE: bool = true;
}

#[cfg(feature = "experimental-inspect")]
#[expect(private_bounds, reason = "internal trait implementation")]
impl<ClassT, ValueT, ErrorT> NewObjectInResult<ClassT, Result<ValueT, ErrorT>>
where
    ClassT: PyClass,
    ValueT: IntoPyClassInitializer<ClassT>,
{
    /// The value initializes a new object
    pub const VALUE: bool = true;
}

#[cfg(feature = "experimental-inspect")]
impl<ValueT: PyReturnType> NewReturned<ValueT> {
    /// The type hint of the returned value
    pub const OUTPUT_TYPE: PyStaticExpr = ValueT::OUTPUT_TYPE;
}

#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as the return value for `#[new]` methods",
    note = "all types which implement `IntoPyObject` are suitable return values for `#[new]` methods",
    note = "`PyClassInitializer<T: PyClass>` may also be used and is necessary for `#[pyclass(extends = '...')]` types",
    label = "must be a type which implements `IntoPyObject`, a `PyClassInitializer<{Self}>`, or a `Result<T>` wrapping such types"
)]
pub(crate) trait PyClassInit<'py, T> {
    /// # Safety
    /// - `cls` must be the type object for `T` (or a subclass)
    unsafe fn init(
        self,
        cls: crate::Borrowed<'_, 'py, crate::types::PyType>,
    ) -> PyResult<crate::Bound<'py, crate::PyAny>>;
}

impl<'py, ClassT, T> PyClassInit<'py, ClassT> for T
where
    T: IntoPyObject<'py>,
{
    unsafe fn init(
        self,
        cls: crate::Borrowed<'_, 'py, crate::types::PyType>,
    ) -> PyResult<crate::Bound<'py, crate::PyAny>> {
        self.into_bound_py_any(cls.py())
    }
}

impl<'py, T> PyClassInit<'py, T> for PyClassInitializer<T>
where
    T: PyClass,
{
    unsafe fn init(
        self,
        cls: crate::Borrowed<'_, 'py, crate::types::PyType>,
    ) -> PyResult<crate::Bound<'py, crate::PyAny>> {
        // SAFETY: caller has guaranteed that `cls` is correct object
        unsafe { self.create_class_object_of_type(cls.py(), cls.as_type_ptr()) }
            .map(crate::Bound::into_any)
    }
}

/// Analogous to `Into<PyClassInitializer<T>>`, but just an internal equivalent
/// to avoid allowing user code to define custom return types from `#[new]`.
trait IntoPyClassInitializer<T: PyClass>: Sized {
    fn into_pyclass_initializer(self) -> PyClassInitializer<T>;
}

impl<T: PyClass> IntoPyClassInitializer<T> for PyClassInitializer<T> {
    fn into_pyclass_initializer(self) -> PyClassInitializer<T> {
        self
    }
}

impl<T> IntoPyClassInitializer<T> for T
where
    T: PyClass,
    T::BaseType: PyClassBaseType<Initializer = PyNativeTypeInitializer<T::BaseType>>,
{
    fn into_pyclass_initializer(self) -> PyClassInitializer<T> {
        self.into()
    }
}
