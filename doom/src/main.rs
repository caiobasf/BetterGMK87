//! DOOM without a window: frames go out on stdout and keys come in on stdin (see `host.c`).
//! The arguments are the engine's own (`-iwad FILE`).

use std::ffi::{c_char, c_int, CString};

extern "C" {
    fn host_run(argc: c_int, argv: *mut *mut c_char);
}

fn main() {
    let mut args: Vec<*mut c_char> = std::env::args()
        .filter_map(|a| CString::new(a).ok())
        .map(CString::into_raw)
        .collect();
    let count = args.len() as c_int;
    args.push(std::ptr::null_mut());
    // The engine keeps the pointers until the process ends.
    let args = Box::leak(args.into_boxed_slice());
    // SAFETY: `argv` has `argc` valid strings and a final null, all alive until the end.
    unsafe { host_run(count, args.as_mut_ptr()) }
}
