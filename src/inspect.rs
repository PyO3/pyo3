//! Runtime inspection of objects exposed to Python.
//!
//! Tracking issue: <https://github.com/PyO3/pyo3/issues/2454>.

use crate::impl_::introspection::{escape_json_string, escaped_json_string_len};
use core::fmt::{self, Display, Write};

/// Builds a type hint from a module name and a member name in the module
///
/// ```
/// use pyo3::type_hint_identifier;
/// use pyo3::inspect::PyStaticExpr;
///
/// const T: PyStaticExpr = type_hint_identifier!("datetime", "date");
/// assert_eq!(T.to_string(), "datetime.date");
///
/// const T2: PyStaticExpr = type_hint_identifier!("builtins", "int");
/// assert_eq!(T2.to_string(), "int");
/// ```
#[macro_export]
macro_rules! type_hint_identifier {
    ("builtins", $name:expr) => {
        $crate::inspect::PyStaticExpr::Name { id: $name }
    };
    ($module:expr, $name:expr) => {
        $crate::inspect::PyStaticExpr::Attribute {
            value: &$crate::inspect::PyStaticExpr::Name { id: $module },
            attr: $name,
        }
    };
}
pub(crate) use type_hint_identifier;

/// Builds the union of multiple type hints
///
/// ```
/// use pyo3::{type_hint_identifier, type_hint_union};
/// use pyo3::inspect::PyStaticExpr;
///
/// const T: PyStaticExpr = type_hint_union!(type_hint_identifier!("builtins", "int"), type_hint_identifier!("builtins", "float"));
/// assert_eq!(T.to_string(), "int | float");
/// ```
#[macro_export]
macro_rules! type_hint_union {
    ($e:expr) => { $e };
    ($l:expr , $($r:expr),+) => { $crate::inspect::PyStaticExpr::BinOp {
        left: &$l,
        op: $crate::inspect::PyStaticOperator::BitOr,
        right: &$crate::type_hint_union!($($r),+),
    } };
}
pub(crate) use type_hint_union;

/// Builds a subscribed type hint
///
/// ```
/// use pyo3::{type_hint_identifier, type_hint_subscript};
/// use pyo3::inspect::PyStaticExpr;
///
/// const T: PyStaticExpr = type_hint_subscript!(type_hint_identifier!("collections.abc", "Sequence"), type_hint_identifier!("builtins", "float"));
/// assert_eq!(T.to_string(), "collections.abc.Sequence[float]");
///
/// const T2: PyStaticExpr = type_hint_subscript!(type_hint_identifier!("builtins", "dict"), type_hint_identifier!("builtins", "str"), type_hint_identifier!("builtins", "float"));
/// assert_eq!(T2.to_string(), "dict[str, float]");
/// ```
#[macro_export]
macro_rules! type_hint_subscript {
    ($l:expr, $r:expr) => {
        $crate::inspect::PyStaticExpr::Subscript {
            value: &$l,
            slice: &$r
        }
    };
    ($l:expr, $($r:expr),*) => {
        $crate::inspect::PyStaticExpr::Subscript {
            value: &$l,
            slice: &$crate::inspect::PyStaticExpr::Tuple { elts: &[$($r),*] }
        }
    };
}
pub(crate) use type_hint_subscript;

/// Builds a `typing.Literal[...]` type hint.
///
/// Supports:
/// - string literals, e.g. `"USD"`
/// - booleans: `True`, `False`
/// - `None`
/// - `...`
/// - numbers with wrappers: `int(...)`, `float(...)`
/// - enum-style members: `enum_member(type_expr, "MEMBER")`
/// - raw [`PyStaticExpr`] expressions
///
/// ```
/// use pyo3::{type_hint_identifier, type_hint_literal};
/// use pyo3::inspect::PyStaticExpr;
///
/// const COLOR: PyStaticExpr = type_hint_identifier!("mypkg", "Color");
/// const T: PyStaticExpr = type_hint_literal!(
///     "USD",
///     int(1),
///     float(1.5),
///     True,
///     None,
///     enum_member(COLOR, "RED"),
/// );
/// assert_eq!(
///     T.to_string(),
///     "typing.Literal[\"USD\", 1, 1.5, True, None, mypkg.Color.RED]"
/// );
/// ```
#[macro_export]
macro_rules! type_hint_literal {
    (@finish [$first:expr $(, $rest:expr)* $(,)?]) => {
        $crate::type_hint_subscript!(
            $crate::type_hint_identifier!("typing", "Literal"),
            $first
            $(, $rest)*
        )
    };

    (@parse [$($out:expr),*] int($($value:tt)+), $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Int(stringify!($($value)+)),
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] int($($value:tt)+)) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Int(stringify!($($value)+)),
            }
        ])
    };

    (@parse [$($out:expr),*] float($($value:tt)+), $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Float(stringify!($($value)+)),
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] float($($value:tt)+)) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Float(stringify!($($value)+)),
            }
        ])
    };

    (@parse [$($out:expr),*] True, $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Bool(true),
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] True) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Bool(true),
            }
        ])
    };

    (@parse [$($out:expr),*] False, $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Bool(false),
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] False) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Bool(false),
            }
        ])
    };

    (@parse [$($out:expr),*] None, $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::None,
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] None) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::None,
            }
        ])
    };

    (@parse [$($out:expr),*] ..., $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Ellipsis,
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] ...) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Ellipsis,
            }
        ])
    };

    (@parse [$($out:expr),*] enum_member($enum_type:expr, $member:literal), $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Attribute {
                value: &$enum_type,
                attr: $member,
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] enum_member($enum_type:expr, $member:literal)) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Attribute {
                value: &$enum_type,
                attr: $member,
            }
        ])
    };

    (@parse [$($out:expr),*] $value:literal, $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Str($value),
            }
        ] $($rest)+)
    };
    (@parse [$($out:expr),*] $value:literal) => {
        $crate::type_hint_literal!(@finish [
            $($out,)*
            $crate::inspect::PyStaticExpr::Constant {
                value: $crate::inspect::PyStaticConstant::Str($value),
            }
        ])
    };

    (@parse [$($out:expr),*] $value:expr, $($rest:tt)+) => {
        $crate::type_hint_literal!(@parse [$($out,)* $value] $($rest)+)
    };
    (@parse [$($out:expr),*] $value:expr) => {
        $crate::type_hint_literal!(@finish [$($out,)* $value])
    };

    ($($tokens:tt)+) => {
        $crate::type_hint_literal!(@parse [] $($tokens)+)
    };
}

/// A Python expression.
///
/// This is the `expr` production of the [Python `ast` module grammar](https://docs.python.org/3/library/ast.html#abstract-grammar)
///
/// This struct aims at being used in `const` contexts like in [`FromPyObject::INPUT_TYPE`](crate::FromPyObject::INPUT_TYPE) and [`IntoPyObject::OUTPUT_TYPE`](crate::IntoPyObject::OUTPUT_TYPE).
///
/// Use macros like [`type_hint_identifier`], [`type_hint_union`] and [`type_hint_subscript`] to construct values.
#[derive(Clone, Copy)]
#[non_exhaustive]
#[allow(missing_docs)]
pub enum PyStaticExpr {
    /// A constant like `None` or `123`
    Constant { value: PyStaticConstant },
    /// A name
    Name { id: &'static str },
    /// An attribute `value.attr`
    Attribute {
        value: &'static Self,
        attr: &'static str,
    },
    /// A binary operator
    BinOp {
        left: &'static Self,
        op: PyStaticOperator,
        right: &'static Self,
    },
    /// A tuple
    Tuple { elts: &'static [Self] },
    /// A list
    List { elts: &'static [Self] },
    /// A subscript `value[slice]`
    Subscript {
        value: &'static Self,
        slice: &'static Self,
    },
    /// A `#[pyclass]` type. This is separated type for introspection reasons.
    PyClass(PyClassNameStaticExpr),
}

/// Serialize the type for introspection and return the number of written bytes
#[doc(hidden)]
pub const fn serialize_for_introspection(expr: &PyStaticExpr, mut output: &mut [u8]) -> usize {
    let original_len = output.len();
    match expr {
        PyStaticExpr::Constant { value } => match value {
            PyStaticConstant::None => {
                output = write_slice_and_move_forward(
                    b"{\"type\":\"constant\",\"kind\":\"none\"}",
                    output,
                )
            }
            PyStaticConstant::Bool(value) => {
                output = write_slice_and_move_forward(
                    if *value {
                        b"{\"type\":\"constant\",\"kind\":\"bool\",\"value\":true}"
                    } else {
                        b"{\"type\":\"constant\",\"kind\":\"bool\",\"value\":false}"
                    },
                    output,
                )
            }
            PyStaticConstant::Int(value) => {
                output = write_slice_and_move_forward(
                    b"{\"type\":\"constant\",\"kind\":\"int\",\"value\":\"",
                    output,
                );
                output = write_slice_and_move_forward(value.as_bytes(), output);
                output = write_slice_and_move_forward(b"\"}", output);
            }
            PyStaticConstant::Float(value) => {
                output = write_slice_and_move_forward(
                    b"{\"type\":\"constant\",\"kind\":\"float\",\"value\":\"",
                    output,
                );
                output = write_slice_and_move_forward(value.as_bytes(), output);
                output = write_slice_and_move_forward(b"\"}", output);
            }
            PyStaticConstant::Str(value) => {
                output = write_slice_and_move_forward(
                    b"{\"type\":\"constant\",\"kind\":\"str\",\"value\":",
                    output,
                );
                output = write_json_string_and_move_forward(value, output);
                output = write_slice_and_move_forward(b"}", output);
            }
            PyStaticConstant::Ellipsis => {
                output = write_slice_and_move_forward(
                    b"{\"type\":\"constant\",\"kind\":\"ellipsis\"}",
                    output,
                )
            }
        },
        PyStaticExpr::Name { id } => {
            output = write_slice_and_move_forward(b"{\"type\":\"name\",\"id\":\"", output);
            output = write_slice_and_move_forward(id.as_bytes(), output);
            output = write_slice_and_move_forward(b"\"}", output);
        }
        PyStaticExpr::Attribute { value, attr } => {
            output = write_slice_and_move_forward(b"{\"type\":\"attribute\",\"value\":", output);
            output = write_expr_and_move_forward(value, output);
            output = write_slice_and_move_forward(b",\"attr\":\"", output);
            output = write_slice_and_move_forward(attr.as_bytes(), output);
            output = write_slice_and_move_forward(b"\"}", output);
        }
        PyStaticExpr::BinOp { left, op, right } => {
            output = write_slice_and_move_forward(b"{\"type\":\"binop\",\"left\":", output);
            output = write_expr_and_move_forward(left, output);
            output = write_slice_and_move_forward(b",\"op\":\"", output);
            output = write_slice_and_move_forward(
                match op {
                    PyStaticOperator::BitOr => b"bitor",
                },
                output,
            );
            output = write_slice_and_move_forward(b"\",\"right\":", output);
            output = write_expr_and_move_forward(right, output);
            output = write_slice_and_move_forward(b"}", output);
        }
        PyStaticExpr::Tuple { elts } => {
            output = write_container_and_move_forward(b"tuple", elts, output);
        }
        PyStaticExpr::List { elts } => {
            output = write_container_and_move_forward(b"list", elts, output);
        }
        PyStaticExpr::Subscript { value, slice } => {
            output = write_slice_and_move_forward(b"{\"type\":\"subscript\",\"value\":", output);
            output = write_expr_and_move_forward(value, output);
            output = write_slice_and_move_forward(b",\"slice\":", output);
            output = write_expr_and_move_forward(slice, output);
            output = write_slice_and_move_forward(b"}", output);
        }
        PyStaticExpr::PyClass(expr) => {
            output = write_slice_and_move_forward(b"{\"type\":\"id\",\"id\":\"", output);
            output = write_slice_and_move_forward(expr.introspection_id.as_bytes(), output);
            output = write_slice_and_move_forward(b"\"}", output);
        }
    }
    original_len - output.len()
}

/// Length required by [`serialize_for_introspection`]
#[doc(hidden)]
pub const fn serialized_len_for_introspection(expr: &PyStaticExpr) -> usize {
    match expr {
        PyStaticExpr::Constant { value } => match value {
            PyStaticConstant::None => 33,
            PyStaticConstant::Bool(value) => 42 + if *value { 4 } else { 5 },
            PyStaticConstant::Int(value) => 43 + value.len(),
            PyStaticConstant::Float(value) => 45 + value.len(),
            PyStaticConstant::Str(value) => 43 + escaped_json_string_len(value),
            PyStaticConstant::Ellipsis => 37,
        },
        PyStaticExpr::Name { id } => 23 + id.len(),
        PyStaticExpr::Attribute { value, attr } => {
            39 + serialized_len_for_introspection(value) + attr.len()
        }
        PyStaticExpr::BinOp { left, op, right } => {
            41 + serialized_len_for_introspection(left)
                + match op {
                    PyStaticOperator::BitOr => 5,
                }
                + serialized_len_for_introspection(right)
        }
        PyStaticExpr::Tuple { elts } => 5 + serialized_container_len_for_introspection(elts),
        PyStaticExpr::List { elts } => 4 + serialized_container_len_for_introspection(elts),
        PyStaticExpr::Subscript { value, slice } => {
            38 + serialized_len_for_introspection(value) + serialized_len_for_introspection(slice)
        }
        PyStaticExpr::PyClass(expr) => 21 + expr.introspection_id.len(),
    }
}

impl fmt::Display for PyStaticExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Constant { value } => match value {
                PyStaticConstant::None => f.write_str("None"),
                PyStaticConstant::Bool(value) => f.write_str(if *value { "True" } else { "False" }),
                PyStaticConstant::Int(value) => f.write_str(value),
                PyStaticConstant::Float(value) => {
                    f.write_str(value)?;
                    if !value.contains(['.', 'e', 'E']) {
                        // Makes sure it's not parsed as an int
                        f.write_char('.')?;
                    }
                    Ok(())
                }
                PyStaticConstant::Str(value) => {
                    // Not `{value:?}`: Rust escapes as `\u{1b}`, which Python cannot parse.
                    f.write_char('"')?;
                    for c in value.chars() {
                        match c {
                            '"' => f.write_str("\\\"")?,
                            '\n' => f.write_str("\\n")?,
                            '\r' => f.write_str("\\r")?,
                            '\t' => f.write_str("\\t")?,
                            '\\' => f.write_str("\\\\")?,
                            '\0' => f.write_str("\\0")?,
                            c @ '\x00'..'\x20' => write!(f, "\\x{:02x}", u32::from(c))?,
                            c => f.write_char(c)?,
                        }
                    }
                    f.write_char('"')
                }
                PyStaticConstant::Ellipsis => f.write_str("..."),
            },
            Self::Name { id, .. } => f.write_str(id),
            Self::Attribute { value, attr } => {
                value.fmt(f)?;
                f.write_str(".")?;
                f.write_str(attr)
            }
            Self::BinOp { left, op, right } => {
                left.fmt(f)?;
                f.write_char(' ')?;
                f.write_char(match op {
                    PyStaticOperator::BitOr => '|',
                })?;
                f.write_char(' ')?;
                right.fmt(f)
            }
            Self::Tuple { elts } => {
                f.write_char('(')?;
                fmt_elements(elts, f)?;
                if elts.len() == 1 {
                    f.write_char(',')?;
                }
                f.write_char(')')
            }
            Self::List { elts } => {
                f.write_char('[')?;
                fmt_elements(elts, f)?;
                f.write_char(']')
            }
            Self::Subscript { value, slice } => {
                value.fmt(f)?;
                f.write_char('[')?;
                if let PyStaticExpr::Tuple { elts } = slice {
                    if elts.is_empty() {
                        // Empty tuples need parentheses to avoid invalid syntax like `tuple[]`
                        f.write_str("()")?;
                    } else {
                        fmt_elements(elts, f)?;
                    }
                } else {
                    slice.fmt(f)?;
                }
                f.write_char(']')
            }
            Self::PyClass(expr) => expr.expr.fmt(f),
        }
    }
}

/// A PyO3 extension to the Python AST to know more about [`PyStaticExpr::Constant`].
///
/// This enables advanced features like escaping.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum PyStaticConstant {
    /// None
    None,
    /// The `True` and `False` booleans
    Bool(bool),
    /// `int` value written in base 10 (`[+-]?[0-9]+`)
    Int(&'static str),
    /// `float` value written in base-10 (`[+-]?[0-9]*(.[0-9]*)*([eE])[0-9]*`), not including Inf and NaN
    Float(&'static str),
    /// `str` value unescaped and without quotes
    Str(&'static str),
    /// `...` value
    Ellipsis,
}

/// An operator used in [`PyStaticExpr::BinOp`].
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum PyStaticOperator {
    /// `|` operator
    BitOr,
}

const fn write_slice_and_move_forward<'a>(value: &[u8], output: &'a mut [u8]) -> &'a mut [u8] {
    // TODO: use copy_from_slice with MSRV 1.87+
    let mut i = 0;
    while i < value.len() {
        output[i] = value[i];
        i += 1;
    }
    output.split_at_mut(value.len()).1
}

const fn write_json_string_and_move_forward<'a>(value: &str, output: &'a mut [u8]) -> &'a mut [u8] {
    output[0] = b'"';
    let output = output.split_at_mut(1).1;
    let written = escape_json_string(value, output);
    output[written] = b'"';
    output.split_at_mut(written + 1).1
}

const fn write_expr_and_move_forward<'a>(
    value: &PyStaticExpr,
    output: &'a mut [u8],
) -> &'a mut [u8] {
    let written = serialize_for_introspection(value, output);
    output.split_at_mut(written).1
}

const fn write_container_and_move_forward<'a>(
    name: &'static [u8],
    elts: &[PyStaticExpr],
    mut output: &'a mut [u8],
) -> &'a mut [u8] {
    output = write_slice_and_move_forward(b"{\"type\":\"", output);
    output = write_slice_and_move_forward(name, output);
    output = write_slice_and_move_forward(b"\",\"elts\":[", output);
    let mut i = 0;
    while i < elts.len() {
        if i > 0 {
            output = write_slice_and_move_forward(b",", output);
        }
        output = write_expr_and_move_forward(&elts[i], output);
        i += 1;
    }
    write_slice_and_move_forward(b"]}", output)
}

const fn serialized_container_len_for_introspection(elts: &[PyStaticExpr]) -> usize {
    let mut len = 21;
    let mut i = 0;
    while i < elts.len() {
        if i > 0 {
            len += 1;
        }
        len += serialized_len_for_introspection(&elts[i]);
        i += 1;
    }
    len
}

fn fmt_elements(elts: &[PyStaticExpr], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (i, elt) in elts.iter().enumerate() {
        if i > 0 {
            f.write_str(", ")?;
        }
        elt.fmt(f)?;
    }
    Ok(())
}

/// The full name of a `#[pyclass]` inside a [`PyStaticExpr`].
///
/// To get the underlying [`PyStaticExpr`] use [`expr`](PyClassNameStaticExpr::expr).
#[derive(Clone, Copy)]
pub struct PyClassNameStaticExpr {
    expr: &'static PyStaticExpr,
    introspection_id: &'static str,
}

impl PyClassNameStaticExpr {
    #[doc(hidden)]
    #[inline]
    pub const fn new(expr: &'static PyStaticExpr, introspection_id: &'static str) -> Self {
        Self {
            expr,
            introspection_id,
        }
    }

    /// The pyclass type as an expression like `module.name`
    ///
    /// This is based on the `name` and `module` parameter of the `#[pyclass]` macro.
    /// The `module` part might not be a valid module from which the type can be imported.
    #[inline]
    pub const fn expr(&self) -> &'static PyStaticExpr {
        self.expr
    }
}

impl AsRef<PyStaticExpr> for PyClassNameStaticExpr {
    #[inline]
    fn as_ref(&self) -> &PyStaticExpr {
        self.expr
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::prelude::*;

    #[test]
    fn test_to_string() {
        const T: PyStaticExpr = type_hint_subscript!(
            type_hint_identifier!("builtins", "dict"),
            type_hint_union!(
                type_hint_identifier!("builtins", "int"),
                type_hint_subscript!(
                    type_hint_identifier!("typing", "Literal"),
                    PyStaticExpr::Constant {
                        value: PyStaticConstant::Str("\0\t\\\"")
                    }
                )
            ),
            type_hint_identifier!("datetime", "time")
        );
        assert_eq!(
            T.to_string(),
            "dict[int | typing.Literal[\"\\0\\t\\\\\\\"\"], datetime.time]"
        )
    }

    #[test]
    fn test_type_hint_literal_macro() {
        const COLOR: PyStaticExpr = type_hint_identifier!("mypkg", "Color");
        const T: PyStaticExpr = type_hint_literal!(
            "USD",
            int(1),
            float(-2.5e2),
            True,
            False,
            None,
            ...,
            enum_member(COLOR, "RED")
        );

        assert_eq!(
            T.to_string(),
            "typing.Literal[\"USD\", 1, -2.5e2, True, False, None, ..., mypkg.Color.RED]"
        );
    }

    #[test]
    fn test_control_characters_in_str_constants() {
        // Rust's `{:?}` renders these as `\u{1b}`, which is not valid Python.
        for (value, expected) in [
            ("\u{1b}", r#""\x1b""#),
            ("\u{7}", r#""\x07""#),
            ("\u{b}\u{c}", r#""\x0b\x0c""#),
            ("a\nb\r\u{1b}", r#""a\nb\r\x1b""#),
        ] {
            let expr = PyStaticExpr::Constant {
                value: PyStaticConstant::Str(value),
            };
            assert_eq!(expr.to_string(), expected);
        }
    }

    #[test]
    fn test_empty_tuple_type_hints() {
        use crate::IntoPyObject;

        for (expr, expected) in [
            (<()>::OUTPUT_TYPE, "builtins.tuple[()]"),
            (<((),)>::OUTPUT_TYPE, "builtins.tuple[builtins.tuple[()]]"),
            (
                <(i32, ())>::OUTPUT_TYPE,
                "builtins.tuple[builtins.int, builtins.tuple[()]]",
            ),
        ] {
            assert_eq!(expr.to_string(), expected);
        }
    }

    #[test]
    fn test_serialize_for_introspection() {
        fn check_serialization(expr: PyStaticExpr, expected: &str) {
            let mut out = vec![0; serialized_len_for_introspection(&expr)];
            serialize_for_introspection(&expr, &mut out);
            assert_eq!(core::str::from_utf8(&out).unwrap(), expected)
        }

        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::None,
            },
            r#"{"type":"constant","kind":"none"}"#,
        );
        check_serialization(
            type_hint_identifier!("builtins", "int"),
            r#"{"type":"name","id":"int"}"#,
        );
        check_serialization(
            type_hint_identifier!("datetime", "date"),
            r#"{"type":"attribute","value":{"type":"name","id":"datetime"},"attr":"date"}"#,
        );
        check_serialization(
            type_hint_union!(
                type_hint_identifier!("builtins", "int"),
                type_hint_identifier!("builtins", "float")
            ),
            r#"{"type":"binop","left":{"type":"name","id":"int"},"op":"bitor","right":{"type":"name","id":"float"}}"#,
        );
        check_serialization(
            PyStaticExpr::Tuple {
                elts: &[type_hint_identifier!("builtins", "list")],
            },
            r#"{"type":"tuple","elts":[{"type":"name","id":"list"}]}"#,
        );
        check_serialization(
            PyStaticExpr::List {
                elts: &[type_hint_identifier!("builtins", "list")],
            },
            r#"{"type":"list","elts":[{"type":"name","id":"list"}]}"#,
        );
        check_serialization(
            type_hint_subscript!(
                type_hint_identifier!("builtins", "list"),
                type_hint_identifier!("builtins", "int")
            ),
            r#"{"type":"subscript","value":{"type":"name","id":"list"},"slice":{"type":"name","id":"int"}}"#,
        );
        check_serialization(
            PyStaticExpr::PyClass(PyClassNameStaticExpr::new(
                &type_hint_identifier!("builtins", "foo"),
                "foo",
            )),
            r#"{"type":"id","id":"foo"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Bool(true),
            },
            r#"{"type":"constant","kind":"bool","value":true}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Bool(false),
            },
            r#"{"type":"constant","kind":"bool","value":false}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Int("-123"),
            },
            r#"{"type":"constant","kind":"int","value":"-123"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Float("-2.1"),
            },
            r#"{"type":"constant","kind":"float","value":"-2.1"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Float("+2.1e10"),
            },
            r#"{"type":"constant","kind":"float","value":"+2.1e10"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Str("abc(1)"),
            },
            r#"{"type":"constant","kind":"str","value":"abc(1)"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Str("\"\\/\x08\x0C\n\r\t\0\x19a"),
            },
            r#"{"type":"constant","kind":"str","value":"\"\\/\b\f\n\r\t\u0000\u0019a"}"#,
        );
        check_serialization(
            PyStaticExpr::Constant {
                value: PyStaticConstant::Ellipsis,
            },
            r#"{"type":"constant","kind":"ellipsis"}"#,
        );
    }
}
