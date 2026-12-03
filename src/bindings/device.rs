use super::zeroed;
use crate::device::{BlockDevice, MemDevice};
use crate::error::{Error, Result};

#[cfg(not(target_arch = "wasm32"))]
use crate::device::FileDevice;
#[cfg(target_arch = "wasm32")]
use wasm::HostDevice as FileDevice;

#[repr(C)]
#[derive(Default)]
struct Descriptor {
    len: u64,
    handle: u32,
    reserved: u32,
}

const OPEN_READ: u32 = 0;
const OPEN_WRITE: u32 = 1;
const CREATE: u32 = 2;

pub(super) enum Device {
    Memory(MemDevice),
    File(FileDevice),
}

fn copy(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes.len())
        .map_err(|_| Error::NoSpace)?;
    buffer.extend_from_slice(bytes);
    Ok(buffer)
}

impl Device {
    pub(super) fn create(path: Option<&str>, size: u64) -> Result<Self> {
        if let Some(path) = path {
            FileDevice::create(path, size).map(Self::File)
        } else {
            let len = usize::try_from(size).map_err(|_| Error::NoSpace)?;
            Ok(Self::Memory(MemDevice::from_bytes(zeroed(len)?)))
        }
    }

    pub(super) fn open(path: Option<&str>, writable: bool, bytes: &[u8]) -> Result<Self> {
        match path {
            Some(path) if bytes.is_empty() => FileDevice::open(path, writable).map(Self::File),
            Some(_) => Err(Error::invalid("specify either a file path or image bytes")),
            None => Ok(Self::Memory(MemDevice::from_bytes(copy(bytes)?))),
        }
    }

    pub(super) fn image(&self) -> Result<Vec<u8>> {
        match self {
            Self::Memory(device) => copy(device.as_bytes()),
            Self::File(_) => Err(Error::Unsupported(
                "image is only available for memory devices".into(),
            )),
        }
    }

    const fn as_device(&self) -> &dyn BlockDevice {
        match self {
            Self::Memory(device) => device,
            Self::File(device) => device,
        }
    }

    fn as_device_mut(&mut self) -> &mut dyn BlockDevice {
        match self {
            Self::Memory(device) => device,
            Self::File(device) => device,
        }
    }
}

impl BlockDevice for Device {
    fn len_bytes(&self) -> u64 {
        self.as_device().len_bytes()
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.as_device_mut().read_at(offset, buf)
    }

    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<()> {
        self.as_device_mut().write_at(offset, buf)
    }

    fn sync(&mut self) -> Result<()> {
        self.as_device_mut().sync()
    }
}

// Node loads these exports from the same native library as P/Invoke. This
// gives the Wasm host the same OS file locks as the CLI and the native ABI.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{Descriptor, FileDevice, CREATE, OPEN_READ, OPEN_WRITE};
    use crate::bindings::{input, lock, run, Handles};
    use crate::device::BlockDevice;
    use crate::error::Error;
    use std::sync::Mutex;

    static FILES: Mutex<Handles<FileDevice>> = Mutex::new(Handles::new());

    #[no_mangle]
    pub unsafe extern "C" fn lfs_v1_device_open(
        path: *const u8,
        path_len: usize,
        mode: u32,
        size: u64,
        out: *mut Descriptor,
    ) -> u32 {
        run(|| {
            if out.is_null() || !out.is_aligned() {
                return Err(Error::invalid("invalid device descriptor"));
            }
            // SAFETY: the ABI caller supplies valid spans.
            let path = std::str::from_utf8(unsafe { input(path, path_len)? })
                .map_err(|_| Error::invalid("path is not UTF-8"))?;
            let device = match mode {
                OPEN_READ => FileDevice::open(path, false)?,
                OPEN_WRITE => FileDevice::open(path, true)?,
                CREATE => FileDevice::create(path, size)?,
                _ => return Err(Error::invalid("unknown device mode")),
            };
            let len = device.len_bytes();
            let handle = lock(&FILES)?.insert(device)?;
            // SAFETY: the caller provides a writable Descriptor.
            unsafe {
                out.write(Descriptor {
                    len,
                    handle,
                    reserved: 0,
                });
            };
            Ok(Vec::new())
        })
    }

    #[no_mangle]
    pub unsafe extern "C" fn lfs_v1_device_read(
        handle: u32,
        offset: u64,
        data: *mut u8,
        len: usize,
    ) -> u32 {
        run(|| {
            let buffer = if len == 0 {
                &mut []
            } else {
                if data.is_null() || len > isize::MAX as usize {
                    return Err(Error::invalid("invalid read span"));
                }
                // SAFETY: the ABI caller supplies a writable, exclusive span.
                unsafe { std::slice::from_raw_parts_mut(data, len) }
            };
            lock(&FILES)?.get(handle)?.read_at(offset, buffer)?;
            Ok(Vec::new())
        })
    }

    #[no_mangle]
    pub unsafe extern "C" fn lfs_v1_device_write(
        handle: u32,
        offset: u64,
        data: *const u8,
        len: usize,
    ) -> u32 {
        run(|| {
            // SAFETY: the ABI caller supplies a readable span.
            lock(&FILES)?
                .get(handle)?
                .write_at(offset, unsafe { input(data, len)? })?;
            Ok(Vec::new())
        })
    }

    #[no_mangle]
    pub extern "C" fn lfs_v1_device_sync(handle: u32) -> u32 {
        run(|| {
            lock(&FILES)?.get(handle)?.sync()?;
            Ok(Vec::new())
        })
    }

    #[no_mangle]
    pub extern "C" fn lfs_v1_device_close(handle: u32) -> u32 {
        run(|| {
            lock(&FILES)?.remove(handle);
            Ok(Vec::new())
        })
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::{Descriptor, CREATE, OPEN_READ, OPEN_WRITE};
    use crate::bindings::{CORRUPT, EXISTS, INVALID, IN_USE, NOT_FOUND, NO_SPACE, OK, UNSUPPORTED};
    use crate::device::BlockDevice;
    use crate::error::{Error, Result};

    #[link(wasm_import_module = "lfs_host")]
    extern "C" {
        fn device_open(
            path: *const u8,
            path_len: usize,
            mode: u32,
            size: u64,
            out: *mut Descriptor,
        ) -> u32;
        fn device_read(handle: u32, offset: u64, data: *mut u8, len: usize) -> u32;
        fn device_write(handle: u32, offset: u64, data: *const u8, len: usize) -> u32;
        fn device_sync(handle: u32) -> u32;
        fn device_close(handle: u32) -> u32;
        fn device_error(out: *mut u8, capacity: usize) -> usize;
    }

    fn status(code: u32) -> Result<()> {
        if code == OK {
            return Ok(());
        }
        let mut bytes = [0; 1024];
        // SAFETY: the host may write up to capacity bytes into this buffer.
        let len = unsafe { device_error(bytes.as_mut_ptr(), bytes.len()) };
        let message = || String::from_utf8_lossy(&bytes[..len.min(bytes.len())]).into_owned();
        Err(match code {
            NOT_FOUND => Error::NotFound,
            EXISTS => Error::Exists,
            NO_SPACE => Error::NoSpace,
            IN_USE => Error::Busy(message().trim_start_matches("busy: ").into()),
            INVALID => Error::invalid(message().trim_start_matches("invalid argument: ")),
            CORRUPT => Error::corrupt(message().trim_start_matches("corrupt file system: ")),
            UNSUPPORTED => Error::Unsupported(message().trim_start_matches("unsupported: ").into()),
            _ => Error::Io(std::io::Error::other(
                message().trim_start_matches("I/O error: ").to_owned(),
            )),
        })
    }

    pub(in crate::bindings) struct HostDevice(Descriptor);

    impl HostDevice {
        fn new(path: &str, mode: u32, size: u64) -> Result<Self> {
            let mut out = Descriptor::default();
            // SAFETY: path is readable and the host writes one Descriptor.
            status(unsafe { device_open(path.as_ptr(), path.len(), mode, size, &raw mut out) })?;
            Ok(Self(out))
        }

        pub(super) fn create(path: &str, size: u64) -> Result<Self> {
            Self::new(path, CREATE, size)
        }

        pub(super) fn open(path: &str, writable: bool) -> Result<Self> {
            Self::new(path, if writable { OPEN_WRITE } else { OPEN_READ }, 0)
        }
    }

    impl BlockDevice for HostDevice {
        fn len_bytes(&self) -> u64 {
            self.0.len
        }

        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
            // SAFETY: buf is a writable span for the duration of this call.
            status(unsafe { device_read(self.0.handle, offset, buf.as_mut_ptr(), buf.len()) })
        }

        fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<()> {
            // SAFETY: buf is a readable span for the duration of this call.
            status(unsafe { device_write(self.0.handle, offset, buf.as_ptr(), buf.len()) })
        }

        fn sync(&mut self) -> Result<()> {
            // SAFETY: this object owns the handle.
            status(unsafe { device_sync(self.0.handle) })
        }
    }

    impl Drop for HostDevice {
        fn drop(&mut self) {
            // SAFETY: this object owns the handle and closes it only here.
            unsafe { device_close(self.0.handle) };
        }
    }
}
