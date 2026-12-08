// Huginn Client — the native, Discord-like desktop client for the Huginn network.
// Copyright (C) 2026 Artemii Fedotov (n45037)
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as published
// by the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Affero General Public License for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! Minimal `xattr` shim for `zed-async-tar`.
//!
//! GPUI 0.2.2 depends on `zed-async-tar`, which uses `xattr::set` while
//! unpacking tar archives. The upstream `xattr` 0.2.x crate does not build on
//! Linux with current `libc` because it references the macOS-only `ENOATTR`
//! constant on every Unix target.
//!
//! This crate is patched in through `[patch.crates-io]` and implements only the
//! `set` function the tar crate calls. It is not a general-purpose `xattr`
//! replacement.

use std::{ffi::OsStr, io, path::Path};

#[cfg(unix)]
use std::ffi::CString;

#[cfg(unix)]
use std::os::unix::ffi::OsStrExt as _;

/// Sets an extended attribute on the file at `path`.
#[cfg(unix)]
pub fn set<P, N>(path: P, name: N, value: &[u8]) -> io::Result<()>
where
    P: AsRef<Path>,
    N: AsRef<OsStr>,
{
    let path = CString::new(path.as_ref().as_os_str().as_bytes())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let name = CString::new(name.as_ref().as_bytes())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    let result = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };

    #[cfg(target_os = "macos")]
    let result = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };

    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
    let result = {
        let _ = (path, name, value);
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "xattr::set is not implemented for this platform",
        ));
    };

    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sets an extended attribute on the file at `path`.
#[cfg(not(unix))]
pub fn set<P, N>(_path: P, _name: N, _value: &[u8]) -> io::Result<()>
where
    P: AsRef<Path>,
    N: AsRef<OsStr>,
{
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "xattr::set is not implemented for this platform",
    ))
}
