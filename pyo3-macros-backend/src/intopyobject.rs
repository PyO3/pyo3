use crate::attributes::{IntoPyWithAttribute, RenamingRule};
use crate::derive_attributes::{ContainerAttributes, FieldAttributes};
#[cfg(feature = "experimental-inspect")]
use crate::py_expr::PyExpr;
use crate::utils::{self, Ctx, apply_renaming_rule};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::ext::IdentExt;
use syn::spanned::Spanned as _;
use syn::{DataEnum, DeriveInput, Fields, Ident, Index, Result, parse_quote};

struct ItemOption(Option<syn::Lit>);

enum IntoPyObjectTypes {
    Transparent(syn::Type),
    Opaque {
        target: TokenStream,
        output: TokenStream,
        error: TokenStream,
    },
}

struct IntoPyObjectImpl {
    types: IntoPyObjectTypes,
    body: TokenStream,
}

struct NamedStructField<'a> {
    ident: &'a syn::Ident,
    field: &'a syn::Field,
    item: Option<ItemOption>,
    into_py_with: Option<IntoPyWithAttribute>,
}

struct TupleStructField<'a> {
    field: &'a syn::Field,
    into_py_with: Option<IntoPyWithAttribute>,
}

/// Parent type of a container
///
/// When building `Container`, the behaviour of `syn::Fields` depend on this context
enum ContainerParentType {
    /// The current container is an enum variant
    Enum,
    /// The current container is a struct field
    Struct,
}

/// Container Style
///
/// Covers Structs, Tuplestructs and corresponding Newtypes.
enum ContainerType<'a> {
    /// Struct Container, e.g. `struct Foo { a: String }`
    ///
    /// Variant contains the list of field identifiers and the corresponding extraction call.
    Struct(Vec<NamedStructField<'a>>),
    /// Newtype struct container, e.g. `#[transparent] struct Foo { a: String }`
    ///
    /// The field specified by the identifier is extracted directly from the object.
    StructNewtype(&'a syn::Field),
    /// Tuple struct, e.g. `struct Foo(String)`.
    ///
    /// Variant contains a list of conversion methods for each of the fields that are directly
    ///  extracted from the tuple.
    Tuple(Vec<TupleStructField<'a>>),
    /// Tuple newtype, e.g. `#[transparent] struct Foo(String)`
    ///
    /// The wrapped field is directly extracted from the object.
    TupleNewtype(&'a syn::Field),
    /// Unit variant for enums
    ///
    /// This is NOT used as a "type" for unit struct `struct Foo;` like how `syn::DataStruct` uses `syn::Fields::Unit`,
    /// for which deriving `IntoPyObject` is not supported.
    Unit,
}

/// Data container
///
/// Either describes a struct or an enum variant.
struct Container<'a, const REF: bool> {
    path: syn::Path,
    receiver: Option<Ident>,
    ty: ContainerType<'a>,
    rename_rule: Option<RenamingRule>,
}

/// Construct a container based on fields, identifier and attributes.
impl<'a, const REF: bool> Container<'a, REF> {
    ///
    /// Fails if the variant has no fields or incompatible attributes.
    fn new(
        parent_type: ContainerParentType,
        receiver: Option<Ident>,
        fields: &'a Fields,
        path: syn::Path,
        options: ContainerAttributes,
    ) -> Result<Self> {
        let style = match fields {
            Fields::Unnamed(unnamed) if !unnamed.unnamed.is_empty() => {
                ensure_spanned!(
                    options.rename_all.is_none(),
                    options.rename_all.span() => "`rename_all` is useless on tuple structs and variants."
                );
                let mut tuple_fields = unnamed
                    .unnamed
                    .iter()
                    .map(|field| {
                        let attrs = FieldAttributes::from_attrs(&field.attrs)?;
                        ensure_spanned!(
                            attrs.getter.is_none(),
                            attrs.getter.unwrap().span() => "`item` and `attribute` are not permitted on tuple struct elements."
                        );
                        Ok(TupleStructField {
                            field,
                            into_py_with: attrs.into_py_with,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                if tuple_fields.len() == 1 {
                    // Always treat a 1-length tuple struct as "transparent", even without the
                    // explicit annotation.
                    let TupleStructField {
                        field,
                        into_py_with,
                    } = tuple_fields.pop().unwrap();
                    ensure_spanned!(
                        into_py_with.is_none(),
                        into_py_with.span() => "`into_py_with` is not permitted on `transparent` structs"
                    );
                    ContainerType::TupleNewtype(field)
                } else if options.transparent.is_some() {
                    bail_spanned!(
                        fields.span() => "transparent structs and variants can only have 1 field"
                    );
                } else {
                    ContainerType::Tuple(tuple_fields)
                }
            }
            Fields::Named(named) if !named.named.is_empty() => {
                if options.transparent.is_some() {
                    ensure_spanned!(
                        named.named.iter().count() == 1,
                        fields.span() => "transparent structs and variants can only have 1 field"
                    );

                    let field = named.named.iter().next().unwrap();
                    let attrs = FieldAttributes::from_attrs(&field.attrs)?;
                    ensure_spanned!(
                        attrs.getter.is_none(),
                        attrs.getter.unwrap().span() => "`transparent` structs may not have `item` nor `attribute` for the inner field"
                    );
                    ensure_spanned!(
                        options.rename_all.is_none(),
                        options.rename_all.span() => "`rename_all` is not permitted on `transparent` structs and variants"
                    );
                    ensure_spanned!(
                        attrs.into_py_with.is_none(),
                        attrs.into_py_with.span() => "`into_py_with` is not permitted on `transparent` structs or variants"
                    );
                    ContainerType::StructNewtype(field)
                } else {
                    let struct_fields = named
                        .named
                        .iter()
                        .map(|field| {
                            let ident = field
                                .ident
                                .as_ref()
                                .expect("Named fields should have identifiers");

                            let attrs = FieldAttributes::from_attrs(&field.attrs)?;

                            Ok(NamedStructField {
                                ident,
                                field,
                                item: attrs.getter.and_then(|getter| match getter {
                                    crate::derive_attributes::FieldGetter::GetItem(_, lit) => {
                                        Some(ItemOption(lit))
                                    }
                                    crate::derive_attributes::FieldGetter::GetAttr(_, _) => None,
                                }),
                                into_py_with: attrs.into_py_with,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    ContainerType::Struct(struct_fields)
                }
            }
            Fields::Unit if matches!(parent_type, ContainerParentType::Enum) => {
                ensure_spanned!(
                    options.transparent.is_none(),
                    fields.span() => "No field to convert for `transparent`"
                );
                ensure_spanned!(
                    options.unit_as_str.is_some(),
                    fields.span() => "Unit enum variants are not derivable as empty structs; \
                        Use `#[pyo3(unit_as_str)]` to convert them to literal strings"
                );
                ContainerType::Unit
            }
            Fields::Unnamed(_) if matches!(parent_type, ContainerParentType::Enum) => {
                bail_spanned!(fields.span() => "cannot derive `IntoPyObject` for `()` enum branch");
            }
            Fields::Named(_) if matches!(parent_type, ContainerParentType::Enum) => {
                bail_spanned!(fields.span() => "cannot derive `IntoPyObject` for `{}` enum branch");
            }
            _ => {
                bail_spanned!(fields.span() => "cannot derive `IntoPyObject` for empty struct");
            }
        };

        let v = Container {
            path,
            receiver,
            ty: style,
            rename_rule: options.rename_all.map(|v| v.value.rule),
        };
        Ok(v)
    }

    fn match_pattern(&self) -> TokenStream {
        let path = &self.path;
        let pattern = match &self.ty {
            ContainerType::Struct(fields) => fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let ident = f.ident;
                    let new_ident = format_ident!("arg{i}");
                    quote! {#ident: #new_ident,}
                })
                .collect::<TokenStream>(),
            ContainerType::StructNewtype(field) => {
                let ident = field.ident.as_ref().unwrap();
                quote!(#ident: arg0)
            }
            ContainerType::Tuple(fields) => {
                let i = (0..fields.len()).map(Index::from);
                let idents = (0..fields.len()).map(|i| format_ident!("arg{i}"));
                quote! { #(#i: #idents,)* }
            }
            ContainerType::TupleNewtype(_) => quote!(0: arg0),
            ContainerType::Unit => quote!(),
        };

        quote! { #path{ #pattern } }
    }

    /// Build derivation body for a struct.
    fn build(&self, ctx: &Ctx) -> IntoPyObjectImpl {
        match &self.ty {
            ContainerType::StructNewtype(field) | ContainerType::TupleNewtype(field) => {
                self.build_newtype_struct(field, ctx)
            }
            ContainerType::Tuple(fields) => self.build_tuple_struct(fields, ctx),
            ContainerType::Struct(fields) => self.build_struct(fields, ctx),
            ContainerType::Unit => self.build_unit(ctx),
        }
    }

    fn build_newtype_struct(&self, field: &syn::Field, ctx: &Ctx) -> IntoPyObjectImpl {
        let Ctx { pyo3_path, .. } = ctx;
        let ty = &field.ty;

        let unpack = self
            .receiver
            .as_ref()
            .map(|i| {
                let pattern = self.match_pattern();
                quote! { let #pattern = #i;}
            })
            .unwrap_or_default();

        IntoPyObjectImpl {
            types: IntoPyObjectTypes::Transparent(ty.clone()),
            body: quote_spanned! { ty.span() =>
                #unpack
                #pyo3_path::conversion::IntoPyObject::into_pyobject(arg0, py)
            },
        }
    }

    fn build_struct(&self, fields: &[NamedStructField<'_>], ctx: &Ctx) -> IntoPyObjectImpl {
        let Ctx { pyo3_path, .. } = ctx;

        let unpack = self
            .receiver
            .as_ref()
            .map(|i| {
                let pattern = self.match_pattern();
                quote! { let #pattern = #i;}
            })
            .unwrap_or_default();

        let setter = fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let key = match f.item.as_ref().and_then(|item| item.0.as_ref()) {
                    Some(syn::Lit::Str(key)) => quote!(#pyo3_path::intern!(py, #key)),
                    Some(key) => quote!(#key),
                    None => {
                        let name = f.ident.unraw().to_string();
                        let name = self
                            .rename_rule
                            .map(|rule| utils::apply_renaming_rule(rule, &name))
                            .unwrap_or(name);
                        quote!(#pyo3_path::intern!(py, #name))
                    }
                };
                let value = Ident::new(&format!("arg{i}"), f.field.ty.span());

                if let Some(expr_path) = f.into_py_with.as_ref().map(|i|&i.value) {
                    let cow = if REF {
                        quote!(#pyo3_path::impl_::alloc::borrow::Cow::Borrowed(#value))
                    } else {
                        quote!(#pyo3_path::impl_::alloc::borrow::Cow::Owned(#value))
                    };
                    quote! {
                        let into_py_with: fn(#pyo3_path::impl_::alloc::borrow::Cow<'_, _>, #pyo3_path::Python<'py>) -> #pyo3_path::PyResult<#pyo3_path::Bound<'py, #pyo3_path::PyAny>> = #expr_path;
                        #pyo3_path::types::PyDictMethods::set_item(&dict, #key, into_py_with(#cow, py)?)?;
                    }
                } else {
                    quote! {
                        #pyo3_path::types::PyDictMethods::set_item(&dict, #key, #value)?;
                    }
                }
            })
            .collect::<TokenStream>();

        IntoPyObjectImpl {
            types: IntoPyObjectTypes::Opaque {
                target: quote!(#pyo3_path::types::PyDict),
                output: quote!(#pyo3_path::Bound<'py, Self::Target>),
                error: quote!(#pyo3_path::PyErr),
            },
            body: quote! {
                #unpack
                let dict = #pyo3_path::types::PyDict::new(py);
                #setter
                ::core::result::Result::Ok::<_, Self::Error>(dict)
            },
        }
    }

    fn build_tuple_struct(&self, fields: &[TupleStructField<'_>], ctx: &Ctx) -> IntoPyObjectImpl {
        let Ctx { pyo3_path, .. } = ctx;

        let unpack = self
            .receiver
            .as_ref()
            .map(|i| {
                let pattern = self.match_pattern();
                quote! { let #pattern = #i;}
            })
            .unwrap_or_default();

        let setter = fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let ty = &f.field.ty;
                let value = Ident::new(&format!("arg{i}"), f.field.ty.span());

                if let Some(expr_path) = f.into_py_with.as_ref().map(|i|&i.value) {
                    let cow = if REF {
                        quote!(#pyo3_path::impl_::alloc::borrow::Cow::Borrowed(#value))
                    } else {
                        quote!(#pyo3_path::impl_::alloc::borrow::Cow::Owned(#value))
                    };
                    quote_spanned! { ty.span() =>
                        {
                            let into_py_with: fn(#pyo3_path::impl_::alloc::borrow::Cow<'_, _>, #pyo3_path::Python<'py>) -> #pyo3_path::PyResult<#pyo3_path::Bound<'py, #pyo3_path::PyAny>> = #expr_path;
                            into_py_with(#cow, py)?
                        },
                    }
                } else {
                    quote_spanned! { ty.span() =>
                        #pyo3_path::conversion::IntoPyObject::into_pyobject(#value, py)
                            .map(#pyo3_path::BoundObject::into_any)
                            .map(#pyo3_path::BoundObject::into_bound)?,
                    }
                }
            })
            .collect::<TokenStream>();

        IntoPyObjectImpl {
            types: IntoPyObjectTypes::Opaque {
                target: quote!(#pyo3_path::types::PyTuple),
                output: quote!(#pyo3_path::Bound<'py, Self::Target>),
                error: quote!(#pyo3_path::PyErr),
            },
            body: quote! {
                #unpack
                #pyo3_path::types::PyTuple::new(py, [#setter])
            },
        }
    }

    fn build_unit(&self, ctx: &Ctx) -> IntoPyObjectImpl {
        let Ctx { pyo3_path, .. } = ctx;

        let variant_name = self.path.segments.last().unwrap().ident.to_string();

        let variant_name = self
            .rename_rule
            .map(|rule| apply_renaming_rule(rule, &variant_name))
            .unwrap_or(variant_name);

        IntoPyObjectImpl {
            types: IntoPyObjectTypes::Opaque {
                target: quote!(#pyo3_path::types::PyString),
                output: quote!(#pyo3_path::Bound<'py, Self::Target>),
                error: quote!(#pyo3_path::PyErr),
            },
            body: quote! {
                ::core::result::Result::Ok::<_, #pyo3_path::PyErr>(#pyo3_path::types::PyString::new(py, #variant_name))
            },
        }
    }

    #[cfg(feature = "experimental-inspect")]
    fn output_type(&self) -> PyExpr {
        match &self.ty {
            ContainerType::StructNewtype(field) | ContainerType::TupleNewtype(field) => {
                Self::field_output_type(&None, &field.ty)
            }
            ContainerType::Tuple(tups) => PyExpr::subscript(
                PyExpr::builtin("tuple"),
                PyExpr::tuple(tups.iter().map(
                    |TupleStructField {
                         into_py_with,
                         field,
                     }| { Self::field_output_type(into_py_with, &field.ty) },
                )),
            ),
            ContainerType::Struct(fields) => {
                // TODO: use a TypedDict?
                let key_type = fields
                    .iter()
                    .map(|f| Self::field_key_type(&f.item))
                    .reduce(PyExpr::union)
                    .expect("Structs have at least one field");
                let value_type = fields
                    .iter()
                    .map(|f| Self::field_output_type(&f.into_py_with, &f.field.ty))
                    .reduce(PyExpr::union)
                    .expect("Structs have at least one field");
                PyExpr::subscript(
                    PyExpr::builtin("dict"),
                    PyExpr::tuple([key_type, value_type]),
                )
            }
            ContainerType::Unit => PyExpr::builtin("str"),
        }
    }

    #[cfg(feature = "experimental-inspect")]
    fn field_key_type(item: &Option<ItemOption>) -> PyExpr {
        match item.as_ref().and_then(|item| item.0.as_ref()) {
            None | Some(syn::Lit::Str(_) | syn::Lit::Char(_) | syn::Lit::CStr(_)) => {
                PyExpr::builtin("str")
            }
            Some(syn::Lit::Int(_) | syn::Lit::Byte(_)) => PyExpr::builtin("int"),
            Some(syn::Lit::Float(_)) => PyExpr::builtin("float"),
            Some(syn::Lit::Bool(_)) => PyExpr::builtin("bool"),
            Some(syn::Lit::ByteStr(_)) => PyExpr::builtin("bytes"),
            Some(_) => PyExpr::module_attr("_typeshed", "Incomplete"),
        }
    }

    #[cfg(feature = "experimental-inspect")]
    fn field_output_type(into_py_with: &Option<IntoPyWithAttribute>, ty: &syn::Type) -> PyExpr {
        if into_py_with.is_some() {
            // We don't know what into_py_with is doing
            PyExpr::module_attr("_typeshed", "Incomplete")
        } else if REF {
            PyExpr::from_into_py_object(parse_quote!(&#ty), None)
        } else {
            PyExpr::from_into_py_object(ty.clone(), None)
        }
    }
}

/// Describes derivation input of an enum.
struct Enum<'a, const REF: bool> {
    variants: Vec<Container<'a, REF>>,
}

impl<'a, const REF: bool> Enum<'a, REF> {
    /// Construct a new enum representation.
    ///
    /// `data_enum` is the `syn` representation of the input enum, `ident` is the
    /// `Identifier` of the enum.
    fn new(
        data_enum: &'a DataEnum,
        ident: &'a Ident,
        options: ContainerAttributes,
    ) -> Result<Self> {
        ensure_spanned!(
            !data_enum.variants.is_empty(),
            ident.span() => "cannot derive `IntoPyObject` for empty enum"
        );
        let variants = data_enum
            .variants
            .iter()
            .map(|variant| {
                let mut attrs = ContainerAttributes::from_attrs(&variant.attrs)?;
                if let Some(rename_all) = &options.rename_all {
                    ensure_spanned!(
                        attrs.rename_all.is_none(),
                        attrs.rename_all.span() => "Useless variant `rename_all` - enum is already annotated with `rename_all`"
                    );
                    attrs.rename_all = Some(rename_all.clone());
                }
                if let Some(unit_as_str) = &options.unit_as_str {
                    ensure_spanned!(
                        attrs.unit_as_str.is_none(),
                        attrs.unit_as_str.span() => "Useless variant `unit_as_str` - enum is already annotated with `unit_as_str`"
                    );
                    attrs.unit_as_str = Some(*unit_as_str);
                }
                let var_ident = &variant.ident;

                Container::new(
                    ContainerParentType::Enum,
                    None,
                    &variant.fields,
                    parse_quote!(#ident::#var_ident),
                    attrs,
                )
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(Enum { variants })
    }

    /// Build derivation body for enums.
    fn build(&self, ctx: &Ctx) -> IntoPyObjectImpl {
        let Ctx { pyo3_path, .. } = ctx;

        let variants = self
            .variants
            .iter()
            .map(|v| {
                let IntoPyObjectImpl { body, .. } = v.build(ctx);
                let pattern = v.match_pattern();
                quote! {
                    #pattern => {
                        {#body}
                            .map(#pyo3_path::BoundObject::into_any)
                            .map(#pyo3_path::BoundObject::into_bound)
                            .map_err(::core::convert::Into::<#pyo3_path::PyErr>::into)
                    }
                }
            })
            .collect::<TokenStream>();

        IntoPyObjectImpl {
            types: IntoPyObjectTypes::Opaque {
                target: quote!(#pyo3_path::types::PyAny),
                output: quote!(#pyo3_path::Bound<'py, <Self as #pyo3_path::conversion::IntoPyObject<'py>>::Target>),
                error: quote!(#pyo3_path::PyErr),
            },
            body: quote! {
                match self {
                    #variants
                }
            },
        }
    }

    #[cfg(feature = "experimental-inspect")]
    fn output_type(&self) -> PyExpr {
        self.variants
            .iter()
            .map(|var| var.output_type())
            .reduce(PyExpr::union)
            .expect("Empty enum")
    }
}

// if there is a `'py` lifetime, we treat it as the `Python<'py>` lifetime
fn verify_and_get_lifetime(generics: &syn::Generics) -> Option<&syn::LifetimeParam> {
    let mut lifetimes = generics.lifetimes();
    lifetimes.find(|l| l.lifetime.ident == "py")
}

pub fn build_derive_into_pyobject<const REF: bool>(tokens: &DeriveInput) -> Result<TokenStream> {
    let options = ContainerAttributes::from_attrs(&tokens.attrs)?;
    let ctx = &Ctx::new(&options.krate, None);
    let Ctx { pyo3_path, .. } = &ctx;

    let (_, ty_generics, _) = tokens.generics.split_for_impl();
    let mut trait_generics = tokens.generics.clone();
    if REF {
        trait_generics.params.push(parse_quote!('_a));
    }
    let lt_param = if let Some(lt) = verify_and_get_lifetime(&trait_generics) {
        lt.clone()
    } else {
        trait_generics.params.push(parse_quote!('py));
        parse_quote!('py)
    };
    let (impl_generics, _, where_clause) = trait_generics.split_for_impl();

    let mut where_clause = where_clause.cloned().unwrap_or_else(|| parse_quote!(where));
    for param in trait_generics.type_params() {
        let gen_ident = &param.ident;
        where_clause.predicates.push(if REF {
            parse_quote!(&'_a #gen_ident: #pyo3_path::conversion::IntoPyObject<'py>)
        } else {
            parse_quote!(#gen_ident: #pyo3_path::conversion::IntoPyObject<'py>)
        })
    }

    let IntoPyObjectImpl { types, body } = match &tokens.data {
        syn::Data::Enum(en) => {
            ensure_spanned!(
                options.transparent.is_none(),
                options.transparent.span() => "`transparent` is not supported at top level for enums"
            );
            let en = Enum::<REF>::new(en, &tokens.ident, options.clone())?;
            en.build(ctx)
        }
        syn::Data::Struct(st) => {
            ensure_spanned!(
                options.unit_as_str.is_none(),
                options.unit_as_str.span() => "`unit_as_str` is unsupported for structs"
            );
            let ident = &tokens.ident;
            let st = Container::<REF>::new(
                ContainerParentType::Struct,
                Some(Ident::new("self", Span::call_site())),
                &st.fields,
                parse_quote!(#ident),
                options.clone(),
            )?;
            st.build(ctx)
        }
        syn::Data::Union(_) => bail_spanned!(
            tokens.span() => "#[derive(`IntoPyObject`)] is not supported for unions"
        ),
    };

    let (target, output, error) = match types {
        IntoPyObjectTypes::Transparent(ty) => {
            if REF {
                (
                    quote! { <&'_a #ty as #pyo3_path::IntoPyObject<'py>>::Target },
                    quote! { <&'_a #ty as #pyo3_path::IntoPyObject<'py>>::Output },
                    quote! { <&'_a #ty as #pyo3_path::IntoPyObject<'py>>::Error },
                )
            } else {
                (
                    quote! { <#ty as #pyo3_path::IntoPyObject<'py>>::Target },
                    quote! { <#ty as #pyo3_path::IntoPyObject<'py>>::Output },
                    quote! { <#ty as #pyo3_path::IntoPyObject<'py>>::Error },
                )
            }
        }
        IntoPyObjectTypes::Opaque {
            target,
            output,
            error,
        } => (target, output, error),
    };

    let ident = &tokens.ident;
    let ident = if REF {
        quote! { &'_a #ident}
    } else {
        quote! { #ident }
    };

    #[cfg(feature = "experimental-inspect")]
    let output_type = {
        let pyo3_crate_path = &ctx.pyo3_path;
        let output_type = match &tokens.data {
            syn::Data::Enum(en) => Enum::<REF>::new(en, &tokens.ident, options)?.output_type(),
            syn::Data::Struct(st) => {
                let ident = &tokens.ident;
                Container::<REF>::new(
                    ContainerParentType::Struct,
                    Some(Ident::new("self", Span::call_site())),
                    &st.fields,
                    parse_quote!(#ident),
                    options,
                )?
                .output_type()
            }
            syn::Data::Union(_) => {
                // Not supported at this point
                PyExpr::module_attr("_typeshed", "Incomplete")
            }
        }
        .to_introspection_token_stream(pyo3_crate_path);
        quote! { const OUTPUT_TYPE: #pyo3_path::inspect::PyStaticExpr = #output_type; }
    };
    #[cfg(not(feature = "experimental-inspect"))]
    let output_type = quote! {};

    Ok(quote!(
        #[automatically_derived]
        impl #impl_generics #pyo3_path::conversion::IntoPyObject<#lt_param> for #ident #ty_generics #where_clause {
            type Target = #target;
            type Output = #output;
            type Error = #error;
            #output_type

            fn into_pyobject(self, py: #pyo3_path::Python<#lt_param>) -> ::core::result::Result<
                <Self as #pyo3_path::conversion::IntoPyObject<#lt_param>>::Output,
                <Self as #pyo3_path::conversion::IntoPyObject<#lt_param>>::Error,
            > {
                #body
            }
        }
    ))
}
