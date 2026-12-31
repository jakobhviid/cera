// Copyright 2025 Nexun Foundation
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

extern crate proc_macro;

use proc_macro::TokenStream;
use proc_macro2::{Ident, TokenTree};
use quote::quote;
use syn::{
    Field, FieldMutability, Fields, FieldsUnnamed, Meta, Type, Variant, Visibility,
    punctuated::Punctuated, spanned::Spanned,
};

#[proc_macro_attribute]
pub fn fwd(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut _enum = syn::parse::<syn::ItemEnum>(item).unwrap();

    let repr = _enum
        .attrs
        .iter()
        .filter_map(|a| match &a.meta {
            Meta::List(list) => {
                (&list.path.get_ident()?.to_string() == "repr").then_some(list.tokens.clone())
            }
            _ => None,
        })
        .flat_map(|ts| ts.into_iter())
        .find_map(|s| match s {
            TokenTree::Ident(ident) => Some(ident),
            _ => None,
        })
        .unwrap_or_else(|| Ident::new("isize", _enum.span()));

    let field = Field {
        attrs: vec![],
        vis: Visibility::Inherited,
        mutability: FieldMutability::None,
        ident: None,
        colon_token: None,
        ty: Type::Verbatim(quote! { #repr }),
    };
    let mut unnamed = Punctuated::new();
    unnamed.push_value(field);

    let unknown_variant = Variant {
        attrs: vec![],
        ident: Ident::new("Unknown", _enum.ident.span()),
        fields: Fields::Unnamed(FieldsUnnamed {
            paren_token: Default::default(),
            unnamed,
        }),
        discriminant: None,
    };
    _enum.variants.push(unknown_variant);

    let tlspl = tlspl(&_enum, &repr);

    quote! {
        #[non_exhaustive]
        #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
        #_enum

        #tlspl
    }
    .into()
}

fn tlspl(_enum: &syn::ItemEnum, repr: &Ident) -> proc_macro2::TokenStream {
    let enum_ident = _enum.ident.clone();

    #[cfg(feature = "tlspl")]
    let tls_size = quote! {
        impl tls_codec::Size for #enum_ident {
            fn tls_serialized_len(&self) -> usize {
                #repr::MAX.tls_serialized_len()
            }
        }
    };

    let into_variant = _enum
        .variants
        .iter()
        .map(|v| {
            let ident = &v.ident;
            if &ident.to_string() == "Unknown" {
                quote! { #enum_ident::Unknown(value) => value, }
            } else {
                let (_, discriminant) = v.discriminant.clone().unwrap();
                quote! { #enum_ident::#ident => #discriminant as #repr, }
            }
        })
        .collect::<Vec<_>>();

    let into = quote! {
        impl From<#enum_ident> for #repr {
            fn from(value: #enum_ident) -> Self {
                match value {
                    #(#into_variant)*
                }
            }
        }
    };

    #[cfg(feature = "tlspl")]
    let tls_serialize = quote! {
        impl tls_codec::Serialize for #enum_ident {
            fn tls_serialize<W: std::io::Write>(&self, writer: &mut W) -> Result<usize, tls_codec::Error> {
                #repr::from(*self).tls_serialize(writer)
            }
        }
    };

    #[cfg(feature = "serde")]
    let method_name = quote::format_ident!("serialize_{}", repr);
    #[cfg(feature = "serde")]
    let serde_serialize = quote! {
        impl serde::Serialize for #enum_ident {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.#method_name((*self).into())
            }
        }
    };

    let from_variant = _enum
        .variants
        .iter()
        .map(|v| {
            let ident = &v.ident;
            if &ident.to_string() == "Unknown" {
                quote! { _ => Self::Unknown(value), }
            } else {
                let (_, discriminant) = v.discriminant.clone().unwrap();
                quote! { #discriminant => Self::#ident, }
            }
        })
        .collect::<Vec<_>>();

    let from = quote! {
        impl From<#repr> for #enum_ident {
            fn from(value: #repr) -> Self {
                match value {
                    #(#from_variant)*
                }
            }
        }
    };

    #[cfg(feature = "tlspl")]
    let tls_deserialize = quote! {
        impl tls_codec::Deserialize for #enum_ident {
            fn tls_deserialize<R: std::io::Read>(bytes: &mut R) -> Result<Self, tls_codec::Error> where Self: Sized {
                let value =  #repr::tls_deserialize(bytes)?;
                Ok(value.into())
            }
        }
    };

    #[cfg(feature = "serde")]
    let serde_deserialize = quote! {
        impl <'de> serde::Deserialize<'de> for #enum_ident {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Ok(<#repr as serde::Deserialize>::deserialize(deserializer)?.into())
            }
        }
    };

    let deref_variant = _enum
        .variants
        .iter()
        .map(|v| {
            let ident = &v.ident;
            if &ident.to_string() == "Unknown" {
                quote! { #enum_ident::Unknown(value) => value, }
            } else {
                let (_, discriminant) = v.discriminant.clone().unwrap();
                quote! { #enum_ident::#ident => &(#discriminant as #repr), }
            }
        })
        .collect::<Vec<_>>();

    let deref = quote! {
        impl std::ops::Deref for #enum_ident {
            type Target = #repr;

            fn deref(&self) -> &Self::Target {
                match self {
                    #(#deref_variant)*
                }
            }
        }
    };

    #[allow(unused_mut)]
    let mut q = quote! {
        #from
        #into
        #deref
    };
    #[cfg(feature = "tlspl")]
    q.extend(quote! {
        #tls_size
        #tls_serialize
        #tls_deserialize
    });
    #[cfg(feature = "serde")]
    q.extend(quote! {
        #serde_serialize
        #serde_deserialize
    });

    q
}
