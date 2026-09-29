#![feature(box_into_inner)]

mod element;
mod helper;
mod utils;
mod window;

use proc_macro::TokenStream as InterfaceTokenStream;
use syn::{Data, DeriveInput, Error, parse_macro_input};

use self::element::*;
use self::window::*;

#[proc_macro_derive(StateElement, attributes(name, hidden_element, impl_for))]
pub fn derive_state_element(token_stream: InterfaceTokenStream) -> InterfaceTokenStream {
    let DeriveInput {
        ident,
        attrs,
        data,
        generics,
        ..
    } = parse_macro_input!(token_stream as DeriveInput);

    let result = match data {
        Data::Struct(data_struct) => derive_state_element_struct(data_struct, generics, attrs, ident),
        Data::Enum(data_enum) => derive_state_element_enum(data_enum, generics, attrs, ident),
        Data::Union(data_union) => Err(Error::new_spanned(
            data_union.union_token,
            "StateElement can not be derived for unions",
        )),
    };

    result.unwrap_or_else(Error::into_compile_error).into()
}

#[proc_macro_derive(StateWindow, attributes(name, hidden_element, window_title, window_class, impl_for))]
pub fn derive_state_window(token_stream: InterfaceTokenStream) -> InterfaceTokenStream {
    let DeriveInput {
        ident,
        attrs,
        data,
        generics,
        ..
    } = parse_macro_input!(token_stream as DeriveInput);

    let result = match data {
        Data::Struct(data_struct) => derive_state_window_struct(data_struct, generics, attrs, ident),
        Data::Enum(data_enum) => Err(Error::new_spanned(
            data_enum.enum_token,
            "StateWindow can only be derived for structs",
        )),
        Data::Union(data_union) => Err(Error::new_spanned(
            data_union.union_token,
            "StateWindow can only be derived for structs",
        )),
    };

    result.unwrap_or_else(Error::into_compile_error).into()
}
