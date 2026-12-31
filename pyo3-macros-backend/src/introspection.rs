//! Generates introspection data i.e. JSON strings in the .pyo3i0 section.
//!
//! There is a JSON per PyO3 proc macro (pyclass, pymodule, pyfunction...).
//!
//! These JSON blobs can refer to each others via the _PYO3_INTROSPECTION_ID constants
//! providing unique ids for each element.
//!
//! The JSON blobs format must be synchronized with the `pyo3_introspection::introspection.rs::Chunk`
//! type that is used to parse them.

use crate::method::{FnArg, RegularArg};
use crate::py_expr::PyExpr;
use crate::pyfunction::FunctionSignature;
use crate::utils::{PyO3CratePath, PythonDoc, StrOrExpr};
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::mem::take;
use std::sync::atomic::{AtomicUsize, Ordering};
use syn::{Attribute, Ident, Type};

static GLOBAL_COUNTER_FOR_UNIQUE_NAMES: AtomicUsize = AtomicUsize::new(0);

pub fn module_introspection_code<'a>(
    pyo3_crate_path: &PyO3CratePath,
    id: &str,
    name: &str,
    members: impl IntoIterator<Item = &'a Ident>,
    members_cfg_attrs: impl IntoIterator<Item = &'a Vec<Attribute>>,
    doc: Option<&PythonDoc>,
    incomplete: bool,
) -> TokenStream {
    let mut desc = BTreeMap::from([
        ("type", IntrospectionNode::String("module".into())),
        ("id", IntrospectionNode::String(id.into())),
        ("name", IntrospectionNode::String(name.into())),
        (
            "members",
            IntrospectionNode::List(
                members
                    .into_iter()
                    .zip(members_cfg_attrs)
                    .map(|(member, attributes)| AttributedIntrospectionNode {
                        node: IntrospectionNode::id_of(member),
                        attributes,
                    })
                    .collect(),
            ),
        ),
        ("incomplete", IntrospectionNode::Bool(incomplete)),
    ]);
    if let Some(doc) = doc {
        desc.insert("doc", IntrospectionNode::Doc(doc));
    }
    IntrospectionNode::Map(desc).emit(pyo3_crate_path)
}

#[expect(clippy::too_many_arguments)]
pub fn class_introspection_code(
    pyo3_crate_path: &PyO3CratePath,
    ident: &Ident,
    id: &str,
    name: &str,
    extends: Option<PyExpr>,
    is_final: bool,
    parent: Option<&Type>,
    doc: Option<&PythonDoc>,
) -> TokenStream {
    let mut desc = BTreeMap::from([
        ("type", IntrospectionNode::String("class".into())),
        ("id", IntrospectionNode::String(id.into())),
        ("name", IntrospectionNode::String(name.into())),
    ]);
    if let Some(extends) = extends {
        desc.insert("bases", IntrospectionNode::List(vec![extends.into()]));
    }
    desc.insert(
        "decorators",
        if is_final {
            IntrospectionNode::List(vec![PyExpr::module_attr("typing", "final").into()])
        } else {
            // Being a disjoint base depends on the instance layout, so the compiler picks the list.
            IntrospectionNode::If {
                condition: quote! {
                    #pyo3_crate_path::impl_::introspection::is_disjoint_base::<#ident>()
                },
                then: Box::new(IntrospectionNode::List(vec![
                    PyExpr::attribute(
                        // `typing.disjoint_base` is new in Python 3.15
                        PyExpr::typing_or_extensions_if_less(15),
                        "disjoint_base",
                    )
                    .into(),
                ])),
                otherwise: Box::new(IntrospectionNode::List(Vec::new())),
            }
        },
    );
    if let Some(parent) = parent {
        desc.insert("parent", IntrospectionNode::id_of(parent));
    }
    if let Some(doc) = &doc {
        desc.insert("doc", IntrospectionNode::Doc(doc));
    }
    IntrospectionNode::Map(desc).emit(pyo3_crate_path)
}

/// A method of a protocol declared with `pyprotocol!`
pub struct ProtocolMethod<'a> {
    pub name: String,
    pub signature: FunctionSignature<'a>,
    pub returns: PyExpr,
    pub doc: Option<PythonDoc>,
}

/// A `typing.Protocol` class declared with `pyprotocol!`, with its methods
///
/// It only exists in the stubs, and the stub generator picks the module it goes in, since the
/// protocol may be declared in a library crate that can't know the modules.
pub fn protocol_introspection_code(
    pyo3_crate_path: &PyO3CratePath,
    ident: &Ident,
    name: &str,
    doc: Option<&PythonDoc>,
    methods: &[ProtocolMethod<'_>],
) -> TokenStream {
    let mut desc = BTreeMap::from([
        ("type", IntrospectionNode::String("protocol".into())),
        ("id", IntrospectionNode::id_of(ident)),
        ("name", IntrospectionNode::String(name.into())),
        (
            "body",
            IntrospectionNode::List(
                methods
                    .iter()
                    .map(|method| {
                        function_introspection_data(
                            None,
                            &method.name,
                            &method.signature,
                            Some("self"),
                            method.returns.clone(),
                            std::iter::empty(),
                            false,
                            false,
                            method.doc.as_ref(),
                            // The protocol chunk contains its methods
                            None,
                        )
                        .into()
                    })
                    .collect(),
            ),
        ),
    ]);
    if let Some(doc) = doc {
        desc.insert("doc", IntrospectionNode::Doc(doc));
    }
    IntrospectionNode::Map(desc).emit(pyo3_crate_path)
}

#[expect(clippy::too_many_arguments)]
pub fn function_introspection_code(
    pyo3_crate_path: &PyO3CratePath,
    id: Option<&str>,
    name: &str,
    signature: &FunctionSignature<'_>,
    first_argument: Option<&'static str>,
    returns: PyExpr,
    decorators: impl IntoIterator<Item = PyExpr>,
    is_async: bool,
    is_returning_not_implemented_on_extraction_error: bool,
    doc: Option<&PythonDoc>,
    parent: Option<&Type>,
) -> TokenStream {
    function_introspection_data(
        id,
        name,
        signature,
        first_argument,
        returns,
        decorators,
        is_async,
        is_returning_not_implemented_on_extraction_error,
        doc,
        parent,
    )
    .emit(pyo3_crate_path)
}

#[expect(clippy::too_many_arguments)]
fn function_introspection_data<'a>(
    id: Option<&'a str>,
    name: &'a str,
    signature: &'a FunctionSignature<'a>,
    first_argument: Option<&'static str>,
    returns: PyExpr,
    decorators: impl IntoIterator<Item = PyExpr>,
    is_async: bool,
    is_returning_not_implemented_on_extraction_error: bool,
    doc: Option<&'a PythonDoc>,
    parent: Option<&'a Type>,
) -> IntrospectionNode<'a> {
    let mut desc = BTreeMap::from([
        ("type", IntrospectionNode::String("function".into())),
        ("name", IntrospectionNode::String(name.into())),
        (
            "arguments",
            arguments_introspection_data(
                signature,
                first_argument,
                is_returning_not_implemented_on_extraction_error,
                parent,
            ),
        ),
        (
            "returns",
            if let Some((_, returns)) = signature
                .attribute
                .as_ref()
                .and_then(|attribute| attribute.value.returns.as_ref())
            {
                returns.as_type_hint().into()
            } else {
                returns.into()
            },
        ),
    ]);
    if is_async {
        desc.insert("async", IntrospectionNode::Bool(true));
    }
    if let Some(id) = id {
        desc.insert("id", IntrospectionNode::String(id.into()));
    }
    let decorators = decorators.into_iter().map(|d| d.into()).collect::<Vec<_>>();
    if !decorators.is_empty() {
        desc.insert("decorators", IntrospectionNode::List(decorators));
    }
    if let Some(doc) = doc {
        desc.insert("doc", IntrospectionNode::Doc(doc));
    }
    if let Some(parent) = parent {
        desc.insert("parent", IntrospectionNode::id_of(parent));
    }
    IntrospectionNode::Map(desc)
}

pub fn attribute_introspection_code(
    pyo3_crate_path: &PyO3CratePath,
    parent: Option<&Type>,
    name: String,
    value: PyExpr,
    rust_type: Type,
    doc: Option<&PythonDoc>,
    is_final: bool,
) -> TokenStream {
    let mut desc = BTreeMap::from([
        ("type", IntrospectionNode::String("attribute".into())),
        ("name", IntrospectionNode::String(name.into())),
        (
            "parent",
            if let Some(parent) = parent {
                IntrospectionNode::id_of(parent)
            } else {
                // The `_PYO3_INTROSPECTION_ID` of the module the attribute is defined in
                IntrospectionNode::IntrospectionId(quote! { _PYO3_INTROSPECTION_ID })
            },
        ),
    ]);
    if value == PyExpr::ellipsis() {
        // We need to set a type, but not need to set the value to ..., all attributes have a value
        desc.insert(
            "annotation",
            if is_final {
                PyExpr::subscript(
                    PyExpr::module_attr("typing", "Final"),
                    PyExpr::from_return_type(rust_type, parent),
                )
                .into()
            } else {
                PyExpr::from_return_type(rust_type, parent).into()
            },
        );
    } else {
        desc.insert(
            "annotation",
            if is_final {
                // Type checkers can infer the type from the value because it's typing.Literal[value]
                // So, following stubs best practices, we only write typing.Final and not
                // typing.Final[typing.literal[value]]
                PyExpr::module_attr("typing", "Final")
            } else {
                PyExpr::from_return_type(rust_type, parent)
            }
            .into(),
        );
        desc.insert("value", value.into());
    }
    if let Some(doc) = doc {
        desc.insert("doc", IntrospectionNode::Doc(doc));
    }
    IntrospectionNode::Map(desc).emit(pyo3_crate_path)
}

fn arguments_introspection_data<'a>(
    signature: &'a FunctionSignature<'a>,
    first_argument: Option<&'a str>,
    is_returning_not_implemented_on_extraction_error: bool,
    class_type: Option<&Type>,
) -> IntrospectionNode<'a> {
    let mut argument_desc = signature.arguments.iter().filter(|arg| {
        matches!(
            arg,
            FnArg::Regular(_) | FnArg::VarArgs(_) | FnArg::KwArgs(_)
        )
    });

    let mut posonlyargs = Vec::new();
    let mut args = Vec::new();
    let mut vararg = None;
    let mut kwonlyargs = Vec::new();
    let mut kwarg = None;

    if let Some(first_argument) = first_argument {
        posonlyargs.push(
            IntrospectionNode::Map(
                [("name", IntrospectionNode::String(first_argument.into()))].into(),
            )
            .into(),
        );
    }

    for (i, param) in signature
        .python_signature
        .positional_parameters
        .iter()
        .enumerate()
    {
        let arg_desc = if let Some(FnArg::Regular(arg_desc)) = argument_desc.next() {
            arg_desc
        } else {
            panic!("Less arguments than in python signature");
        };
        let arg = argument_introspection_data(
            param,
            arg_desc,
            is_returning_not_implemented_on_extraction_error,
            class_type,
        );
        if i < signature.python_signature.positional_only_parameters {
            posonlyargs.push(arg);
        } else {
            args.push(arg)
        }
    }

    if let Some(param) = &signature.python_signature.varargs {
        let Some(FnArg::VarArgs(arg_desc)) = argument_desc.next() else {
            panic!("Fewer arguments than in python signature");
        };
        let mut params = BTreeMap::from([("name", IntrospectionNode::String(param.into()))]);
        if let Some(annotation) = &arg_desc.annotation {
            params.insert("annotation", annotation.clone().into());
        }
        vararg = Some(IntrospectionNode::Map(params));
    }

    for (param, _) in &signature.python_signature.keyword_only_parameters {
        let Some(FnArg::Regular(arg_desc)) = argument_desc.next() else {
            panic!("Less arguments than in python signature");
        };
        kwonlyargs.push(argument_introspection_data(
            param,
            arg_desc,
            is_returning_not_implemented_on_extraction_error,
            class_type,
        ));
    }

    if let Some(param) = &signature.python_signature.kwargs {
        let Some(FnArg::KwArgs(arg_desc)) = argument_desc.next() else {
            panic!("Less arguments than in python signature");
        };
        let mut params = BTreeMap::from([("name", IntrospectionNode::String(param.into()))]);
        if let Some(annotation) = &arg_desc.annotation {
            params.insert("annotation", annotation.clone().into());
        }
        kwarg = Some(IntrospectionNode::Map(params));
    }

    let mut map = BTreeMap::new();
    if !posonlyargs.is_empty() {
        map.insert("posonlyargs", IntrospectionNode::List(posonlyargs));
    }
    if !args.is_empty() {
        map.insert("args", IntrospectionNode::List(args));
    }
    if let Some(vararg) = vararg {
        map.insert("vararg", vararg);
    }
    if !kwonlyargs.is_empty() {
        map.insert("kwonlyargs", IntrospectionNode::List(kwonlyargs));
    }
    if let Some(kwarg) = kwarg {
        map.insert("kwarg", kwarg);
    }
    IntrospectionNode::Map(map)
}

fn argument_introspection_data<'a>(
    name: &'a str,
    desc: &'a RegularArg<'_>,
    is_returning_not_implemented_on_extraction_error: bool,
    class_type: Option<&Type>,
) -> AttributedIntrospectionNode<'a> {
    let mut params: BTreeMap<_, _> = [("name", IntrospectionNode::String(name.into()))].into();
    if let Some(expr) = &desc.default_value {
        params.insert("default", PyExpr::constant_from_expression(expr).into());
    }

    if is_returning_not_implemented_on_extraction_error {
        // all inputs are allowed, we use `object`
        params.insert("annotation", PyExpr::builtin("object").into());
    } else if let Some(annotation) = &desc.annotation {
        params.insert("annotation", annotation.clone().into());
    } else if desc.from_py_with.is_none() {
        // If from_py_with is set we don't know anything on the input type
        params.insert(
            "annotation",
            PyExpr::from_argument_type(desc.ty.clone(), class_type).into(),
        );
    }
    IntrospectionNode::Map(params).into()
}

enum IntrospectionNode<'a> {
    String(Cow<'a, str>),
    Bool(bool),
    /// An expression evaluating to the `&'static str` id of another introspection element
    IntrospectionId(TokenStream),
    TypeHint(Box<PyExpr>),
    Doc(&'a PythonDoc),
    Map(BTreeMap<&'static str, IntrospectionNode<'a>>),
    List(Vec<AttributedIntrospectionNode<'a>>),
    /// Emits `if $condition { $then } else { $otherwise }`, for facts only the compiler knows.
    If {
        condition: TokenStream,
        then: Box<IntrospectionNode<'a>>,
        otherwise: Box<IntrospectionNode<'a>>,
    },
}

impl IntrospectionNode<'_> {
    /// The id of the element whose `_PYO3_INTROSPECTION_ID` is an associated constant of `ty`
    fn id_of(ty: impl ToTokens) -> Self {
        Self::IntrospectionId(quote! { #ty::_PYO3_INTROSPECTION_ID })
    }

    fn emit(self, pyo3_crate_path: &PyO3CratePath) -> TokenStream {
        let mut content = ConcatenationBuilder::default();
        self.add_to_serialization(&mut content, pyo3_crate_path);
        content.into_static(
            pyo3_crate_path,
            format_ident!("PYO3_INTROSPECTION_1_{}", unique_element_id()),
        )
    }

    fn serialize(self, pyo3_crate_path: &PyO3CratePath) -> TokenStream {
        let mut content = ConcatenationBuilder::default();
        self.add_to_serialization(&mut content, pyo3_crate_path);
        content.into_token_stream(pyo3_crate_path)
    }

    fn add_to_serialization(
        self,
        content: &mut ConcatenationBuilder,
        pyo3_crate_path: &PyO3CratePath,
    ) {
        match self {
            Self::String(string) => {
                content.push_str_to_escape(&string);
            }
            Self::Bool(value) => content.push_str(if value { "true" } else { "false" }),
            Self::IntrospectionId(id) => {
                content.push_str("\"");
                content.push_tokens(quote! { #id.as_bytes() });
                content.push_str("\"");
            }
            Self::TypeHint(hint) => {
                content.push_tokens(serialize_type_hint(
                    hint.to_introspection_token_stream(pyo3_crate_path),
                    pyo3_crate_path,
                ));
            }
            Self::Doc(doc) => {
                content.push_str("\"");
                for part in &doc.parts {
                    match part {
                        StrOrExpr::Str {value, ..} => content.push_str(&escape_json_string(value)),
                        StrOrExpr::Expr(value) => content.push_tokens(quote! {{
                            const DOC: &str = #value;
                            const DOC_LEN: usize = #pyo3_crate_path::impl_::introspection::escaped_json_string_len(&DOC);
                            const DOC_SER: [u8; DOC_LEN] = {
                                let mut result: [u8; DOC_LEN] = [0; DOC_LEN];
                                #pyo3_crate_path::impl_::introspection::escape_json_string(&DOC, &mut result);
                                result
                            };
                            &DOC_SER
                        }}),
                    }
                }
                content.push_str("\"");
            }
            Self::Map(map) => {
                content.push_str("{");
                for (i, (key, value)) in map.into_iter().enumerate() {
                    if i > 0 {
                        content.push_str(",");
                    }
                    content.push_str_to_escape(key);
                    content.push_str(":");
                    value.add_to_serialization(content, pyo3_crate_path);
                }
                content.push_str("}");
            }
            Self::List(list) => {
                content.push_str("[");
                if list.iter().all(|element| element.attributes.is_empty()) {
                    for (i, element) in list.into_iter().enumerate() {
                        if i > 0 {
                            content.push_str(",");
                        }
                        element.node.add_to_serialization(content, pyo3_crate_path);
                    }
                } else {
                    // A `,` must only be written if at least one of the elements before the one
                    // it precedes is compiled in, so we gate it behind an `any(..)` of their
                    // `cfg`s on top of the element's own. This needs no special case: `any()` is
                    // false, so the first element gets no separator, and `all()` is true, so an
                    // element without `cfg` makes every later separator unconditional.
                    let mut preceding = Vec::new();
                    for AttributedIntrospectionNode { node, attributes } in list {
                        content.push_tokens(
                            quote! { #[cfg(any(#(#preceding),*))] #(#attributes)* ",".as_bytes() },
                        );
                        let cfgs = attributes
                            .iter()
                            .filter_map(|attribute| attribute.meta.require_list().ok())
                            .map(|cfg| &cfg.tokens);
                        preceding.push(quote! { all(#(#cfgs),*) });
                        // We serialize the element to easily gate it behind the attributes
                        let nested_content = node.serialize(pyo3_crate_path);
                        content.push_tokens(quote! { #(#attributes)* #nested_content });
                    }
                }
                content.push_str("]");
            }
            Self::If {
                condition,
                then,
                otherwise,
            } => {
                // The casts unify the branches: a node serializes to `&[u8; N]` or `&[u8]`.
                let then = then.serialize(pyo3_crate_path);
                let otherwise = otherwise.serialize(pyo3_crate_path);
                content.push_tokens(quote! {
                    if #condition {
                        (#then) as &[u8]
                    } else {
                        (#otherwise) as &[u8]
                    }
                });
            }
        }
    }
}

impl From<PyExpr> for IntrospectionNode<'static> {
    fn from(element: PyExpr) -> Self {
        Self::TypeHint(Box::new(element))
    }
}

fn serialize_type_hint(hint: TokenStream, pyo3_crate_path: &PyO3CratePath) -> TokenStream {
    quote! {{
        const TYPE_HINT: #pyo3_crate_path::inspect::PyStaticExpr = #hint;
        const TYPE_HINT_LEN: usize = #pyo3_crate_path::inspect::serialized_len_for_introspection(&TYPE_HINT);
        const TYPE_HINT_SER: [u8; TYPE_HINT_LEN] = {
            let mut result: [u8; TYPE_HINT_LEN] = [0; TYPE_HINT_LEN];
            #pyo3_crate_path::inspect::serialize_for_introspection(&TYPE_HINT, &mut result);
            result
        };
        &TYPE_HINT_SER
    }}
}

struct AttributedIntrospectionNode<'a> {
    node: IntrospectionNode<'a>,
    attributes: &'a [Attribute],
}

impl<'a> From<IntrospectionNode<'a>> for AttributedIntrospectionNode<'a> {
    fn from(node: IntrospectionNode<'a>) -> Self {
        Self {
            node,
            attributes: &[],
        }
    }
}

impl<'a> From<PyExpr> for AttributedIntrospectionNode<'a> {
    fn from(node: PyExpr) -> Self {
        IntrospectionNode::from(node).into()
    }
}

#[derive(Default)]
pub struct ConcatenationBuilder {
    elements: Vec<ConcatenationBuilderElement>,
    current_string: String,
}

impl ConcatenationBuilder {
    pub fn push_tokens(&mut self, token_stream: TokenStream) {
        if !self.current_string.is_empty() {
            self.elements.push(ConcatenationBuilderElement::String(take(
                &mut self.current_string,
            )));
        }
        self.elements
            .push(ConcatenationBuilderElement::TokenStream(token_stream));
    }

    pub fn push_str(&mut self, value: &str) {
        self.current_string.push_str(value);
    }

    fn push_str_to_escape(&mut self, value: &str) {
        self.current_string.push('"');
        for c in value.chars() {
            match c {
                '\\' => self.current_string.push_str("\\\\"),
                '"' => self.current_string.push_str("\\\""),
                c => {
                    if c < char::from(32) {
                        panic!("ASCII chars below 32 are not allowed")
                    } else {
                        self.current_string.push(c);
                    }
                }
            }
        }
        self.current_string.push('"');
    }

    pub fn into_token_stream(self, pyo3_crate_path: &PyO3CratePath) -> TokenStream {
        let mut elements = self.elements;
        if !self.current_string.is_empty() {
            elements.push(ConcatenationBuilderElement::String(self.current_string));
        }

        if let [ConcatenationBuilderElement::String(string)] = elements.as_slice() {
            // We avoid the const_concat! macro if there is only a single string
            return quote! { #string.as_bytes() };
        }

        quote! {
            {
                const PIECES: &[&[u8]] = &[#(#elements , )*];
                &#pyo3_crate_path::impl_::concat::combine_to_array::<{
                    #pyo3_crate_path::impl_::concat::combined_len(PIECES)
                }>(PIECES)
            }
        }
    }

    fn into_static(self, pyo3_crate_path: &PyO3CratePath, ident: Ident) -> TokenStream {
        let mut elements = self.elements;
        if !self.current_string.is_empty() {
            elements.push(ConcatenationBuilderElement::String(self.current_string));
        }

        // #[unsafe(no_mangle)] is required to make sure some linkers like Linux ones do not mangle the section name too.
        quote! {
            const _: () = {
                const PIECES: &[&[u8]] = &[#(#elements , )*];
                const PIECES_LEN: usize = #pyo3_crate_path::impl_::concat::combined_len(PIECES);
                #[used]
                #[unsafe(no_mangle)]
                #[cfg_attr(target_family = "wasm", unsafe(link_section = "PYO3_INTROSPECTION_1"))]
                static #ident: #pyo3_crate_path::impl_::introspection::SerializedIntrospectionFragment<PIECES_LEN> = #pyo3_crate_path::impl_::introspection::SerializedIntrospectionFragment {
                    length: PIECES_LEN as u32,
                    fragment: #pyo3_crate_path::impl_::concat::combine_to_array::<PIECES_LEN>(PIECES)
                };
            };
        }
    }
}

enum ConcatenationBuilderElement {
    String(String),
    TokenStream(TokenStream),
}

impl ToTokens for ConcatenationBuilderElement {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Self::String(s) => quote! { #s.as_bytes() }.to_tokens(tokens),
            Self::TokenStream(ts) => ts.to_tokens(tokens),
        }
    }
}

/// Generates a new unique identifier for linking introspection objects together.
///
/// It never needs JSON escaping, so it can be passed as an `id: &str` to the `*_introspection_code`
/// functions.
pub fn new_introspection_id() -> String {
    unique_element_id().to_string()
}

/// The constant other introspection objects use to refer to the object with the given `id`
pub fn introspection_id_const(id: &str) -> TokenStream {
    quote! {
        #[doc(hidden)]
        pub const _PYO3_INTROSPECTION_ID: &'static str = #id;
    }
}

pub fn unique_element_id() -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{:?}", Span::call_site()).hash(&mut hasher); // Distinguishes between call sites
    GLOBAL_COUNTER_FOR_UNIQUE_NAMES
        .fetch_add(1, Ordering::Relaxed)
        .hash(&mut hasher); // If there are multiple elements in the same call site
    hasher.finish()
}

fn escape_json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\x08' => output.push_str("\\b"),
            '\x0C' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c @ '\0'..='\x1F' => {
                write!(output, "\\u{:0>4x}", u32::from(c)).unwrap();
            }
            c => output.push(c),
        }
    }
    output
}
