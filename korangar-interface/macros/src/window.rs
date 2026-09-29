use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, DataStruct, Generics, Ident};

use super::helper::{StructInfo, state_element_helper};
use super::utils::{ImplTarget, get_impl_target};

pub fn derive_state_window_struct(
    data_struct: DataStruct,
    generics: Generics,
    mut attributes: Vec<Attribute>,
    name: Ident,
) -> syn::Result<TokenStream> {
    let ImplTarget {
        impl_generics,
        type_generics,
        where_clause,
        app,
    } = get_impl_target(&mut attributes, &generics)?;

    let StructInfo {
        initializers,
        initializers_mut,
        window_title,
        window_class,
        ..
    } = state_element_helper(data_struct, attributes, &name)?;

    let window_class_option = window_class.map(|window_class| quote!(Some(#window_class))).unwrap_or(quote!(None));

    Ok(quote! {
        impl #impl_generics korangar_interface::window::StateWindow<#app> for #name #type_generics #where_clause {
            fn window_class() -> Option<<#app as korangar_interface::application::Application>::WindowClass> {
                #window_class_option
            }

            fn to_window<'a>(self_path: impl rust_state::Path<#app, Self>) -> impl korangar_interface::window::Window<#app> + 'a {
                use korangar_interface::prelude::*;

                window! {
                    title: #window_title.to_string(),
                    class: #window_class_option,
                    minimum_height: 150.0,
                    theme: <#app as korangar_interface::application::Application>::ThemeType::default(),
                    closable: true,
                    resizable: true,
                    elements: scroll_view! { children: (#(#initializers,)*), }
                }
            }

            fn to_window_mut<'a>(self_path: impl rust_state::Path<#app, Self>) -> impl korangar_interface::window::Window<#app> + 'a {
                use korangar_interface::prelude::*;

                window! {
                    title: #window_title.to_string(),
                    class: #window_class_option,
                    minimum_height: 150.0,
                    theme: <#app as korangar_interface::application::Application>::ThemeType::default(),
                    closable: true,
                    resizable: true,
                    elements: scroll_view! { children: (#(#initializers_mut,)*), }
                }
            }
        }
    })
}
