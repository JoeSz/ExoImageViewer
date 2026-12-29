// A piece of memory that two programs see at the same time: a picture goes from one to the other without a file and
// without being sent through a pipe. Used by the plugins, which include this file with `#[path]`, and by the programs that start them.
//
// Linux: memfd (it has no name in the file system, and is gone with the last program that uses it), Windows: a file
// mapping without a file, macOS: shm_open. The one who makes it tells the other its `name`.

use std::io;

pub struct SharedMemory {
    address: *mut u8,
    length: usize,
    name: String,
    system: system::Handle,
}

// SAFETY: only an address and a handle of the system; who reads and writes when is agreed by messages (see `bytes`).
unsafe impl Send for SharedMemory {}
// SAFETY: as above.
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    /// New memory, filled with zeros.
    pub fn create(length: usize) -> io::Result<SharedMemory> {
        if length == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (system, name, address) = system::create(length)?;
        Ok(SharedMemory { address, length, name, system })
    }

    /// The memory that another program made.
    pub fn open(name: &str, length: usize) -> io::Result<SharedMemory> {
        if length == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (system, address) = system::open(name, length)?;
        Ok(SharedMemory { address, length, name: name.to_string(), system })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Part of the memory, to read.
    ///
    /// # Safety
    /// The other side must not write there meanwhile: it has said that this part is ready, and waits for the answer.
    pub unsafe fn bytes(&self, from: usize, length: usize) -> &[u8] {
        assert!(from.checked_add(length).is_some_and(|end| end <= self.length));
        // SAFETY: inside the memory (just checked), which lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.address.add(from), length) }
    }

    /// Part of the memory, to write.
    ///
    /// # Safety
    /// Nobody else uses this part meanwhile, neither here nor on the other side.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn bytes_mut(&self, from: usize, length: usize) -> &mut [u8] {
        assert!(from.checked_add(length).is_some_and(|end| end <= self.length));
        // SAFETY: as in `bytes`.
        unsafe { std::slice::from_raw_parts_mut(self.address.add(from), length) }
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        system::close(&self.system, self.address, self.length, &self.name);
    }
}

#[cfg(unix)]
mod system {
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;

    pub struct Handle {
        /// (Linux: the other program reaches the memory through it.)
        _file: File,
        /// macOS: the name has to be removed by the one who made it.
        #[cfg(not(target_os = "linux"))]
        own: bool,
    }

    fn map(file: &File, length: usize) -> io::Result<*mut u8> {
        // (Behind the end of the file every access would end the program.)
        if file.metadata()?.len() < length as u64 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        // SAFETY: a new mapping at a place that the system chooses.
        let address = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if address == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(address.cast())
    }

    #[cfg(target_os = "linux")]
    pub fn create(length: usize) -> io::Result<(Handle, String, *mut u8)> {
        use std::os::fd::FromRawFd;
        // SAFETY: a new file descriptor, that belongs to nobody else.
        let file = unsafe {
            let fd = libc::memfd_create(c"exoimageviewer".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
        file.set_len(length as u64)?;
        let address = map(&file, length)?;
        let name = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
        Ok((Handle { _file: file }, name, address))
    }

    #[cfg(target_os = "linux")]
    pub fn open(name: &str, length: usize) -> io::Result<(Handle, *mut u8)> {
        let file = File::options().read(true).write(true).open(name)?;
        // The number in the name may meanwhile belong to another file of that program: never write into one.
        let own = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
        if !own.to_string_lossy().starts_with("/memfd:exoimageviewer") {
            return Err(io::ErrorKind::NotFound.into());
        }
        let address = map(&file, length)?;
        Ok((Handle { _file: file }, address))
    }

    #[cfg(not(target_os = "linux"))]
    fn shm(name: &str, flags: libc::c_int) -> io::Result<File> {
        use std::os::fd::FromRawFd;
        let name = std::ffi::CString::new(name)?;
        // SAFETY: a new file descriptor, that belongs to nobody else.
        unsafe {
            let fd = libc::shm_open(name.as_ptr(), flags, 0o600 as libc::c_uint);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_fd(fd))
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn create(length: usize) -> io::Result<(Handle, String, *mut u8)> {
        // (At most 31 characters on macOS.)
        let name = format!("/exoiv-{}-{}", std::process::id(), super::number());
        let file = shm(&name, libc::O_CREAT | libc::O_EXCL | libc::O_RDWR)?;
        let mapped = file.set_len(length as u64).and_then(|()| map(&file, length));
        match mapped {
            Ok(address) => Ok((Handle { _file: file, own: true }, name, address)),
            Err(err) => {
                remove(&name);
                Err(err)
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn open(name: &str, length: usize) -> io::Result<(Handle, *mut u8)> {
        let file = shm(name, libc::O_RDWR)?;
        let address = map(&file, length)?;
        Ok((Handle { _file: file, own: false }, address))
    }

    #[cfg(not(target_os = "linux"))]
    fn remove(name: &str) {
        if let Ok(name) = std::ffi::CString::new(name) {
            // SAFETY: only takes the name away.
            unsafe { libc::shm_unlink(name.as_ptr()) };
        }
    }

    pub fn close(handle: &Handle, address: *mut u8, length: usize, name: &str) {
        // SAFETY: the mapping made above; nothing borrowed from it is left.
        unsafe { libc::munmap(address.cast(), length) };
        #[cfg(not(target_os = "linux"))]
        if handle.own {
            remove(name);
        }
        let _ = (handle, name);
    }
}

#[cfg(windows)]
mod system {
    use std::io;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
        MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    };

    pub struct Handle(HANDLE);

    fn wide(name: &str) -> Vec<u16> {
        name.encode_utf16().chain([0]).collect()
    }

    fn map(mapping: HANDLE, length: usize) -> io::Result<*mut u8> {
        // SAFETY: a new view of the mapping; the system refuses a length beyond its end.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, length) };
        if view.Value.is_null() {
            let err = io::Error::last_os_error();
            // SAFETY: opened by the caller, and not used any more.
            unsafe { CloseHandle(mapping) };
            return Err(err);
        }
        Ok(view.Value.cast())
    }

    pub fn create(length: usize) -> io::Result<(Handle, String, *mut u8)> {
        let name = format!("Local\\exoimageviewer-{}-{}", std::process::id(), super::number());
        let (high, low) = ((length as u64 >> 32) as u32, length as u32);
        // SAFETY: the name ends with 0 and lives during the call.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                high,
                low,
                wide(&name).as_ptr(),
            )
        };
        if mapping.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: only asks for the result of the call above.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: just opened, not used.
            unsafe { CloseHandle(mapping) };
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok((Handle(mapping), name, map(mapping, length)?))
    }

    pub fn open(name: &str, length: usize) -> io::Result<(Handle, *mut u8)> {
        // SAFETY: as in `create`.
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, wide(name).as_ptr()) };
        if mapping.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok((Handle(mapping), map(mapping, length)?))
    }

    pub fn close(handle: &Handle, address: *mut u8, _length: usize, _name: &str) {
        // SAFETY: the view and the handle made above; nothing borrowed from them is left.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: address.cast() });
            CloseHandle(handle.0);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn number() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_see_the_same() {
        let one = SharedMemory::create(10_000).unwrap();
        let two = SharedMemory::open(one.name(), 10_000).unwrap();
        // SAFETY: one after the other, in one thread.
        unsafe {
            one.bytes_mut(9_000, 3).copy_from_slice(b"abc");
            assert_eq!(two.bytes(8_999, 5), b"\0abc\0");
        }
        assert!(SharedMemory::open(one.name(), 1 << 30).is_err(), "longer than it is");
        let name = one.name().to_string();
        drop((one, two));
        assert!(SharedMemory::open(&name, 10_000).is_err(), "gone with the last one");
        assert!(SharedMemory::create(0).is_err());
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            // (This file belongs to both programs, so the fixtures of the tests are not there.)
            let name =
                format!("exoimageviewer-test-{}-shared-{}", std::process::id(), env!("CARGO_CRATE_NAME"));
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, [7; 100]).unwrap();
            let file = std::fs::File::options().read(true).write(true).open(&path).unwrap();
            let name = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
            assert!(SharedMemory::open(&name, 100).is_err(), "never into a file");
            let _ = std::fs::remove_file(&path);
        }
    }
}
