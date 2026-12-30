#![cfg(feature = "macros")]

#[macro_use]
#[path = "../test_utils/mod.rs"]
mod test_utils;

mod arithmetics;
mod buffer;
mod buffer_protocol;
mod class_attributes;
mod class_basics;
mod class_comparisons;
mod class_conversion;
mod class_formatting;
mod class_init;
mod class_new;
mod coroutine;
mod declarative_module;
mod default_impls;
mod enums;
mod exceptions;
mod field_cfg;
mod frompy_intopy_roundtrip;
mod frompyobject;
mod gc;
mod getter_setter;
mod inheritance;
mod intopyobject;
mod macro_docs;
mod macros;
mod mapping;
mod methods;
mod module;
mod multiple_pymethods;
mod proto_methods;
mod pyfunction;
mod pyself;
mod sequence;
mod static_slots;
mod test_super;
mod text_signature;
mod variable_arguments;
mod various;
