//! Exporting an engine from a WebAssembly module.

/// Export an engine for a browser host, in a `cdylib` built for
/// `wasm32-unknown-unknown`: `export_engine!(ClusterConsoleConsole::new())`.
///
/// The module then exports `manyui_app_alloc`, `manyui_app_free`,
/// `manyui_app_call` and `manyui_app_answer`, and imports nothing. The
/// page writes a `manyui-app/1` call (see [`crate::json`]) into a buffer
/// from `manyui_app_alloc` and passes it to `manyui_app_call`, which
/// consumes the buffer and returns the answer's length. It then reads the
/// answer at `manyui_app_answer`, valid until the next call.
///
/// The engine is made by the expression on the first call. The ABI is the
/// one the `web` adapter's own module uses. ManyUI-rs's `web` repository
/// has the host (`js/app.js`).
#[macro_export]
macro_rules! export_engine {
    ($make:expr) => {
        const _: () = {
            use ::std::cell::RefCell;

            thread_local! {
                static ENGINE: RefCell<Option<::std::boxed::Box<dyn $crate::Engine>>> =
                    const { RefCell::new(None) };
                static ANSWER: RefCell<::std::vec::Vec<u8>> =
                    const { RefCell::new(::std::vec::Vec::new()) };
            }

            /// A buffer of `len` bytes for the page to fill, or null above
            /// `MAX_CALL_BYTES`.
            #[no_mangle]
            pub extern "C" fn manyui_app_alloc(len: usize) -> *mut u8 {
                if len > $crate::json::MAX_CALL_BYTES {
                    return ::std::ptr::null_mut();
                }
                let buffer: ::std::boxed::Box<[u8]> = ::std::vec![0u8; len].into_boxed_slice();
                ::std::boxed::Box::into_raw(buffer).cast::<u8>()
            }

            /// Take back a buffer that no call consumed.
            ///
            /// # Safety
            /// `ptr` and `len` come from one `manyui_app_alloc` not yet
            /// consumed.
            #[no_mangle]
            pub unsafe extern "C" fn manyui_app_free(ptr: *mut u8, len: usize) {
                drop(::std::boxed::Box::from_raw(::std::ptr::slice_from_raw_parts_mut(ptr, len)));
            }

            /// Apply one call; returns the answer's length.
            ///
            /// # Safety
            /// `ptr` and `len` come from one `manyui_app_alloc` not yet
            /// consumed.
            #[no_mangle]
            pub unsafe extern "C" fn manyui_app_call(ptr: *mut u8, len: usize) -> usize {
                let request = ::std::boxed::Box::from_raw(::std::ptr::slice_from_raw_parts_mut(ptr, len))
                    .into_vec();
                let answer = match ::std::string::String::from_utf8(request) {
                    Ok(text) => ENGINE.with_borrow_mut(|engine| {
                        let engine = engine.get_or_insert_with(|| ::std::boxed::Box::new($make));
                        $crate::json::call(engine.as_mut(), &text)
                    }),
                    Err(_) => ::std::string::String::from(
                        "{\"version\":\"manyui-app/1\",\"ok\":false,\"error\":{\"code\":\"utf-8\"}}",
                    ),
                };
                ANSWER.with_borrow_mut(|stored| {
                    *stored = answer.into_bytes();
                    stored.len()
                })
            }

            /// Where the last answer starts, valid until the next call.
            #[no_mangle]
            pub extern "C" fn manyui_app_answer() -> *const u8 {
                ANSWER.with_borrow(|stored| stored.as_ptr())
            }
        };
    };
}
