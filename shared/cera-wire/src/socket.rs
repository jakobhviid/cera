//! A Unix socket at a path past `sockaddr_un`'s 104 bytes on the Mac: a group container's path with a long account
//! name passes it, and the standard library refuses such a path. macOS takes the longer address in `sun_len` (a byte,
//! so 252 bytes of path at most; docs/design/mac-process-model.md, 6, measured on the VM). Elsewhere, and for a path
//! that fits, the standard library's own. The core binds its sockets so (`cera_core::mcp::server::bind`) and the apps
//! connect so (`cera-client`).

use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

#[cfg(target_os = "macos")]
const FITS: usize = 103;

/// Listens at `path`.
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    #[cfg(target_os = "macos")]
    if path.as_os_str().len() > FITS {
        use std::os::fd::FromRawFd as _;
        let fd = with_address(path, |fd, address, length| {
            // SAFETY: the address is a `sockaddr_un` laid out as macOS reads it, `length` bytes long.
            if unsafe { libc::bind(fd, address, length) } != 0 || unsafe { libc::listen(fd, 128) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })?;
        // SAFETY: a listening socket this function made and owns alone.
        return Ok(unsafe { UnixListener::from_raw_fd(fd) });
    }
    UnixListener::bind(path)
}

/// Connects to `path`.
pub fn connect(path: &Path) -> io::Result<UnixStream> {
    #[cfg(target_os = "macos")]
    if path.as_os_str().len() > FITS {
        use std::os::fd::FromRawFd as _;
        let fd = with_address(path, |fd, address, length| {
            // SAFETY: as in `bind`.
            if unsafe { libc::connect(fd, address, length) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })?;
        // SAFETY: a connected socket this function made and owns alone.
        return Ok(unsafe { UnixStream::from_raw_fd(fd) });
    }
    UnixStream::connect(path)
}

/// A new socket, and `work` given it with the address of `path`; the socket closed if `work` fails.
#[cfg(target_os = "macos")]
fn with_address(
    path: &Path,
    work: impl FnOnce(libc::c_int, *const libc::sockaddr, libc::socklen_t) -> io::Result<()>,
) -> io::Result<libc::c_int> {
    use std::os::unix::ffi::OsStrExt as _;
    let bytes = path.as_os_str().as_bytes();
    // sun_len, sun_family, the path and its NUL.
    let length = 2 + bytes.len() + 1;
    let Ok(sun_len) = u8::try_from(length) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("the socket's path is {} bytes, past 252", bytes.len())));
    };
    let mut address = [0_u8; 256];
    address[0] = sun_len;
    address[1] = libc::AF_UNIX as u8;
    address[2..2 + bytes.len()].copy_from_slice(bytes);
    // SAFETY: socket and fcntl take plain integers.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above, on the socket just made.
    unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    match work(fd, address.as_ptr().cast(), libc::socklen_t::from(sun_len)) {
        Ok(()) => Ok(fd),
        Err(error) => {
            // SAFETY: the socket is this function's, closed once.
            unsafe { libc::close(fd) };
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_socket_at_a_path_crosses_both_ways() {
        use std::io::{Read as _, Write as _};
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("s.sock");
        let listener = super::bind(&path).expect("bound");
        let mut client = super::connect(&path).expect("connected");
        let (mut served, _) = listener.accept().expect("accepted");
        client.write_all(b"hello").expect("written");
        let mut read = [0; 5];
        served.read_exact(&mut read).expect("read");
        assert_eq!(&read, b"hello");
    }
}
