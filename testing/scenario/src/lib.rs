//! One assertion body, registered both with libtest and the local Worker.
use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{ItemFn, ReturnType, parse_macro_input};

#[proc_macro_attribute]
pub fn scenario(_: TokenStream, item: TokenStream) -> TokenStream {
    let case = parse_macro_input!(item as ItemFn);
    let name = &case.sig.ident;
    let export = format_ident!("case_{name}");
    let run = match case.sig.output {
        ReturnType::Default => quote!(#name()),
        _ => quote!(#name().expect("scenario failed")),
    };
    quote! {
        #[cfg(not(target_arch = "wasm32"))]
        #[test]
        fn #name() {
            #case
            edaya_foundation::native_case(|| #run)
        }

        #[cfg(target_arch = "wasm32")]
        #case
        #[cfg(target_arch = "wasm32")]
        mod #name {
            use crate::Cases;
            use wasm_bindgen::prelude::*;
            #[wasm_bindgen]
            impl Cases {
                pub fn #export(state: JsValue, transaction: worker::js_sys::Function) -> String {
                    crate::cloudflare::run(state, transaction, || {
                        use super::#name;
                        #run
                    })
                }
            }
        }
    }
    .into()
}
