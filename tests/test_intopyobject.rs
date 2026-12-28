#![cfg(feature = "macros")]

use pyo3::types::{PyDict, PyList, PyString};
use pyo3::{IntoPyObject, IntoPyObjectExt, intern, prelude::*, py_run};
use std::collections::BTreeMap;

#[macro_use]
mod test_utils;

#[derive(Debug, IntoPyObject)]
pub struct A<'py> {
    s: String,
    t: Bound<'py, PyString>,
    p: Bound<'py, PyAny>,
}

#[test]
fn test_named_fields_struct() {
    Python::attach(|py| {
        let a = A {
            s: "Hello".into(),
            t: PyString::new(py, "World"),
            p: 42i32.into_pyobject(py).unwrap().into_any(),
        };
        let pya = a.into_pyobject(py).unwrap();
        assert_eq!(
            pya.get_item("s")
                .unwrap()
                .unwrap()
                .cast::<PyString>()
                .unwrap(),
            "Hello"
        );
        assert_eq!(
            pya.get_item("t")
                .unwrap()
                .unwrap()
                .cast::<PyString>()
                .unwrap(),
            "World"
        );
        assert_eq!(
            pya.get_item("p")
                .unwrap()
                .unwrap()
                .extract::<i32>()
                .unwrap(),
            42
        );
    });
}

#[derive(Debug, IntoPyObject)]
#[pyo3(transparent)]
pub struct B<'a> {
    test: &'a str,
}

#[test]
fn test_transparent_named_field_struct() {
    Python::attach(|py| {
        let pyb = B { test: "test" }.into_pyobject(py).unwrap();
        let b = pyb.extract::<String>().unwrap();
        assert_eq!(b, "test");
    });
}

#[derive(Debug, IntoPyObject)]
#[pyo3(transparent)]
pub struct D<T> {
    test: T,
}

#[test]
fn test_generic_transparent_named_field_struct() {
    Python::attach(|py| {
        let pyd = D {
            test: String::from("test"),
        }
        .into_pyobject(py)
        .unwrap();
        let d = pyd.extract::<String>().unwrap();
        assert_eq!(d, "test");

        let pyd = D { test: 1usize }.into_pyobject(py).unwrap();
        let d = pyd.extract::<usize>().unwrap();
        assert_eq!(d, 1);
    });
}

#[derive(Debug, IntoPyObject)]
pub struct GenericWithBound<K: Ord, V>(BTreeMap<K, V>);

#[test]
fn test_generic_with_bound() {
    Python::attach(|py| {
        let mut tree_map = BTreeMap::<String, i32>::new();
        tree_map.insert("1".into(), 1);
        tree_map.insert("2".into(), 2);
        let map = GenericWithBound(tree_map).into_pyobject(py).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get_item("1")
                .unwrap()
                .unwrap()
                .extract::<i32>()
                .unwrap(),
            1
        );
        assert_eq!(
            map.get_item("2")
                .unwrap()
                .unwrap()
                .extract::<i32>()
                .unwrap(),
            2
        );
        assert!(map.get_item("3").unwrap().is_none());
    });
}

#[derive(Debug, IntoPyObject)]
pub struct Tuple(String, usize);

#[test]
fn test_tuple_struct() {
    Python::attach(|py| {
        let tup = Tuple(String::from("test"), 1).into_pyobject(py).unwrap();
        assert!(tup.extract::<(usize, String)>().is_err());
        let tup = tup.extract::<(String, usize)>().unwrap();
        assert_eq!(tup.0, "test");
        assert_eq!(tup.1, 1);
    });
}

#[derive(Debug, IntoPyObject)]
pub struct TransparentTuple(String);

#[test]
fn test_transparent_tuple_struct() {
    Python::attach(|py| {
        let tup = TransparentTuple(String::from("test"))
            .into_pyobject(py)
            .unwrap();
        assert!(tup.extract::<(String,)>().is_err());
        let tup = tup.extract::<String>().unwrap();
        assert_eq!(tup, "test");
    });
}

fn phantom_into_py<'py, T>(
    _: std::borrow::Cow<'_, std::marker::PhantomData<T>>,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    std::any::type_name::<T>().into_bound_py_any(py)
}

#[derive(Debug, IntoPyObject, IntoPyObjectRef)]
pub enum Foo<'py> {
    TupleVar(
        usize,
        String,
        #[pyo3(into_py_with = phantom_into_py::<()>)] std::marker::PhantomData<()>,
    ),
    StructVar {
        test: Bound<'py, PyString>,
    },
    #[pyo3(transparent)]
    TransparentTuple(usize),
    #[pyo3(transparent)]
    TransparentStructVar {
        a: Option<String>,
    },
}

#[test]
fn test_enum() {
    Python::attach(|py| {
        let foo = Foo::TupleVar(1, "test".into(), std::marker::PhantomData)
            .into_pyobject(py)
            .unwrap();
        assert_eq!(
            foo.extract::<(usize, String, String)>().unwrap(),
            (1, String::from("test"), String::from("()"))
        );

        let foo = Foo::StructVar {
            test: PyString::new(py, "test"),
        }
        .into_pyobject(py)
        .unwrap()
        .cast_into::<PyDict>()
        .unwrap();

        assert_eq!(
            foo.get_item("test")
                .unwrap()
                .unwrap()
                .cast_into::<PyString>()
                .unwrap(),
            "test"
        );

        let foo = Foo::TransparentTuple(1).into_pyobject(py).unwrap();
        assert_eq!(foo.extract::<usize>().unwrap(), 1);

        let foo = Foo::TransparentStructVar { a: None }
            .into_pyobject(py)
            .unwrap();
        assert!(foo.is_none());
    });
}

#[derive(Debug, IntoPyObject, IntoPyObjectRef, FromPyObject, PartialEq, Eq)]
#[pyo3(unit_as_str)]
pub enum FruitUnitEnum {
    Apple,
    Pear,
}

#[test]
fn test_unit_enum_variants() {
    Python::attach(|py| {
        let apple = FruitUnitEnum::Apple.into_pyobject(py).unwrap();
        assert_eq!(apple.extract::<String>().unwrap(), "Apple");

        let pear_ref = (&FruitUnitEnum::Pear).into_pyobject(py).unwrap();
        assert_eq!(pear_ref.extract::<String>().unwrap(), "Pear");
    });
}

#[derive(Debug, IntoPyObject, IntoPyObjectRef, FromPyObject, PartialEq, Eq)]
pub enum MixedUnitEnum {
    #[pyo3(unit_as_str, rename_all = "SCREAMING_SNAKE_CASE")]
    ShapeOfUnn,
    Number(usize),
    Catched(String),
    #[pyo3(unit_as_str)]
    Fentanyl, // Infallible
}

#[test]
fn test_unit_enum_variant_mixed_with_other_variants() {
    Python::attach(|py| {
        let charm = MixedUnitEnum::ShapeOfUnn.into_pyobject(py).unwrap();
        assert_eq!(charm.extract::<String>().unwrap(), "SHAPE_OF_UNN");

        let number_ref = (&MixedUnitEnum::Number(1usize)).into_pyobject(py).unwrap();
        assert_eq!(
            number_ref.extract::<MixedUnitEnum>().unwrap(),
            MixedUnitEnum::Number(1usize)
        );
    });
}

#[derive(Debug, IntoPyObject, IntoPyObjectRef)]
pub struct Zap {
    #[pyo3(item)]
    name: String,

    #[pyo3(into_py_with = zap_into_py, item("my_object"))]
    some_object_length: usize,
}

fn zap_into_py<'py>(
    len: std::borrow::Cow<'_, usize>,
    py: Python<'py>,
) -> PyResult<Bound<'py, PyAny>> {
    Ok(PyList::new(py, 1..*len + 1)?.into_any())
}

#[test]
fn test_into_py_with() {
    Python::attach(|py| {
        let zap = Zap {
            name: "whatever".into(),
            some_object_length: 3,
        };

        let py_zap_ref = (&zap).into_pyobject(py).unwrap();
        let py_zap = zap.into_pyobject(py).unwrap();

        py_run!(
            py,
            py_zap_ref,
            "assert py_zap_ref == {'name': 'whatever', 'my_object': [1, 2, 3]},f'{py_zap_ref}'"
        );
        py_run!(
            py,
            py_zap,
            "assert py_zap == {'name': 'whatever', 'my_object': [1, 2, 3]},f'{py_zap}'"
        );
    });
}

#[test]
fn test_struct_into_py_rename_all() {
    #[derive(IntoPyObject, IntoPyObjectRef)]
    #[pyo3(rename_all = "camelCase")]
    struct Foo {
        foo_bar: String,
        #[pyo3(item("BAZ"))]
        baz: usize,
        #[pyo3(item)]
        long_field_name: f32,
    }

    let foo = Foo {
        foo_bar: "foobar".into(),
        baz: 42,
        long_field_name: 0.0,
    };

    Python::attach(|py| {
        let py_foo_ref = (&foo).into_pyobject(py).unwrap();
        let py_foo = foo.into_pyobject(py).unwrap();

        py_run!(
            py,
            py_foo_ref,
            "assert py_foo_ref == {'fooBar': 'foobar', 'BAZ': 42, 'longFieldName': 0},f'{py_foo_ref}'"
        );
        py_run!(
            py,
            py_foo,
            "assert py_foo == {'fooBar': 'foobar', 'BAZ': 42, 'longFieldName': 0},f'{py_foo}'"
        );
    });
}

#[test]
fn test_struct_into_py_non_str_item_keys() {
    #[derive(IntoPyObject, IntoPyObjectRef)]
    #[allow(dead_code, reason = "used to test non-str item(..) compiles")]
    struct Foo {
        #[pyo3(item(1))]
        int_key: i32,
        #[pyo3(item(b"bytes"))]
        bytes_key: i32,
        #[pyo3(item(true))]
        bool_key: i32,
    }
}

#[test]
fn test_into_py_object_interns_keys() {
    fn assert_interned<'py>(py: Python<'py>, keys: Bound<'py, PyList>) {
        let name_key = keys.get_item(0).unwrap();
        assert!(
            name_key.is(intern!(py, "name")),
            "plain attribute is not interned"
        );

        let my_object_key = keys.get_item(1).unwrap();
        assert!(
            my_object_key.is(intern!(py, "my_object")),
            "attribute with `from_py_with` is not interned"
        );
    }

    Python::attach(|py| {
        let zap = Zap {
            name: "whatever".into(),
            some_object_length: 3,
        };

        let py_zap_ref = (&zap).into_pyobject(py).unwrap();
        let py_zap = zap.into_pyobject(py).unwrap();

        assert_interned(py, py_zap_ref.keys());
        assert_interned(py, py_zap.keys());
    });
}

#[cfg(feature = "experimental-inspect")]
#[test]
fn test_generic_output_type() {
    #[derive(IntoPyObject, IntoPyObjectRef)]
    struct Newtype<T>(T);

    #[derive(IntoPyObject)]
    #[pyo3(transparent)]
    struct NamedNewtype<T> {
        inner: T,
    }

    assert_eq!(
        <Newtype<String> as IntoPyObject<'_>>::OUTPUT_TYPE.to_string(),
        "builtins.str"
    );
    assert_eq!(
        <&Newtype<String> as IntoPyObject<'_>>::OUTPUT_TYPE.to_string(),
        "builtins.str"
    );
    assert_eq!(
        <NamedNewtype<String> as IntoPyObject<'_>>::OUTPUT_TYPE.to_string(),
        "builtins.str"
    );
}
