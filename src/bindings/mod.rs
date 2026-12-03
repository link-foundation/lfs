//! Version 1 of the bindings ABI. See bindings/abi.md for the wire contract.
#![allow(unsafe_code)]

mod device;
mod operations;

use crate::error::{Error, Result};
use crate::fs::{Fs, ROOT_INO};
use device::Device;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;

type Volume = Fs<Device>;

static VOLUMES: Mutex<Handles<Volume>> = Mutex::new(Handles::new());
thread_local! {
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

struct Handles<T> {
    next: u32,
    objects: BTreeMap<u32, T>,
}

impl<T> Handles<T> {
    const fn new() -> Self {
        Self {
            next: 1,
            objects: BTreeMap::new(),
        }
    }

    fn insert(&mut self, value: T) -> Result<u32> {
        let handle = self.next;
        self.next = handle.checked_add(1).ok_or(Error::NoSpace)?;
        self.objects.insert(handle, value);
        Ok(handle)
    }

    fn get(&mut self, handle: u32) -> Result<&mut T> {
        self.objects
            .get_mut(&handle)
            .ok_or_else(|| Error::invalid("unknown or closed handle"))
    }

    fn remove(&mut self, handle: u32) {
        self.objects.remove(&handle);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| Error::Io(std::io::Error::other("a bindings operation panicked")))
}

// Status numbers are independent of OS errno.
const OK: u32 = 0;
const NOT_FOUND: u32 = 1;
const EXISTS: u32 = 2;
const NOT_EMPTY: u32 = 3;
const NO_SPACE: u32 = 4;
const IN_USE: u32 = 5;
const INVALID: u32 = 6;
const CORRUPT: u32 = 7;
const READ_ONLY: u32 = 8;
const NOT_DIR: u32 = 9;
const IS_DIR: u32 = 10;
const UNSUPPORTED: u32 = 11;
const IO: u32 = 12;
const NAME_TOO_LONG: u32 = 13;
const INTERNAL: u32 = 14;

fn status(error: &Error) -> u32 {
    match error {
        Error::NotFound => NOT_FOUND,
        Error::Exists => EXISTS,
        Error::NotEmpty => NOT_EMPTY,
        Error::NoSpace => NO_SPACE,
        Error::Busy(_) => IN_USE,
        Error::InvalidArgument(_) => INVALID,
        Error::Corrupt(_) => CORRUPT,
        Error::ReadOnly => READ_ONLY,
        Error::NotDir => NOT_DIR,
        Error::IsDir => IS_DIR,
        Error::Unsupported(_) => UNSUPPORTED,
        Error::Io(error) => match error.kind() {
            std::io::ErrorKind::NotFound => NOT_FOUND,
            std::io::ErrorKind::AlreadyExists => EXISTS,
            std::io::ErrorKind::StorageFull => NO_SPACE,
            _ => IO,
        },
        Error::NameTooLong => NAME_TOO_LONG,
    }
}

fn run(call: impl FnOnce() -> Result<Vec<u8>>) -> u32 {
    let (code, output) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)) {
        Ok(Ok(output)) => (OK, output),
        Ok(Err(error)) => (status(&error), error.to_string().into_bytes()),
        Err(_) => (INTERNAL, b"internal links-fs panic".to_vec()),
    };
    OUTPUT.with(|bytes| *bytes.borrow_mut() = output);
    code
}

fn zeroed(len: usize) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(len).map_err(|_| Error::NoSpace)?;
    buffer.resize(len, 0);
    Ok(buffer)
}

/// Borrows an input buffer for the duration of a call.
///
/// # Safety
///
/// A nonempty span must be readable for its advertised length.
unsafe fn input<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8]> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return Err(Error::invalid("invalid input span"));
    }
    // SAFETY: the caller guarantees valid storage for a nonempty span.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Returns the ABI major version.
#[no_mangle]
pub const extern "C" fn lfs_v1_version() -> u32 {
    1
}

/// Returns the root inode.
#[no_mangle]
pub const extern "C" fn lfs_v1_root_ino() -> u64 {
    ROOT_INO
}

/// Allocates a span in the caller's address space (linear memory for Wasm).
#[no_mangle]
pub extern "C" fn lfs_v1_alloc(len: usize) -> *mut u8 {
    zeroed(len.max(1)).map_or(std::ptr::null_mut(), |bytes| {
        Box::into_raw(bytes.into_boxed_slice()).cast()
    })
}

/// Releases an input span allocated by this ABI.
///
/// # Safety
///
/// A non-null pointer and length must come from the same allocation.
#[no_mangle]
pub unsafe extern "C" fn lfs_v1_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller guarantees this pointer/length pair.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len.max(1))) });
    }
}

/// Executes one volume operation and returns its status.
///
/// # Safety
///
/// Nonempty spans must be readable and must stay valid for this entire call.
#[no_mangle]
pub unsafe extern "C" fn lfs_v1_call(
    op: u32,
    handle: u32,
    request: *const u8,
    request_len: usize,
    data: *const u8,
    data_len: usize,
) -> u32 {
    run(|| {
        // SAFETY: the ABI caller guarantees both input spans.
        let (request, data) = unsafe { (input(request, request_len)?, input(data, data_len)?) };
        operations::call(op, handle, request, data)
    })
}

/// The current thread's result, valid until the next call or clear.
#[no_mangle]
pub extern "C" fn lfs_v1_output_ptr() -> *const u8 {
    OUTPUT.with(|bytes| bytes.borrow().as_ptr())
}

/// Length in bytes of the current thread's result.
#[no_mangle]
pub extern "C" fn lfs_v1_output_len() -> usize {
    OUTPUT.with(|bytes| bytes.borrow().len())
}

/// Releases the current thread's result.
#[no_mangle]
pub extern "C" fn lfs_v1_clear_output() {
    OUTPUT.with(|bytes| *bytes.borrow_mut() = Vec::new());
}

/// Sets the Wasm clock in nanoseconds since the Unix epoch.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn lfs_v1_set_time(ns: i64) {
    crate::fs::set_wasm_clock(ns);
}
