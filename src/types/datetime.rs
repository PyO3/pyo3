//! Safe Rust wrappers for types defined in the Python `datetime` library
//!
//! For more details about these types, see the [Python
//! documentation](https://docs.python.org/3/library/datetime.html)

#[cfg(not(Py_LIMITED_API))]
use crate::err::PyErr;
use crate::err::PyResult;
#[cfg(Py_LIMITED_API)]
use crate::exceptions::PyTypeError;
use crate::ffi;
#[cfg(all(Py_3_10, not(Py_LIMITED_API)))]
use crate::ffi::{Py_IsNone, PyDateTime_DATE_GET_TZINFO, PyDateTime_TIME_GET_TZINFO};
#[cfg(not(Py_LIMITED_API))]
use crate::ffi::{
    PyDateTime_CAPI, PyDateTime_DATE_GET_FOLD, PyDateTime_DATE_GET_HOUR,
    PyDateTime_DATE_GET_MICROSECOND, PyDateTime_DATE_GET_MINUTE, PyDateTime_DATE_GET_SECOND,
    PyDateTime_DELTA_GET_DAYS, PyDateTime_DELTA_GET_MICROSECONDS, PyDateTime_DELTA_GET_SECONDS,
    PyDateTime_GET_DAY, PyDateTime_GET_MONTH, PyDateTime_GET_YEAR, PyDateTime_IMPORT,
    PyDateTime_TIME_GET_FOLD, PyDateTime_TIME_GET_HOUR, PyDateTime_TIME_GET_MICROSECOND,
    PyDateTime_TIME_GET_MINUTE, PyDateTime_TIME_GET_SECOND,
};
use crate::ffi_ptr_ext::FfiPtrExt;
#[cfg(Py_LIMITED_API)]
use crate::internal::get_slot::TP_DESCR_GET;
#[cfg(Py_LIMITED_API)]
use crate::type_object::PyTypeInfo;
#[cfg(Py_LIMITED_API)]
use crate::types::IntoPyDict;
#[cfg(Py_LIMITED_API)]
use crate::types::typeobject::PyTypeMethods;
use crate::types::{PyString, PyType, any::PyAnyMethods};
use crate::{Borrowed, Bound, IntoPyObject, PyAny, Python};
#[cfg(not(Py_LIMITED_API))]
use crate::{BoundObject, py_result_ext::PyResultExt, types::PyNone, types::PyTuple};
use crate::{Py, sync::PyOnceLock};
#[cfg(not(Py_LIMITED_API))]
use core::ffi::c_int;

#[cfg(not(Py_LIMITED_API))]
#[inline]
fn ensure_datetime_api(py: Python<'_>) -> PyResult<&'static PyDateTime_CAPI> {
    // SAFETY: the thread is attached and the global is stable once initialized
    match unsafe { PyDateTime_IMPORT().as_ref() } {
        Some(api) => Ok(api),
        None => {
            #[allow(clippy::incompatible_msrv, reason = "gated by `cfg`")]
            #[cfg(cold_path)]
            core::hint::cold_path();
            Err(PyErr::fetch(py))
        }
    }
}

#[cfg(not(Py_LIMITED_API))]
#[inline]
fn expect_datetime_api(py: Python<'_>) -> &'static PyDateTime_CAPI {
    /// Cold path for the error case keeps the `PyErr::fetch` inside it so that
    /// the hot path doesn't see the `PyErr::fetch` call at all.
    #[cold]
    fn failed_to_import_datetime_api(py: Python<'_>) -> ! {
        PyErr::fetch(py).write_unraisable(py, None);
        panic!("Failed to import the datetime C API");
    }

    // SAFETY: the thread is attached and the global is stable once initialized
    match unsafe { PyDateTime_IMPORT().as_ref() } {
        Some(api) => api,
        None => failed_to_import_datetime_api(py),
    }
}

/// Type check context doesn't currently support exceptions (it might want to consider
/// supporting such one day)
#[cfg(not(Py_LIMITED_API))]
#[inline]
fn ensure_datetime_api_for_type_check(py: Python<'_>) -> Option<&'static PyDateTime_CAPI> {
    /// Cold path for the error case keeps the `PyErr::fetch` inside it so that
    /// the hot path doesn't see the `PyErr::fetch` call at all.
    #[cold]
    fn failed_to_import_datetime_api(py: Python<'_>) {
        PyErr::fetch(py).write_unraisable(py, None);
    }

    // SAFETY: the thread is attached and the global is stable once initialized
    let api = unsafe { PyDateTime_IMPORT().as_ref() };

    if api.is_none() {
        failed_to_import_datetime_api(py);
    }

    api
}

/// A field descriptor (e.g. `datetime.date.year`) of a datetime type, with that type and the
/// `tp_descr_get` slot of the descriptor's type.
#[cfg(Py_LIMITED_API)]
struct LimitedApiFieldDescriptor {
    descriptor: Py<PyAny>,
    owner: Py<PyType>,
    descr_get: ffi::descrgetfunc,
}

#[cfg(Py_LIMITED_API)]
impl LimitedApiFieldDescriptor {
    fn new(owner: Bound<'_, PyType>, attr: &str) -> PyResult<Self> {
        let descriptor = owner.getattr(attr)?;
        let descr_get = descriptor
            .get_type()
            .get_slot(TP_DESCR_GET)
            .ok_or_else(|| PyTypeError::new_err(format!("`{attr}` is not a descriptor")))?;
        Ok(Self {
            descriptor: descriptor.unbind(),
            owner: owner.unbind(),
            descr_get,
        })
    }

    /// Reads the field from `obj`, calling the `tp_descr_get` slot directly (avoids the
    /// argument tuple and method-wrapper call of `descriptor.__get__(obj, owner)`).
    #[inline]
    fn get<'py>(&self, obj: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        // SAFETY: `descr_get` is the `tp_descr_get` slot of the descriptor's type, all arguments
        // are live objects, and it returns a new reference (or NULL with an exception set).
        unsafe {
            (self.descr_get)(self.descriptor.as_ptr(), obj.as_ptr(), self.owner.as_ptr())
                .assume_owned_or_err(obj.py())
        }
    }
}

#[cfg(Py_LIMITED_API)]
macro_rules! limited_api_descriptor_get {
    ($self:expr, $owner:ty, $attr:literal, $output:ty) => {{
        let py = $self.py();
        static DESCRIPTOR: PyOnceLock<LimitedApiFieldDescriptor> = PyOnceLock::new();
        DESCRIPTOR
            .get_or_try_init(py, || {
                LimitedApiFieldDescriptor::new(<$owner>::type_object(py), $attr)
            })
            .and_then(|descriptor| descriptor.get($self.as_any()))
            .and_then(|value| value.extract::<$output>())
            .unwrap_or_default()
    }};
}

// Reimplementations of the C API type checks that ensure the datetime C API
// is initialized

#[cfg(not(Py_LIMITED_API))]
macro_rules! type_check_with_autoinit {
    ($($name:ident => $api_type:ident),* $(,)?)=> {
        $(
            #[inline]
            #[allow(non_snake_case)]
            /// # Safety
            ///
            /// The thread must be attached and the argument must point to a valid Python object.
            unsafe fn $name(obj: *mut ffi::PyObject) -> c_int {
                // SAFETY: the caller guarantees that the thread is attached.
                let py = unsafe { Python::assume_attached() };
                let Some(api) = ensure_datetime_api_for_type_check(py) else {
                    // The datetime API is not available, type check can only fail
                    return 0;
                };
                // SAFETY: the argument is valid and the API is initialized.
                unsafe { ffi::PyObject_TypeCheck(obj, api.$api_type) as c_int }
            }
        )*
    };
}

#[cfg(not(Py_LIMITED_API))]
type_check_with_autoinit! {
    PyDate_Check => DateType,
    PyDateTime_Check => DateTimeType,
    PyTime_Check => TimeType,
    PyDelta_Check => DeltaType,
    PyTZInfo_Check => TZInfoType,
}

// Access traits

/// Trait for accessing the date components of a struct containing a date.
pub trait PyDateAccess {
    /// Returns the year, as a positive int.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_GET_YEAR>
    fn get_year(&self) -> i32;
    /// Returns the month, as an int from 1 through 12.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_GET_MONTH>
    fn get_month(&self) -> u8;
    /// Returns the day, as an int from 1 through 31.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_GET_DAY>
    fn get_day(&self) -> u8;
}

/// Trait for accessing the components of a struct containing a timedelta.
///
/// Note: These access the individual components of a (day, second,
/// microsecond) representation of the delta, they are *not* intended as
/// aliases for calculating the total duration in each of these units.
pub trait PyDeltaAccess {
    /// Returns the number of days, as an int from -999999999 to 999999999.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DELTA_GET_DAYS>
    fn get_days(&self) -> i32;
    /// Returns the number of seconds, as an int from 0 through 86399.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DELTA_GET_SECONDS>
    fn get_seconds(&self) -> i32;
    /// Returns the number of microseconds, as an int from 0 through 999999.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DELTA_GET_MICROSECONDS>
    fn get_microseconds(&self) -> i32;
}

/// Trait for accessing the time components of a struct containing a time.
pub trait PyTimeAccess {
    /// Returns the hour, as an int from 0 through 23.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DATE_GET_HOUR>
    fn get_hour(&self) -> u8;
    /// Returns the minute, as an int from 0 through 59.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DATE_GET_MINUTE>
    fn get_minute(&self) -> u8;
    /// Returns the second, as an int from 0 through 59.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DATE_GET_SECOND>
    fn get_second(&self) -> u8;
    /// Returns the microsecond, as an int from 0 through 999999.
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DATE_GET_MICROSECOND>
    fn get_microsecond(&self) -> u32;
    /// Returns whether this date is the later of two moments with the
    /// same representation, during a repeated interval.
    ///
    /// This typically occurs at the end of daylight savings time. Only valid if the
    /// represented time is ambiguous.
    /// See [PEP 495](https://www.python.org/dev/peps/pep-0495/) for more detail.
    fn get_fold(&self) -> bool;
}

/// Trait for accessing the components of a struct containing a tzinfo.
pub trait PyTzInfoAccess<'py> {
    /// Returns the tzinfo (which may be None).
    ///
    /// Implementations should conform to the upstream documentation:
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_DATE_GET_TZINFO>
    /// <https://docs.python.org/3/c-api/datetime.html#c.PyDateTime_TIME_GET_TZINFO>
    fn get_tzinfo(&self) -> Option<Bound<'py, PyTzInfo>>;
}

/// Bindings around `datetime.date`.
///
/// Values of this type are accessed via PyO3's smart pointers, e.g. as
/// [`Py<PyDate>`][crate::Py] or [`Bound<'py, PyDate>`][Bound].
#[repr(transparent)]
pub struct PyDate(PyAny);

#[cfg(not(Py_LIMITED_API))]
pyobject_native_type!(
    PyDate,
    crate::ffi::PyDateTime_Date,
    |py| expect_datetime_api(py).DateType,
    "datetime",
    "date",
    #module=Some("datetime"),
    #checkfunction=PyDate_Check
);
pyobject_subclassable_native_type!(PyDate, crate::ffi::PyDateTime_Date);

#[cfg(Py_LIMITED_API)]
pyobject_native_type_core!(
    PyDate,
    |py| {
        static TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
        TYPE.import(py, "datetime", "date").unwrap().as_type_ptr()
    },
    "datetime",
    "date",
    #module=Some("datetime")
);

impl PyDate {
    /// Creates a new `datetime.date`.
    pub fn new(py: Python<'_>, year: i32, month: u8, day: u8) -> PyResult<Bound<'_, PyDate>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            unsafe {
                (api.Date_FromDate)(year, c_int::from(month), c_int::from(day), api.DateType)
                    .assume_owned_or_err(py)
                    .cast_into_unchecked()
            }
        }
        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call((year, month, day), None)?
            .cast_into()?)
    }

    /// Construct a `datetime.date` from a POSIX timestamp
    ///
    /// This is equivalent to `datetime.date.fromtimestamp`
    pub fn from_timestamp(py: Python<'_>, timestamp: f64) -> PyResult<Bound<'_, PyDate>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let time_tuple = PyTuple::new(py, [timestamp])?;

            // safety ensure that the API is loaded
            let api = ensure_datetime_api(py)?;

            unsafe {
                (api.Date_FromTimestamp)(api.DateType.cast(), time_tuple.as_ptr())
                    .assume_owned_or_err(py)
                    .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call_method1("fromtimestamp", (timestamp,))?
            .cast_into()?)
    }
}

impl PyDateAccess for Bound<'_, PyDate> {
    fn get_year(&self) -> i32 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDate, "year", i32)
            }
            _ => {
                unsafe { PyDateTime_GET_YEAR(self.as_ptr()) }
            }
        }
    }

    fn get_month(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDate, "month", u8)
            }
            _ => {
                unsafe { PyDateTime_GET_MONTH(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_day(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDate, "day", u8)
            }
            _ => {
                unsafe { PyDateTime_GET_DAY(self.as_ptr()) as u8 }
            }
        }
    }
}

/// Bindings for `datetime.datetime`.
///
/// Values of this type are accessed via PyO3's smart pointers, e.g. as
/// [`Py<PyDateTime>`][crate::Py] or [`Bound<'py, PyDateTime>`][Bound].
#[repr(transparent)]
pub struct PyDateTime(PyAny);

#[cfg(not(Py_LIMITED_API))]
pyobject_native_type!(
    PyDateTime,
    crate::ffi::PyDateTime_DateTime,
    |py| expect_datetime_api(py).DateTimeType,
    "datetime",
    "datetime",
    #module=Some("datetime"),
    #checkfunction=PyDateTime_Check
);
pyobject_subclassable_native_type!(PyDateTime, crate::ffi::PyDateTime_DateTime);

#[cfg(Py_LIMITED_API)]
pyobject_native_type_core!(
    PyDateTime,
    |py| {
        static TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
        TYPE.import(py, "datetime", "datetime")
            .unwrap()
            .as_type_ptr()
    },
    "datetime",
    "datetime",
    #module=Some("datetime")
);

impl PyDateTime {
    /// Creates a new `datetime.datetime` object.
    #[allow(clippy::too_many_arguments)]
    pub fn new<'py>(
        py: Python<'py>,
        year: i32,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        microsecond: u32,
        tzinfo: Option<&Bound<'py, PyTzInfo>>,
    ) -> PyResult<Bound<'py, PyDateTime>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            let tzinfo = tzinfo.map_or_else(|| PyNone::get(py).as_ptr(), Bound::as_ptr);
            unsafe {
                (api.DateTime_FromDateAndTime)(
                    year,
                    c_int::from(month),
                    c_int::from(day),
                    c_int::from(hour),
                    c_int::from(minute),
                    c_int::from(second),
                    microsecond as c_int,
                    tzinfo,
                    api.DateTimeType,
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call(
                (year, month, day, hour, minute, second, microsecond, tzinfo),
                None,
            )?
            .cast_into()?)
    }

    /// Alternate constructor that takes a `fold` parameter. A `true` value for this parameter
    /// signifies this this datetime is the later of two moments with the same representation,
    /// during a repeated interval.
    ///
    /// This typically occurs at the end of daylight savings time. Only valid if the
    /// represented time is ambiguous.
    /// See [PEP 495](https://www.python.org/dev/peps/pep-0495/) for more detail.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_fold<'py>(
        py: Python<'py>,
        year: i32,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        microsecond: u32,
        tzinfo: Option<&Bound<'py, PyTzInfo>>,
        fold: bool,
    ) -> PyResult<Bound<'py, PyDateTime>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            let tzinfo = tzinfo.map_or_else(|| PyNone::get(py).as_ptr(), Bound::as_ptr);
            unsafe {
                (api.DateTime_FromDateAndTimeAndFold)(
                    year,
                    c_int::from(month),
                    c_int::from(day),
                    c_int::from(hour),
                    c_int::from(minute),
                    c_int::from(second),
                    microsecond as c_int,
                    tzinfo,
                    c_int::from(fold),
                    api.DateTimeType,
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call(
                (year, month, day, hour, minute, second, microsecond, tzinfo),
                Some(&[("fold", fold)].into_py_dict(py)?),
            )?
            .cast_into()?)
    }

    /// Construct a `datetime` object from a POSIX timestamp
    ///
    /// This is equivalent to `datetime.datetime.fromtimestamp`
    pub fn from_timestamp<'py>(
        py: Python<'py>,
        timestamp: f64,
        tzinfo: Option<&Bound<'py, PyTzInfo>>,
    ) -> PyResult<Bound<'py, PyDateTime>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let args = (timestamp, tzinfo).into_pyobject(py)?;

            // safety ensure API is loaded
            let api = ensure_datetime_api(py)?;

            unsafe {
                (api.DateTime_FromTimestamp)(
                    api.DateTimeType.cast(),
                    args.as_ptr(),
                    core::ptr::null_mut(),
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call_method1("fromtimestamp", (timestamp, tzinfo))?
            .cast_into()?)
    }
}

impl PyDateAccess for Bound<'_, PyDateTime> {
    fn get_year(&self) -> i32 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "year", i32)
            }
            _ => {
                unsafe { PyDateTime_GET_YEAR(self.as_ptr()) }
            }
        }
    }

    fn get_month(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "month", u8)
            }
            _ => {
                unsafe { PyDateTime_GET_MONTH(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_day(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "day", u8)
            }
            _ => {
                unsafe { PyDateTime_GET_DAY(self.as_ptr()) as u8 }
            }
        }
    }
}

impl PyTimeAccess for Bound<'_, PyDateTime> {
    fn get_hour(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "hour", u8)
            }
            _ => {
                unsafe { PyDateTime_DATE_GET_HOUR(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_minute(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "minute", u8)
            }
            _ => {
                unsafe { PyDateTime_DATE_GET_MINUTE(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_second(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "second", u8)
            }
            _ => {
                unsafe { PyDateTime_DATE_GET_SECOND(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_microsecond(&self) -> u32 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "microsecond", u32)
            }
            _ => {
                unsafe { PyDateTime_DATE_GET_MICROSECOND(self.as_ptr()) as u32 }
            }
        }
    }

    fn get_fold(&self) -> bool {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyDateTime, "fold", usize) > 0
            }
            _ => {
                unsafe { PyDateTime_DATE_GET_FOLD(self.as_ptr()) != 0 }
            }
        }
    }
}

impl<'py> PyTzInfoAccess<'py> for Bound<'py, PyDateTime> {
    fn get_tzinfo(&self) -> Option<Bound<'py, PyTzInfo>> {
        #[cfg(all(not(Py_3_10), not(Py_LIMITED_API)))]
        unsafe {
            let ptr = self.as_ptr() as *mut ffi::PyDateTime_DateTime;
            if (*ptr).hastzinfo != 0 {
                Some(
                    (*ptr)
                        .tzinfo
                        .assume_borrowed(self.py())
                        .to_owned()
                        .cast_into_unchecked(),
                )
            } else {
                None
            }
        }

        #[cfg(all(Py_3_10, not(Py_LIMITED_API)))]
        unsafe {
            let res = PyDateTime_DATE_GET_TZINFO(self.as_ptr());
            if Py_IsNone(res) == 1 {
                None
            } else {
                Some(
                    res.assume_borrowed(self.py())
                        .to_owned()
                        .cast_into_unchecked(),
                )
            }
        }

        #[cfg(Py_LIMITED_API)]
        unsafe {
            let tzinfo = self.getattr(intern!(self.py(), "tzinfo")).ok()?;
            if tzinfo.is_none() {
                None
            } else {
                Some(tzinfo.cast_into_unchecked())
            }
        }
    }
}

/// Bindings for `datetime.time`.
///
/// Values of this type are accessed via PyO3's smart pointers, e.g. as
/// [`Py<PyTime>`][crate::Py] or [`Bound<'py, PyTime>`][Bound].
#[repr(transparent)]
pub struct PyTime(PyAny);

#[cfg(not(Py_LIMITED_API))]
pyobject_native_type!(
    PyTime,
    crate::ffi::PyDateTime_Time,
    |py| expect_datetime_api(py).TimeType,
    "datetime",
    "time",
    #module=Some("datetime"),
    #checkfunction=PyTime_Check
);
pyobject_subclassable_native_type!(PyTime, crate::ffi::PyDateTime_Time);

#[cfg(Py_LIMITED_API)]
pyobject_native_type_core!(
    PyTime,
    |py| {
        static TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
        TYPE.import(py, "datetime", "time").unwrap().as_type_ptr()
    },
    "datetime",
    "time",
    #module=Some("datetime")
);

impl PyTime {
    /// Creates a new `datetime.time` object.
    pub fn new<'py>(
        py: Python<'py>,
        hour: u8,
        minute: u8,
        second: u8,
        microsecond: u32,
        tzinfo: Option<&Bound<'py, PyTzInfo>>,
    ) -> PyResult<Bound<'py, PyTime>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            let tzinfo = tzinfo.map_or_else(|| PyNone::get(py).as_ptr(), Bound::as_ptr);
            unsafe {
                (api.Time_FromTime)(
                    c_int::from(hour),
                    c_int::from(minute),
                    c_int::from(second),
                    microsecond as c_int,
                    tzinfo,
                    api.TimeType,
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call((hour, minute, second, microsecond, tzinfo), None)?
            .cast_into()?)
    }

    /// Alternate constructor that takes a `fold` argument. See [`PyDateTime::new_with_fold`].
    pub fn new_with_fold<'py>(
        py: Python<'py>,
        hour: u8,
        minute: u8,
        second: u8,
        microsecond: u32,
        tzinfo: Option<&Bound<'py, PyTzInfo>>,
        fold: bool,
    ) -> PyResult<Bound<'py, PyTime>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            let tzinfo = tzinfo.map_or_else(|| PyNone::get(py).as_ptr(), Bound::as_ptr);
            unsafe {
                (api.Time_FromTimeAndFold)(
                    c_int::from(hour),
                    c_int::from(minute),
                    c_int::from(second),
                    microsecond as c_int,
                    tzinfo,
                    fold as c_int,
                    api.TimeType,
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call(
                (hour, minute, second, microsecond, tzinfo),
                Some(&[("fold", fold)].into_py_dict(py)?),
            )?
            .cast_into()?)
    }
}

impl PyTimeAccess for Bound<'_, PyTime> {
    fn get_hour(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyTime, "hour", u8)
            }
            _ => {
                unsafe { PyDateTime_TIME_GET_HOUR(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_minute(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyTime, "minute", u8)
            }
            _ => {
                unsafe { PyDateTime_TIME_GET_MINUTE(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_second(&self) -> u8 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyTime, "second", u8)
            }
            _ => {
                unsafe { PyDateTime_TIME_GET_SECOND(self.as_ptr()) as u8 }
            }
        }
    }

    fn get_microsecond(&self) -> u32 {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyTime, "microsecond", u32)
            }
            _ => {
                unsafe { PyDateTime_TIME_GET_MICROSECOND(self.as_ptr()) as u32 }
            }
        }
    }

    fn get_fold(&self) -> bool {
        cfg_select! {
            Py_LIMITED_API => {
                limited_api_descriptor_get!(self, PyTime, "fold", usize) > 0
            }
            _ => {
                unsafe { PyDateTime_TIME_GET_FOLD(self.as_ptr()) != 0 }
            }
        }
    }
}

impl<'py> PyTzInfoAccess<'py> for Bound<'py, PyTime> {
    fn get_tzinfo(&self) -> Option<Bound<'py, PyTzInfo>> {
        #[cfg(all(not(Py_3_10), not(Py_LIMITED_API)))]
        unsafe {
            let ptr = self.as_ptr() as *mut ffi::PyDateTime_Time;
            if (*ptr).hastzinfo != 0 {
                Some(
                    (*ptr)
                        .tzinfo
                        .assume_borrowed(self.py())
                        .to_owned()
                        .cast_into_unchecked(),
                )
            } else {
                None
            }
        }

        #[cfg(all(Py_3_10, not(Py_LIMITED_API)))]
        unsafe {
            let res = PyDateTime_TIME_GET_TZINFO(self.as_ptr());
            if Py_IsNone(res) == 1 {
                None
            } else {
                Some(
                    res.assume_borrowed(self.py())
                        .to_owned()
                        .cast_into_unchecked(),
                )
            }
        }

        #[cfg(Py_LIMITED_API)]
        unsafe {
            let tzinfo = self.getattr(intern!(self.py(), "tzinfo")).ok()?;
            if tzinfo.is_none() {
                None
            } else {
                Some(tzinfo.cast_into_unchecked())
            }
        }
    }
}

/// Bindings for `datetime.tzinfo`.
///
/// Values of this type are accessed via PyO3's smart pointers, e.g. as
/// [`Py<PyTzInfo>`][crate::Py] or [`Bound<'py, PyTzInfo>`][Bound].
///
/// This is an abstract base class, the primary implementations are
/// [`datetime.timezone`](https://docs.python.org/3/library/datetime.html#timezone-objects)
/// and the [`zoneinfo` module](https://docs.python.org/3/library/zoneinfo.html).
///
/// The constructors [`PyTzInfo::utc`], [`PyTzInfo::fixed_offset`] and [`PyTzInfo::timezone`]
/// create these concrete subclasses.
#[repr(transparent)]
pub struct PyTzInfo(PyAny);

#[cfg(not(Py_LIMITED_API))]
pyobject_native_type!(
    PyTzInfo,
    crate::ffi::PyObject,
    |py| expect_datetime_api(py).TZInfoType,
    "datetime",
    "tzinfo",
    #module=Some("datetime"),
    #checkfunction=PyTZInfo_Check
);
pyobject_subclassable_native_type!(PyTzInfo, crate::ffi::PyObject);

#[cfg(Py_LIMITED_API)]
pyobject_native_type_core!(
    PyTzInfo,
    |py| {
        static TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
        TYPE.import(py, "datetime", "tzinfo").unwrap().as_type_ptr()
    },
    "datetime",
    "tzinfo",
    #module=Some("datetime")
);

impl PyTzInfo {
    /// Equivalent to `datetime.timezone.utc`
    pub fn utc(py: Python<'_>) -> PyResult<Borrowed<'static, '_, PyTzInfo>> {
        #[cfg(not(Py_LIMITED_API))]
        unsafe {
            Ok(ensure_datetime_api(py)?
                .TimeZone_UTC
                .assume_borrowed(py)
                .cast_unchecked())
        }

        #[cfg(Py_LIMITED_API)]
        {
            static UTC: PyOnceLock<Py<PyTzInfo>> = PyOnceLock::new();
            UTC.get_or_try_init(py, || {
                Ok(py
                    .import("datetime")?
                    .getattr("timezone")?
                    .getattr("utc")?
                    .cast_into()?
                    .unbind())
            })
            .map(|utc| utc.bind_borrowed(py))
        }
    }

    /// Equivalent to `zoneinfo.ZoneInfo` constructor
    pub fn timezone<'py, T>(py: Python<'py>, iana_name: T) -> PyResult<Bound<'py, PyTzInfo>>
    where
        T: IntoPyObject<'py, Target = PyString>,
    {
        static ZONE_INFO: PyOnceLock<Py<PyType>> = PyOnceLock::new();

        ZONE_INFO
            .import(py, "zoneinfo", "ZoneInfo")?
            .call1((iana_name,))?
            .cast_into()
            .map_err(Into::into)
    }

    /// Equivalent to `datetime.timezone` constructor
    pub fn fixed_offset<'py, T>(py: Python<'py>, offset: T) -> PyResult<Bound<'py, PyTzInfo>>
    where
        T: IntoPyObject<'py, Target = PyDelta>,
    {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            let delta = offset.into_pyobject(py).map_err(Into::into)?;
            unsafe {
                (api.TimeZone_FromTimeZone)(delta.as_ptr(), core::ptr::null_mut())
                    .assume_owned_or_err(py)
                    .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        {
            static TIMEZONE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
            Ok(TIMEZONE
                .import(py, "datetime", "timezone")?
                .call1((offset,))?
                .cast_into()?)
        }
    }
}

/// Bindings for `datetime.timedelta`.
///
/// Values of this type are accessed via PyO3's smart pointers, e.g. as
/// [`Py<PyDelta>`][crate::Py] or [`Bound<'py, PyDelta>`][Bound].
#[repr(transparent)]
pub struct PyDelta(PyAny);

#[cfg(not(Py_LIMITED_API))]
pyobject_native_type!(
    PyDelta,
    crate::ffi::PyDateTime_Delta,
    |py| expect_datetime_api(py).DeltaType,
    "datetime",
    "timedelta",
    #module=Some("datetime"),
    #checkfunction=PyDelta_Check
);
pyobject_subclassable_native_type!(PyDelta, crate::ffi::PyDateTime_Delta);

#[cfg(Py_LIMITED_API)]
pyobject_native_type_core!(
    PyDelta,
    |py| {
        static TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
        TYPE.import(py, "datetime", "timedelta")
            .unwrap()
            .as_type_ptr()
    },
    "datetime",
    "timedelta",
    #module=Some("datetime")
);

impl PyDelta {
    /// Creates a new `timedelta`.
    pub fn new(
        py: Python<'_>,
        days: i32,
        seconds: i32,
        microseconds: i32,
        normalize: bool,
    ) -> PyResult<Bound<'_, PyDelta>> {
        #[cfg(not(Py_LIMITED_API))]
        {
            let api = ensure_datetime_api(py)?;
            unsafe {
                (api.Delta_FromDelta)(
                    days as c_int,
                    seconds as c_int,
                    microseconds as c_int,
                    normalize as c_int,
                    api.DeltaType,
                )
                .assume_owned_or_err(py)
                .cast_into_unchecked()
            }
        }

        #[cfg(Py_LIMITED_API)]
        let _ = normalize;
        #[cfg(Py_LIMITED_API)]
        Ok(Self::type_object(py)
            .call1((days, seconds, microseconds))?
            .cast_into()?)
    }
}

impl PyDeltaAccess for Bound<'_, PyDelta> {
    fn get_days(&self) -> i32 {
        cfg_select! {
            Py_LIMITED_API =>  {
                limited_api_descriptor_get!(self, PyDelta, "days", i32)
            },
            _ => {
                unsafe { PyDateTime_DELTA_GET_DAYS(self.as_ptr()) }
            }
        }
    }

    fn get_seconds(&self) -> i32 {
        cfg_select! {
            Py_LIMITED_API =>  {
                limited_api_descriptor_get!(self, PyDelta, "seconds", i32)
            },
            _ => {
                unsafe { PyDateTime_DELTA_GET_SECONDS(self.as_ptr()) }
            }
        }
    }

    fn get_microseconds(&self) -> i32 {
        cfg_select! {
            Py_LIMITED_API =>  {
                limited_api_descriptor_get!(self, PyDelta, "microseconds", i32)
            },
            _ => {
                unsafe { PyDateTime_DELTA_GET_MICROSECONDS(self.as_ptr()) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "macros")]
    use crate::py_run;
    use crate::types::{IntoPyDict, PyDate, PyDateTime, PyTime, PyTzInfo};

    use alloc::ffi::CString;
    use core::iter;

    use assert_approx_eq::assert_approx_eq;

    #[test]
    #[cfg(feature = "macros")]
    #[cfg_attr(target_arch = "wasm32", ignore)] // DateTime import fails on wasm for mysterious reasons
    fn test_datetime_fromtimestamp() {
        Python::attach(|py| {
            let dt = PyDateTime::from_timestamp(py, 100.0, None).unwrap();
            py_run!(
                py,
                dt,
                "import datetime; assert dt == datetime.datetime.fromtimestamp(100)"
            );

            let utc = PyTzInfo::utc(py).unwrap();
            let dt = PyDateTime::from_timestamp(py, 100.0, Some(&utc)).unwrap();
            py_run!(
                py,
                dt,
                "import datetime; assert dt == datetime.datetime.fromtimestamp(100, datetime.timezone.utc)"
            );
        })
    }

    #[test]
    #[cfg(feature = "macros")]
    #[cfg_attr(target_arch = "wasm32", ignore)] // DateTime import fails on wasm for mysterious reasons
    fn test_date_fromtimestamp() {
        Python::attach(|py| {
            let dt = PyDate::from_timestamp(py, 100.).unwrap();
            py_run!(
                py,
                dt,
                "import datetime; assert dt == datetime.date.fromtimestamp(100)"
            );
        })
    }

    #[test]
    #[cfg_attr(target_arch = "wasm32", ignore)] // DateTime import fails on wasm for mysterious reasons
    fn test_new_with_fold() {
        Python::attach(|py| {
            let a = PyDateTime::new_with_fold(py, 2021, 1, 23, 20, 32, 40, 341516, None, false);
            let b = PyDateTime::new_with_fold(py, 2021, 1, 23, 20, 32, 40, 341516, None, true);

            assert!(!a.unwrap().get_fold());
            assert!(b.unwrap().get_fold());
        });
    }

    #[test]
    #[cfg_attr(target_arch = "wasm32", ignore)] // DateTime import fails on wasm for mysterious reasons
    fn test_get_tzinfo() {
        crate::Python::attach(|py| {
            let utc = PyTzInfo::utc(py).unwrap();

            let dt = PyDateTime::new(py, 2018, 1, 1, 0, 0, 0, 0, Some(&utc)).unwrap();

            assert!(dt.get_tzinfo().unwrap().eq(utc).unwrap());

            let dt = PyDateTime::new(py, 2018, 1, 1, 0, 0, 0, 0, None).unwrap();

            assert!(dt.get_tzinfo().is_none());

            let t = PyTime::new(py, 0, 0, 0, 0, Some(&utc)).unwrap();

            assert!(t.get_tzinfo().unwrap().eq(utc).unwrap());

            let t = PyTime::new(py, 0, 0, 0, 0, None).unwrap();

            assert!(t.get_tzinfo().is_none());
        });
    }

    #[test]
    #[cfg(all(feature = "macros", feature = "chrono"))]
    #[cfg_attr(target_arch = "wasm32", ignore)] // DateTime import fails on wasm for mysterious reasons
    fn test_timezone_from_offset() {
        use crate::types::PyNone;

        Python::attach(|py| {
            assert!(
                PyTzInfo::fixed_offset(py, PyDelta::new(py, 0, -3600, 0, true).unwrap())
                    .unwrap()
                    .call_method1("utcoffset", (PyNone::get(py),))
                    .unwrap()
                    .cast_into::<PyDelta>()
                    .unwrap()
                    .eq(PyDelta::new(py, 0, -3600, 0, true).unwrap())
                    .unwrap()
            );

            assert!(
                PyTzInfo::fixed_offset(py, PyDelta::new(py, 0, 3600, 0, true).unwrap())
                    .unwrap()
                    .call_method1("utcoffset", (PyNone::get(py),))
                    .unwrap()
                    .cast_into::<PyDelta>()
                    .unwrap()
                    .eq(PyDelta::new(py, 0, 3600, 0, true).unwrap())
                    .unwrap()
            );

            PyTzInfo::fixed_offset(py, PyDelta::new(py, 1, 0, 0, true).unwrap()).unwrap_err();
        })
    }

    fn _get_subclasses<'py>(
        py: Python<'py>,
        py_type: &str,
        args: &str,
    ) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        // Import the class from Python and create some subclasses
        let datetime = py.import("datetime")?;

        let locals = [(py_type, datetime.getattr(py_type)?)]
            .into_py_dict(py)
            .unwrap();

        let make_subclass_py = CString::new(format!("class Subklass({py_type}):\n    pass"))?;

        let make_sub_subclass_py = c"class SubSubklass(Subklass):\n    pass";

        py.run(&make_subclass_py, None, Some(&locals))?;
        py.run(make_sub_subclass_py, None, Some(&locals))?;

        // Construct an instance of the base class
        let obj = py.eval(
            &CString::new(format!("{py_type}({args})"))?,
            None,
            Some(&locals),
        )?;

        // Construct an instance of the subclass
        let sub_obj = py.eval(
            &CString::new(format!("Subklass({args})"))?,
            None,
            Some(&locals),
        )?;

        // Construct an instance of the sub-subclass
        let sub_sub_obj = py.eval(
            &CString::new(format!("SubSubklass({args})"))?,
            None,
            Some(&locals),
        )?;

        Ok((obj, sub_obj, sub_sub_obj))
    }

    #[cfg(not(Py_LIMITED_API))]
    macro_rules! assert_check_exact {
        ($check_func:ident, $check_func_exact:ident, $obj: expr) => {
            unsafe {
                use crate::ffi::*;
                assert_ne!($check_func(($obj).as_ptr()), 0);
                assert_ne!($check_func_exact(($obj).as_ptr()), 0);
            }
        };
    }

    #[cfg(not(Py_LIMITED_API))]
    macro_rules! assert_check_only {
        ($check_func:ident, $check_func_exact:ident, $obj: expr) => {
            unsafe {
                use crate::ffi::*;
                assert_ne!($check_func(($obj).as_ptr()), 0);
                assert_eq!($check_func_exact(($obj).as_ptr()), 0);
            }
        };
    }

    #[test]
    #[cfg(not(Py_LIMITED_API))]
    fn test_date_check() {
        Python::attach(|py| {
            let (obj, sub_obj, sub_sub_obj) = _get_subclasses(py, "date", "2018, 1, 1").unwrap();
            expect_datetime_api(py);
            assert_check_exact!(PyDate_Check, PyDate_CheckExact, obj);
            assert_check_only!(PyDate_Check, PyDate_CheckExact, sub_obj);
            assert_check_only!(PyDate_Check, PyDate_CheckExact, sub_sub_obj);
            assert!(obj.is_instance_of::<PyDate>());
            assert!(!obj.is_instance_of::<PyTime>());
            assert!(!obj.is_instance_of::<PyDateTime>());
        });
    }

    #[test]
    #[cfg(not(Py_LIMITED_API))]
    fn test_time_check() {
        Python::attach(|py| {
            let (obj, sub_obj, sub_sub_obj) = _get_subclasses(py, "time", "12, 30, 15").unwrap();
            expect_datetime_api(py);

            assert_check_exact!(PyTime_Check, PyTime_CheckExact, obj);
            assert_check_only!(PyTime_Check, PyTime_CheckExact, sub_obj);
            assert_check_only!(PyTime_Check, PyTime_CheckExact, sub_sub_obj);
            assert!(!obj.is_instance_of::<PyDate>());
            assert!(obj.is_instance_of::<PyTime>());
            assert!(!obj.is_instance_of::<PyDateTime>());
        });
    }

    #[test]
    #[cfg(not(Py_LIMITED_API))]
    fn test_datetime_check() {
        Python::attach(|py| {
            let (obj, sub_obj, sub_sub_obj) =
                _get_subclasses(py, "datetime", "2018, 1, 1, 13, 30, 15")
                    .map_err(|e| e.display(py))
                    .unwrap();
            expect_datetime_api(py);

            assert_check_only!(PyDate_Check, PyDate_CheckExact, obj);
            assert_check_exact!(PyDateTime_Check, PyDateTime_CheckExact, obj);
            assert_check_only!(PyDateTime_Check, PyDateTime_CheckExact, sub_obj);
            assert_check_only!(PyDateTime_Check, PyDateTime_CheckExact, sub_sub_obj);
            assert!(obj.is_instance_of::<PyDate>());
            assert!(!obj.is_instance_of::<PyTime>());
            assert!(obj.is_instance_of::<PyDateTime>());
        });
    }

    #[test]
    #[cfg(not(Py_LIMITED_API))]
    fn test_delta_check() {
        Python::attach(|py| {
            let (obj, sub_obj, sub_sub_obj) = _get_subclasses(py, "timedelta", "1, -3").unwrap();
            expect_datetime_api(py);

            assert_check_exact!(PyDelta_Check, PyDelta_CheckExact, obj);
            assert_check_only!(PyDelta_Check, PyDelta_CheckExact, sub_obj);
            assert_check_only!(PyDelta_Check, PyDelta_CheckExact, sub_sub_obj);
        });
    }

    #[test]
    fn test_datetime_utc() {
        Python::attach(|py| {
            let utc = PyTzInfo::utc(py).unwrap();

            let dt = PyDateTime::new(py, 2018, 1, 1, 0, 0, 0, 0, Some(&utc)).unwrap();

            let locals = [("dt", dt)].into_py_dict(py).unwrap();

            let offset: f32 = py
                .eval(c"dt.utcoffset().total_seconds()", None, Some(&locals))
                .unwrap()
                .extract()
                .unwrap();
            assert_approx_eq!(offset, 0f32);
        });
    }

    static INVALID_DATES: &[(i32, u8, u8)] = &[
        (-1, 1, 1),
        (0, 1, 1),
        (10000, 1, 1),
        (2 << 30, 1, 1),
        (2018, 0, 1),
        (2018, 13, 1),
        (2018, 1, 0),
        (2017, 2, 29),
        (2018, 1, 32),
    ];

    static INVALID_TIMES: &[(u8, u8, u8, u32)] =
        &[(25, 0, 0, 0), (255, 0, 0, 0), (0, 60, 0, 0), (0, 0, 61, 0)];

    #[test]
    fn test_pydate_out_of_bounds() {
        Python::attach(|py| {
            for val in INVALID_DATES {
                let (year, month, day) = val;
                let dt = PyDate::new(py, *year, *month, *day);
                dt.unwrap_err();
            }
        });
    }

    #[test]
    fn test_pytime_out_of_bounds() {
        Python::attach(|py| {
            for val in INVALID_TIMES {
                let (hour, minute, second, microsecond) = val;
                let dt = PyTime::new(py, *hour, *minute, *second, *microsecond, None);
                dt.unwrap_err();
            }
        });
    }

    #[test]
    fn test_pydatetime_out_of_bounds() {
        Python::attach(|py| {
            let valid_time = (0, 0, 0, 0);
            let valid_date = (2018, 1, 1);

            let invalid_dates = INVALID_DATES.iter().zip(iter::repeat(&valid_time));
            let invalid_times = iter::repeat(&valid_date).zip(INVALID_TIMES.iter());

            let vals = invalid_dates.chain(invalid_times);

            for val in vals {
                let (date, time) = val;
                let (year, month, day) = date;
                let (hour, minute, second, microsecond) = time;
                let dt = PyDateTime::new(
                    py,
                    *year,
                    *month,
                    *day,
                    *hour,
                    *minute,
                    *second,
                    *microsecond,
                    None,
                );
                dt.unwrap_err();
            }
        });
    }

    #[test]
    fn test_property_on_subclass() {
        Python::attach(|py| {
            py.run(
                c"import datetime
class MyDate(datetime.date):
    @property
    def year(self):
        raise RuntimeError('subclass year property should not be called')",
                None,
                None,
            )
            .unwrap();

            let my_date: Bound<'_, PyDate> = py
                .eval(c"MyDate(2024, 9, 24)", None, None)
                .unwrap()
                .cast_into()
                .unwrap();
            assert_eq!(my_date.get_year(), 2024);
        });
    }

    #[test]
    #[cfg(Py_LIMITED_API)]
    fn test_limited_api_field_descriptor_errors() {
        use crate::exceptions::{PyAttributeError, PyTypeError};
        use crate::type_object::PyTypeInfo;

        Python::attach(|py| {
            // (a missing attribute, and a class attribute that is not a descriptor)
            let missing = LimitedApiFieldDescriptor::new(PyDate::type_object(py), "missing");
            assert!(missing.is_err_and(|err| err.is_instance_of::<PyAttributeError>(py)));

            let not_descriptor = LimitedApiFieldDescriptor::new(PyDate::type_object(py), "min");
            assert!(not_descriptor.is_err_and(|err| err.is_instance_of::<PyTypeError>(py)));
        });
    }
}
