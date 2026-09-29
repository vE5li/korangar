use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parse;
use syn::{Attribute, Error, Generics, Type, parse_quote};

/// All attributes handled by the derive macros of this crate.
const KNOWN_ATTRIBUTES: &[&str] = &["name", "hidden_element", "impl_for", "window_title", "window_class"];

/// Collects errors so that all of them can be reported at once, instead of
/// only the first one.
#[derive(Default)]
pub struct Errors(Option<Error>);

impl Errors {
    pub fn push(&mut self, error: Error) {
        match &mut self.0 {
            Some(errors) => errors.combine(error),
            None => self.0 = Some(error),
        }
    }

    /// Collect the error if there is one, otherwise return the value.
    pub fn collect<T>(&mut self, result: syn::Result<T>) -> Option<T> {
        result.map_err(|error| self.push(error)).ok()
    }

    pub fn finish(self) -> syn::Result<()> {
        self.0.map_or(Ok(()), Err)
    }
}

/// Remove the attribute with the given name from `attributes` and return it.
/// Errors if the attribute is specified more than once.
pub fn get_unique_attribute(attributes: &mut Vec<Attribute>, name: &str) -> syn::Result<Option<Attribute>> {
    let mut matching_attributes = attributes.extract_if(.., |attribute| attribute.path().is_ident(name));
    let return_attribute = matching_attributes.next();

    let mut errors = Errors::default();

    for duplicate in matching_attributes {
        errors.push(Error::new_spanned(duplicate, format!("`#[{name}]` may only be specified once")));
    }

    errors.finish().map(|_| return_attribute)
}

/// Remove the attribute with the given name from `attributes` and parse its
/// arguments, e.g. `#[name(arguments)]`.
pub fn parse_unique_attribute<T: Parse>(attributes: &mut Vec<Attribute>, name: &str) -> syn::Result<Option<T>> {
    get_unique_attribute(attributes, name)?
        .map(|attribute| attribute.parse_args())
        .transpose()
}

/// Remove the attribute with the given name from `attributes` and return
/// whether it was present. The attribute may not have any arguments, e.g.
/// `#[name]`.
pub fn get_flag_attribute(attributes: &mut Vec<Attribute>, name: &str) -> syn::Result<bool> {
    match get_unique_attribute(attributes, name)? {
        Some(attribute) => match attribute.meta.require_path_only() {
            Ok(_) => Ok(true),
            Err(_) => Err(Error::new_spanned(
                attribute,
                format!("`#[{name}]` does not take any arguments"),
            )),
        },
        None => Ok(false),
    }
}

/// Report an error for every attribute of this crate that is left in
/// `attributes`. Call this after extracting all attributes that are valid in
/// this position, so misplaced attributes are not silently ignored.
pub fn reject_remaining_attributes(attributes: &[Attribute], errors: &mut Errors) {
    for attribute in attributes {
        if let Some(name) = KNOWN_ATTRIBUTES.iter().find(|name| attribute.path().is_ident(name)) {
            errors.push(Error::new_spanned(
                attribute,
                format!("`#[{name}]` is not supported in this position"),
            ));
        }
    }
}

/// Everything needed to write the header of an implementation for an
/// application.
pub struct ImplTarget {
    pub impl_generics: TokenStream,
    pub type_generics: TokenStream,
    pub where_clause: TokenStream,
    /// The application type to implement for. Either the type specified with
    /// `#[impl_for(...)]`, or a generic `App` parameter that is part of
    /// `impl_generics`.
    pub app: TokenStream,
}

/// Determine the application type to implement a trait for.
///
/// By default, the trait is implemented for any application, using a generic
/// `App` parameter. Adding `#[impl_for(MyApplication)]` to the type instead
/// implements it only for `MyApplication`. This is needed if the elements of
/// any field are only available for a specific application.
pub fn get_impl_target(attributes: &mut Vec<Attribute>, generics: &Generics) -> syn::Result<ImplTarget> {
    let impl_for = parse_unique_attribute::<Type>(attributes, "impl_for")?;

    let (_, type_generics, _) = generics.split_for_impl();
    let type_generics = quote!(#type_generics);

    match impl_for {
        Some(impl_for) => {
            let (impl_generics, _, where_clause) = generics.split_for_impl();

            Ok(ImplTarget {
                impl_generics: quote!(#impl_generics),
                type_generics,
                where_clause: quote!(#where_clause),
                app: quote!(#impl_for),
            })
        }
        None => {
            // Lifetimes need to come before type parameters.
            let mut generics = generics.clone();
            let position = generics.lifetimes().count();
            generics
                .params
                .insert(position, parse_quote!(App: korangar_interface::application::Application));
            let (impl_generics, _, where_clause) = generics.split_for_impl();

            Ok(ImplTarget {
                impl_generics: quote!(#impl_generics),
                type_generics,
                where_clause: quote!(#where_clause),
                app: quote!(App),
            })
        }
    }
}
