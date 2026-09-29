use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::ext::IdentExt;
use syn::{Attribute, DataEnum, DataStruct, Error, Generics, Ident};

use super::helper::{StructInfo, field_display_name, state_element_helper};
use super::utils::{Errors, ImplTarget, get_flag_attribute, get_impl_target, reject_remaining_attributes};

pub fn derive_state_element_struct(
    data_struct: DataStruct,
    generics: Generics,
    mut attributes: Vec<Attribute>,
    name: Ident,
) -> syn::Result<TokenStream> {
    let impl_target = get_impl_target(&mut attributes, &generics)?;

    let StructInfo {
        initializers,
        initializers_mut,
        newtype_field,
        ..
    } = state_element_helper(data_struct, attributes, &name)?;

    // Newtypes are displayed like their inner value.
    let (to_element_body, to_element_mut_body) = match newtype_field {
        Some(field) => (
            quote!(korangar_interface::element::StateElement::to_element(self_path.#field(), name)),
            quote!(korangar_interface::element::StateElement::to_element_mut(self_path.#field(), name)),
        ),
        None => (
            quote! {
                use korangar_interface::prelude::*;

                collapsible! {
                    text: name,
                    children: (#(#initializers,)*),
                }
            },
            quote! {
                use korangar_interface::prelude::*;

                collapsible! {
                    text: name,
                    children: (#(#initializers_mut,)*),
                }
            },
        ),
    };

    Ok(state_element_impl(
        impl_target,
        &name,
        TokenStream::new(),
        to_element_body,
        to_element_mut_body,
    ))
}

/// Generate the implementation of [`StateElement`] with the given function
/// bodies. `helper_items` are emitted next to the implementation, so they can
/// be used by both functions.
fn state_element_impl(
    impl_target: ImplTarget,
    name: &Ident,
    helper_items: TokenStream,
    to_element_body: TokenStream,
    to_element_mut_body: TokenStream,
) -> TokenStream {
    let ImplTarget {
        impl_generics,
        type_generics,
        where_clause,
        app,
    } = impl_target;

    let implementation = quote! {
        impl #impl_generics korangar_interface::element::StateElement<#app> for #name #type_generics #where_clause {
            type LayoutInfoMut = impl std::any::Any;
            type ReturnMut<P>
                = impl korangar_interface::element::Element<#app, LayoutInfo = Self::LayoutInfoMut>
            where
                P: rust_state::Path<#app, Self>;
            type LayoutInfo = impl std::any::Any;
            type Return<P>
                = impl korangar_interface::element::Element<#app, LayoutInfo = Self::LayoutInfo>
            where
                P: rust_state::Path<#app, Self>;

            fn to_element<P>(self_path: P, name: String) -> Self::Return<P>
                where P: rust_state::Path<#app, Self>
            {
                #to_element_body
            }

            fn to_element_mut<P>(self_path: P, name: String) -> Self::ReturnMut<P>
                where P: rust_state::Path<#app, Self>
            {
                #to_element_mut_body
            }
        }
    };

    match helper_items.is_empty() {
        true => implementation,
        // Scope the helper items, so they don't collide with anything else in
        // the module.
        false => quote! {
            const _: () = {
                #helper_items
                #implementation
            };
        },
    }
}

/// Derive [`StateElement`] for an enum.
///
/// - Variants without (visible) fields are displayed as `name` next to the name
///   of the active variant.
/// - Variants with visible fields are displayed as a collapsible titled `name:
///   Variant`, containing the elements of all fields. Fields can be hidden with
///   `#[hidden_element]` and renamed with `#[name("...")]`, just like struct
///   fields. Every visible field type needs to implement [`StateElement`].
///
/// Generic enums are not supported.
///
/// Like for structs, `#[impl_for(MyApplication)]` can be added to the enum to
/// implement [`StateElement`] only for `MyApplication` instead of any
/// application.
///
/// # Compile time considerations
///
/// Some enums have a *lot* of variants (e.g. `EffectId` has more than a
/// thousand), so the generated code is structured to keep type checking cheap.
/// A previous version built one `split! { text!, field! }` per variant inline
/// in `to_element` and stored them in a struct with one generic parameter per
/// variant. That version took hours to type check `EffectId`, and it got
/// drastically slower on newer nightlies. There were two reasons:
///
/// 1. The component macros call `korangar_interface::theme::theme()` without a
///    turbofish, so every theme selector introduces a fresh inference variable
///    for `App`. None of the component types mention `App`, so those variables
///    are only unified with the real `App` when the final return value is
///    checked. Until then, all of their obligations stay pending, and rustc
///    re-processes the pending set at every method call. The cost is quadratic
///    in the size of the function body. TAIT is *not* the problem: a plain `->
///    impl Element<App>` function behaves the same.
/// 2. Even with `App` resolved early, a struct with over a thousand generic
///    parameters (and matching where clauses) is very expensive on its own.
///
/// The generated code avoids both:
///
/// - All variants without visible fields share a *single* element that uses a
///   selector to display the name of the active variant. The cost of those
///   variants therefore doesn't depend on how many there are.
/// - Every element is passed through `__pin::<App, _>(...)` right where it is
///   built. This resolves the `App` inference variables immediately, so the set
///   of pending obligations stays small. **Never build many elements in one
///   function body without pinning `App`.**
///
/// Note that the elements can't be built in separate helper functions
/// returning `impl Element<App>`, even though that would isolate their type
/// checking even better. [`StateElement::LayoutInfo`] is not generic over the
/// path type `P`, but the layout info of an opaque type returned from a
/// function generic over `P` is considered to depend on `P` (and precise
/// capturing can't exclude type parameters yet). Building the elements inline
/// keeps their concrete (P-independent) layout info visible.
///
/// # Restriction
///
/// Each variant *with* visible fields still adds its element inline, one
/// generic parameter to `Inner`, and one variant to `InnerLayoutInfo`. This is
/// fine for the handful of data variants that exist right now, but an enum with
/// hundreds of data variants would run into the problems described above
/// again (large function body, many generic parameters).
///
/// Possible solutions if that ever becomes necessary:
///
/// - Wrap each data variant element in
///   [`ErasedElement::new`](korangar_interface::element::ErasedElement::new)
///   and store it as an [`ElementBox`](korangar_interface::element::ElementBox)
///   (e.g. in a `Vec` or array indexed by the variant). The layout info of an
///   erased element is `()`, so this also works from helper functions generic
///   over `P`, and `Inner` has a fixed number of generic parameters. The cost
///   is dynamic dispatch and an allocation per variant.
/// - Group data variants that produce the same element type (e.g. same field
///   types in the same order) and store each group in an array, so the number
///   of generic parameters depends on the number of distinct shapes rather than
///   the number of variants.
pub fn derive_state_element_enum(
    data_enum: DataEnum,
    generics: Generics,
    mut attributes: Vec<Attribute>,
    name: Ident,
) -> syn::Result<TokenStream> {
    if !generics.params.is_empty() {
        return Err(Error::new_spanned(
            generics,
            "StateElement can not be derived for generic enums",
        ));
    }

    let mut errors = Errors::default();

    let impl_target = errors.collect(get_impl_target(&mut attributes, &generics));
    reject_remaining_attributes(&attributes, &mut errors);
    let variants = collect_enum_variants(data_enum, &name, &mut errors);

    errors.finish()?;

    let impl_target = impl_target.expect("errors are returned above");

    let helper_items = enum_helper_items(&name, &variants);
    let to_element_body = enum_element_body(&impl_target.app, &variants, false);
    let to_element_mut_body = enum_element_body(&impl_target.app, &variants, true);

    Ok(state_element_impl(
        impl_target,
        &name,
        helper_items,
        to_element_body,
        to_element_mut_body,
    ))
}

/// A visible field of an enum variant.
struct EnumVariantField {
    /// Type of the field.
    ty: syn::Type,
    /// Name displayed in the interface.
    display_name: String,
    /// Pattern that matches the variant and binds the field to `value`.
    pattern: TokenStream,
    /// Name of the generated path type that follows the enum to this field.
    path_type: Ident,
}

struct EnumVariant {
    ident: Ident,
    /// Pattern that matches the variant, ignoring all fields.
    matcher: TokenStream,
    /// Visible fields. If empty, the variant is displayed like a unit variant.
    fields: Vec<EnumVariantField>,
}

/// Collect the variants of an enum. Errors are added to `errors`, so all
/// variants are checked before returning.
fn collect_enum_variants(data_enum: DataEnum, name: &Ident, errors: &mut Errors) -> Vec<EnumVariant> {
    data_enum
        .variants
        .into_iter()
        .map(|variant| {
            reject_remaining_attributes(&variant.attrs, errors);

            let variant_ident = variant.ident;

            let matcher = match variant.fields {
                syn::Fields::Named(..) => quote!({ .. }),
                syn::Fields::Unnamed(..) => quote!((..)),
                syn::Fields::Unit => quote!(),
            };

            let fields = variant
                .fields
                .into_iter()
                .enumerate()
                .filter_map(|(index, mut field)| {
                    errors
                        .collect(enum_variant_field(&mut field, index, name, &variant_ident))
                        .flatten()
                })
                .collect();

            EnumVariant {
                ident: variant_ident,
                matcher,
                fields,
            }
        })
        .collect()
}

/// Collect a field of an enum variant. Returns `None` if the field is hidden.
fn enum_variant_field(field: &mut syn::Field, index: usize, name: &Ident, variant_ident: &Ident) -> syn::Result<Option<EnumVariantField>> {
    let mut errors = Errors::default();

    let result = match errors.collect(get_flag_attribute(&mut field.attrs, "hidden_element")) {
        Some(false) => {
            let (fallback_name, pattern) = match &field.ident {
                Some(field_ident) => (
                    field_ident.unraw().to_string(),
                    quote!(#name::#variant_ident { #field_ident: value, .. }),
                ),
                None => {
                    let skipped = (0..index).map(|_| quote!(_));
                    (index.to_string(), quote!(#name::#variant_ident(#(#skipped,)* value, ..)))
                }
            };

            errors.collect(field_display_name(field, &fallback_name)).map(|display_name| {
                let path_type = Ident::new(&format!("__Path{variant_ident}{index}"), Span::mixed_site());

                EnumVariantField {
                    ty: field.ty.clone(),
                    display_name,
                    pattern,
                    path_type,
                }
            })
        }
        _ => None,
    };

    reject_remaining_attributes(&field.attrs, &mut errors);
    errors.finish().map(|_| result)
}

/// Name of the field of `Inner` (and the local variable) holding the element
/// of a data variant.
fn data_element_field(variant: &EnumVariant) -> Ident {
    Ident::new(&format!("{}_element", variant.ident), Span::mixed_site())
}

/// Generate the helper items used by both `to_element` and `to_element_mut`
/// (paths, selector, `__pin`, `Inner`). They are emitted once next to the
/// implementation rather than in each function body, since the selector alone
/// has one match arm per variant.
///
/// See [`derive_state_element_enum`] for why the code is structured the way it
/// is.
///
/// The helper items have their own generic `App` parameter, so they work for
/// any application the trait is implemented for.
fn enum_helper_items(name: &Ident, variants: &[EnumVariant]) -> TokenStream {
    // Selector that returns the name of the active variant.
    let all_variant_idents = variants.iter().map(|variant| &variant.ident).collect::<Vec<_>>();
    let all_variant_matchers = variants.iter().map(|variant| &variant.matcher).collect::<Vec<_>>();
    let all_variant_strings = variants.iter().map(|variant| variant.ident.to_string()).collect::<Vec<_>>();

    let data_variants = variants.iter().filter(|variant| !variant.fields.is_empty()).collect::<Vec<_>>();

    let data_variant_idents = data_variants.iter().map(|variant| &variant.ident).collect::<Vec<_>>();
    let data_variant_matchers = data_variants.iter().map(|variant| &variant.matcher).collect::<Vec<_>>();
    let data_generics = data_variants
        .iter()
        .map(|variant| Ident::new(&format!("__{}", variant.ident), Span::mixed_site()))
        .collect::<Vec<_>>();
    let data_element_fields = data_variants.iter().map(|variant| data_element_field(variant)).collect::<Vec<_>>();
    // Store index 0 is used by the simple element.
    let data_store_indices = (1..=data_variants.len() as u64).collect::<Vec<_>>();

    // Paths from the enum to the fields of the data variants.
    let field_paths = data_variants.iter().flat_map(|variant| &variant.fields).map(|field| {
        let EnumVariantField {
            ty, pattern, path_type, ..
        } = field;

        quote! {
            struct #path_type<P> {
                path: P,
            }

            impl<P: Copy> Clone for #path_type<P> {
                fn clone(&self) -> Self {
                    *self
                }
            }

            impl<P: Copy> Copy for #path_type<P> {}

            impl<App, P> rust_state::Selector<App, #ty, false> for #path_type<P>
            where
                App: korangar_interface::application::Application,
                P: rust_state::Path<App, #name>,
            {
                fn select<'a>(&'a self, state: &'a App) -> Option<&'a #ty> {
                    <Self as rust_state::Path<App, #ty, false>>::follow(self, state)
                }
            }

            impl<App, P> rust_state::Path<App, #ty, false> for #path_type<P>
            where
                App: korangar_interface::application::Application,
                P: rust_state::Path<App, #name>,
            {
                #[allow(unreachable_patterns)]
                fn follow<'a>(&self, state: &'a App) -> Option<&'a #ty> {
                    match self.path.follow(state)? {
                        #pattern => Some(value),
                        _ => None,
                    }
                }

                #[allow(unreachable_patterns)]
                fn follow_mut<'a>(&self, state: &'a mut App) -> Option<&'a mut #ty> {
                    match self.path.follow_mut(state)? {
                        #pattern => Some(value),
                        _ => None,
                    }
                }
            }
        }
    });

    quote! {
        struct VariantName<P>(P);

        impl<App, P> rust_state::Selector<App, &'static str> for VariantName<P>
        where
            App: korangar_interface::application::Application,
            P: rust_state::Path<App, #name>,
        {
            #[allow(unreachable_code)]
            fn select<'a>(&'a self, state: &'a App) -> Option<&'a &'static str> {
                Some(match *rust_state::PathExt::follow_safe(&self.0, state) {
                    #( #name::#all_variant_idents #all_variant_matchers => &#all_variant_strings, )*
                })
            }
        }

        #(#field_paths)*

        /// Used to resolve `App` for each element right away. See
        /// `derive_state_element_enum` for why this is important.
        #[inline(always)]
        fn __pin<App, E>(element: E) -> E
        where
            App: korangar_interface::application::Application,
            E: korangar_interface::element::Element<App>,
        {
            element
        }

        enum InnerLayoutInfo<Simple, #(#data_generics),*> {
            Simple(Simple),
            #( #data_variant_idents(#data_generics), )*
        }

        struct Inner<P, Simple, #(#data_generics),*> {
            path: P,
            /// Element for all variants without visible fields.
            simple_element: Simple,
            #(
                #[allow(non_snake_case)]
                #data_element_fields: #data_generics,
            )*
        }

        impl<App, P, Simple, #(#data_generics),*> korangar_interface::element::Element<App> for Inner<P, Simple, #(#data_generics),*>
        where
            App: korangar_interface::application::Application,
            P: rust_state::Path<App, #name>,
            Simple: korangar_interface::element::Element<App>,
            #(#data_generics: korangar_interface::element::Element<App>,)*
        {
            type LayoutInfo = InnerLayoutInfo<Simple::LayoutInfo, #(#data_generics::LayoutInfo),*>;

            #[allow(unreachable_patterns)]
            fn create_layout_info(
                &mut self,
                state: &rust_state::State<App>,
                mut store: korangar_interface::element::store::ElementStoreMut,
                resolvers: &mut dyn korangar_interface::layout::Resolvers<App>,
            ) -> Self::LayoutInfo {
                // Every element gets its own child store so element state is not
                // shared between variants.
                match *state.get(&self.path) {
                    #(
                        #name::#data_variant_idents #data_variant_matchers => InnerLayoutInfo::#data_variant_idents(
                            self.#data_element_fields.create_layout_info(state, store.child_store(#data_store_indices), resolvers),
                        ),
                    )*
                    _ => InnerLayoutInfo::Simple(self.simple_element.create_layout_info(state, store.child_store(0), resolvers)),
                }
            }

            fn lay_out<'a>(
                &'a self,
                state: &'a rust_state::State<App>,
                store: korangar_interface::element::store::ElementStore<'a>,
                layout_info: &'a Self::LayoutInfo,
                layout: &mut korangar_interface::layout::WindowLayout<'a, App>,
            ) {
                match layout_info {
                    InnerLayoutInfo::Simple(layout_info) => self.simple_element.lay_out(state, store.child_store(0), layout_info, layout),
                    #(
                        InnerLayoutInfo::#data_variant_idents(layout_info) => {
                            self.#data_element_fields.lay_out(state, store.child_store(#data_store_indices), layout_info, layout)
                        }
                    )*
                }
            }
        }

    }
}

/// Generate the body of `to_element` or `to_element_mut`.
///
/// `app` is the application type the trait is implemented for. It is only used
/// here, the helper items from [`enum_helper_items`] are generic over `App`.
fn enum_element_body(app: &TokenStream, variants: &[EnumVariant], mutable: bool) -> TokenStream {
    let to_element = match mutable {
        true => quote!(to_element_mut),
        false => quote!(to_element),
    };

    let data_variants = variants.iter().filter(|variant| !variant.fields.is_empty()).collect::<Vec<_>>();
    let data_element_fields = data_variants.iter().map(|variant| data_element_field(variant)).collect::<Vec<_>>();

    // One element per data variant.
    let data_elements = data_variants.iter().map(|variant| {
        let variant_string = variant.ident.to_string();
        let field_types = variant.fields.iter().map(|field| &field.ty);
        let field_display_names = variant.fields.iter().map(|field| &field.display_name);
        let field_path_types = variant.fields.iter().map(|field| &field.path_type);

        quote! {
            __pin::<#app, _>(collapsible! {
                text: format!("{name}: {}", #variant_string),
                children: (
                    #(
                        // The field path is only valid while this variant is
                        // active. That's fine since `Inner` only creates the
                        // layout for the element of the active variant.
                        <#field_types as korangar_interface::element::StateElement<#app>>::#to_element(
                            rust_state::ManuallyAssertExt::<#app, #field_types>::manually_asserted(#field_path_types { path: self_path }),
                            #field_display_names.to_string(),
                        ),
                    )*
                ),
            })
        }
    });

    quote! {
        use korangar_interface::prelude::*;

        // Build the data variant elements first, so `name` can be moved into the
        // simple element.
        #(
            #[allow(non_snake_case)]
            let #data_element_fields = #data_elements;
        )*

        let simple_element = __pin::<#app, _>(split! {
            children: (
                text! {
                    text: name,
                },
                field! {
                    text: VariantName(self_path),
                },
            ),
        });

        Inner {
            path: self_path,
            simple_element,
            #( #data_element_fields, )*
        }
    }
}
