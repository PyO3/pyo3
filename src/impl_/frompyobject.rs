use crate::Bound;
use crate::platform::prelude::*;
use crate::types::any::PyAnyMethods;
use crate::{
    FromPyObject, PyAny, PyErr, PyResult, Python,
    exceptions::{PyTypeError, PyValueError},
};

#[cold]
pub fn failed_to_extract_enum(
    py: Python<'_>,
    type_name: &str,
    variant_names: &[&str],
    error_names: &[&str],
    errors: &[PyErr],
) -> PyErr {
    // TODO maybe use ExceptionGroup on Python 3.11+ ?
    let mut err_msg = format!(
        "failed to extract enum {} ('{}')",
        type_name,
        error_names.join(" | ")
    );
    for ((variant_name, error_name), error) in variant_names.iter().zip(error_names).zip(errors) {
        use core::fmt::Write;
        write!(
            &mut err_msg,
            "\n- variant {variant_name} ({error_name}): {error_msg}",
            variant_name = variant_name,
            error_name = error_name,
            error_msg = extract_traceback(py, error.clone_ref(py)),
        )
        .unwrap();
    }
    PyTypeError::new_err(err_msg)
}

/// Flattens a chain of errors into a single string.
fn extract_traceback(py: Python<'_>, mut error: PyErr) -> String {
    use core::fmt::Write;

    let mut error_msg = error.to_string();
    while let Some(cause) = error.cause(py) {
        write!(&mut error_msg, ", caused by {cause}").unwrap();
        error = cause
    }
    error_msg
}

pub fn extract_struct_field<'a, 'py, T>(
    obj: &'a Bound<'py, PyAny>,
    struct_name: &str,
    field_name: &str,
) -> PyResult<T>
where
    T: FromPyObject<'a, 'py>,
{
    match obj.extract() {
        Ok(value) => Ok(value),
        Err(err) => Err(failed_to_extract_struct_field(
            obj.py(),
            err.into(),
            struct_name,
            field_name,
        )),
    }
}

pub fn extract_struct_field_with<'a, 'py, T>(
    extractor: fn(&'a Bound<'py, PyAny>) -> PyResult<T>,
    obj: &'a Bound<'py, PyAny>,
    struct_name: &str,
    field_name: &str,
) -> PyResult<T> {
    match extractor(obj) {
        Ok(value) => Ok(value),
        Err(err) => Err(failed_to_extract_struct_field(
            obj.py(),
            err,
            struct_name,
            field_name,
        )),
    }
}

#[cold]
fn failed_to_extract_struct_field(
    py: Python<'_>,
    inner_err: PyErr,
    struct_name: &str,
    field_name: &str,
) -> PyErr {
    let new_err = PyTypeError::new_err(format!(
        "failed to extract field {struct_name}.{field_name}"
    ));
    new_err.set_cause(py, ::core::option::Option::Some(inner_err));
    new_err
}

pub fn extract_tuple_struct_field<'a, 'py, T>(
    obj: &'a Bound<'py, PyAny>,
    struct_name: &str,
    index: usize,
) -> PyResult<T>
where
    T: FromPyObject<'a, 'py>,
{
    match obj.extract() {
        Ok(value) => Ok(value),
        Err(err) => Err(failed_to_extract_tuple_struct_field(
            obj.py(),
            err.into(),
            struct_name,
            index,
        )),
    }
}

pub fn extract_tuple_struct_field_with<'a, 'py, T>(
    extractor: fn(&'a Bound<'py, PyAny>) -> PyResult<T>,
    obj: &'a Bound<'py, PyAny>,
    struct_name: &str,
    index: usize,
) -> PyResult<T> {
    match extractor(obj) {
        Ok(value) => Ok(value),
        Err(err) => Err(failed_to_extract_tuple_struct_field(
            obj.py(),
            err,
            struct_name,
            index,
        )),
    }
}

#[cold]
fn failed_to_extract_tuple_struct_field(
    py: Python<'_>,
    inner_err: PyErr,
    struct_name: &str,
    index: usize,
) -> PyErr {
    let new_err = PyTypeError::new_err(format!("failed to extract field {struct_name}.{index}"));
    new_err.set_cause(py, ::core::option::Option::Some(inner_err));
    new_err
}

pub fn extract_unit_enum_variant<'a, 'py>(
    obj: &'a Bound<'py, PyAny>,
    qualified_name: &str,
    variant_name: &str,
) -> PyResult<()> {
    match obj.extract::<String>() {
        Ok(value) => {
            if value == variant_name {
                Ok(())
            } else {
                Err(failed_to_extract_unit_enum_variant_value(
                    obj.py(),
                    PyValueError::new_err(format!(
                        "str \"{value}\" does not match variant literal value \"{variant_name}\""
                    )),
                    qualified_name,
                ))
            }
        }
        Err(err) => Err(failed_to_extract_unit_enum_variant_type(
            obj.py(),
            err,
            qualified_name,
        )),
    }
}

#[cold]
fn failed_to_extract_unit_enum_variant_type(
    py: Python<'_>,
    inner_err: PyErr,
    qualified_name: &str,
) -> PyErr {
    let new_err = PyTypeError::new_err(format!(
        "failed to extract unit enum variant {qualified_name}"
    ));
    new_err.set_cause(py, ::core::option::Option::Some(inner_err));
    new_err
}

#[cold]
fn failed_to_extract_unit_enum_variant_value(
    py: Python<'_>,
    inner_err: PyErr,
    qualified_name: &str,
) -> PyErr {
    let new_err = PyValueError::new_err(format!(
        "failed to extract unit enum variant {qualified_name}"
    ));
    new_err.set_cause(py, ::core::option::Option::Some(inner_err));
    new_err
}
