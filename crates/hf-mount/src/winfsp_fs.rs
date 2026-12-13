//! WinFsp backend: serves a `VirtualFs` as a native Windows drive.
//!
//! Works on every Windows edition (Home included) once WinFsp is installed,
//! unlike the NFS backend which needs the "Client for NFS" feature (Pro and up).
//! The drive is mounted in the caller's session, so it is visible in File
//! Explorer without elevation.
//!
//! WinFsp is path based; `VirtualFs` is inode based. Paths are resolved by
//! walking `lookup` from the root, with a case-insensitive fallback because
//! Windows applications expect case-insensitive names.

#![cfg(all(windows, feature = "winfsp"))]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tracing::{debug, info, warn};
use winfsp::filesystem::{
    DirBuffer, DirInfo, DirMarker, FileInfo, FileSecurity, FileSystemContext, OpenFileInfo, VolumeInfo,
    WideNameInfo,
};
use winfsp::host::{FileSystemHost, VolumeParams};
use winfsp::{FspError, U16CStr};
use winfsp_sys::{FILE_ACCESS_RIGHTS, FILE_FLAGS_AND_ATTRIBUTES};

use crate::virtual_fs::inode::{InodeKind, ROOT_INODE};
use crate::virtual_fs::{VirtualFs, VirtualFsAttr, VirtualFsError};

// NTSTATUS values
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034_u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003A_u32 as i32;
const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035_u32 as i32;
const STATUS_DIRECTORY_NOT_EMPTY: i32 = 0xC000_0101_u32 as i32;
const STATUS_ACCESS_DENIED: i32 = 0xC000_0022_u32 as i32;
const STATUS_MEDIA_WRITE_PROTECTED: i32 = 0xC000_00A2_u32 as i32;
const STATUS_FILE_IS_A_DIRECTORY: i32 = 0xC000_00BA_u32 as i32;
const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103_u32 as i32;
const STATUS_DISK_FULL: i32 = 0xC000_007F_u32 as i32;
const STATUS_INVALID_HANDLE: i32 = 0xC000_0008_u32 as i32;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000D_u32 as i32;
const STATUS_NOT_SUPPORTED: i32 = 0xC000_00BB_u32 as i32;
const STATUS_UNEXPECTED_IO_ERROR: i32 = 0xC000_00E9_u32 as i32;
const STATUS_END_OF_FILE: i32 = 0xC000_0011_u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005_u32 as i32;
const STATUS_IO_TIMEOUT: i32 = 0xC000_00B5_u32 as i32;

// Win32 constants
const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x0000_0020;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
const FILE_DIRECTORY_FILE: u32 = 0x0000_0001;
const FILE_WRITE_DATA: u32 = 0x0000_0002;
const FILE_APPEND_DATA: u32 = 0x0000_0004;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const FSP_CLEANUP_DELETE: u32 = 0x01;

/// 100-ns intervals between 1601-01-01 and 1970-01-01.
const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;

fn nt(code: i32) -> FspError {
    FspError::NTSTATUS(code)
}

fn errno_to_nt(e: VirtualFsError) -> FspError {
    let code = match e {
        libc::ENOENT => STATUS_OBJECT_NAME_NOT_FOUND,
        libc::EEXIST => STATUS_OBJECT_NAME_COLLISION,
        libc::ENOTEMPTY => STATUS_DIRECTORY_NOT_EMPTY,
        libc::EACCES | libc::EPERM => STATUS_ACCESS_DENIED,
        libc::EROFS => STATUS_MEDIA_WRITE_PROTECTED,
        libc::EISDIR => STATUS_FILE_IS_A_DIRECTORY,
        libc::ENOTDIR => STATUS_NOT_A_DIRECTORY,
        libc::ENOSPC => STATUS_DISK_FULL,
        libc::EBADF => STATUS_INVALID_HANDLE,
        libc::EINVAL | libc::ENAMETOOLONG => STATUS_INVALID_PARAMETER,
        libc::ENOSYS | libc::EXDEV => STATUS_NOT_SUPPORTED,
        libc::ETIMEDOUT => STATUS_IO_TIMEOUT,
        _ => STATUS_UNEXPECTED_IO_ERROR,
    };
    nt(code)
}

fn to_filetime(t: SystemTime) -> u64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => FILETIME_UNIX_EPOCH + (d.as_nanos() / 100) as u64,
        Err(_) => FILETIME_UNIX_EPOCH,
    }
}

fn from_filetime(ft: u64) -> Option<SystemTime> {
    if ft == 0 || ft == u64::MAX {
        return None;
    }
    let units = ft.checked_sub(FILETIME_UNIX_EPOCH)?;
    Some(UNIX_EPOCH + Duration::from_nanos(units.saturating_mul(100)))
}

fn fill_info(attr: &VirtualFsAttr, read_only: bool, info: &mut FileInfo) {
    let is_dir = attr.kind == InodeKind::Directory;
    let mut attributes = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE };
    if read_only && !is_dir {
        attributes |= FILE_ATTRIBUTE_READONLY;
    }
    if attributes == 0 {
        attributes = FILE_ATTRIBUTE_NORMAL;
    }
    info.file_attributes = attributes;
    info.reparse_tag = 0;
    info.file_size = if is_dir { 0 } else { attr.size };
    info.allocation_size = if is_dir { 0 } else { attr.size.div_ceil(4096) * 4096 };
    info.creation_time = to_filetime(attr.ctime.min(attr.mtime));
    info.last_access_time = to_filetime(attr.atime);
    info.last_write_time = to_filetime(attr.mtime);
    info.change_time = to_filetime(attr.ctime);
    info.index_number = attr.ino;
    info.hard_links = 0;
    info.ea_size = 0;
}

/// Splits "\a\b\c" into ["a", "b", "c"].
fn components(path: &U16CStr) -> Vec<String> {
    path.to_string_lossy()
        .split('\\')
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .collect()
}

/// Self-relative security descriptor granting full access to everyone.
/// Access control is the Windows user session; the bucket token is the real gate.
fn security_descriptor() -> &'static [u8] {
    static SD: OnceLock<Vec<u8>> = OnceLock::new();
    SD.get_or_init(|| {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::PSECURITY_DESCRIPTOR;
        use windows::core::w;
        unsafe {
            let mut psd = PSECURITY_DESCRIPTOR::default();
            let mut len: u32 = 0;
            let sddl = w!("O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;WD)");
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &mut psd, Some(&mut len))
                .is_err()
            {
                return Vec::new();
            }
            let bytes = std::slice::from_raw_parts(psd.0 as *const u8, len as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(psd.0)));
            bytes
        }
    })
}

/// Copies the descriptor into WinFsp's buffer and returns its size.
/// STATUS_BUFFER_OVERFLOW when the buffer is too small (WinFsp retries).
fn write_security(buffer: Option<&mut [c_void]>) -> Result<u64, FspError> {
    let sd = security_descriptor();
    if let Some(buf) = buffer {
        // The slice length is in bytes (c_void is byte-sized here).
        if buf.len() < sd.len() {
            return Err(nt(STATUS_BUFFER_OVERFLOW));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(sd.as_ptr(), buf.as_mut_ptr() as *mut u8, sd.len());
        }
    }
    Ok(sd.len() as u64)
}

/// Sets a directory entry name WITHOUT a trailing NUL. winfsp-rs 0.12's
/// `set_name` appends a NUL and counts it in the length, so Windows would see
/// "name\0" and could not open, rename or delete the entry.
fn set_dir_name(di: &mut DirInfo, name: &str) -> winfsp::Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = OsStr::new(name).encode_wide().collect();
    di.set_name_raw(wide.as_slice())
}

/// Per-handle state.
pub struct HfFileContext {
    ino: u64,
    is_dir: bool,
    /// Open VirtualFs file handle and whether it allows writing. Opened lazily.
    handle: Mutex<Option<(u64, bool)>>,
    modified: AtomicBool,
    delete_on_cleanup: AtomicBool,
    dir_buffer: DirBuffer,
}

pub struct HfFileSystem {
    vfs: Arc<VirtualFs>,
    runtime: tokio::runtime::Handle,
    read_only: bool,
    label: String,
}

impl HfFileSystem {
    fn block<F: std::future::Future>(&self, f: F) -> F::Output {
        self.runtime.block_on(f)
    }

    fn uid_gid(&self) -> (u32, u32) {
        (self.vfs.default_uid(), self.vfs.default_gid())
    }

    /// Looks up `name` in `parent`, falling back to a case-insensitive match.
    fn lookup(&self, parent: u64, name: &str) -> Result<VirtualFsAttr, VirtualFsError> {
        match self.block(self.vfs.lookup(parent, name)) {
            Err(libc::ENOENT) => {
                let entries = self.block(self.vfs.readdir(parent))?;
                let lower = name.to_lowercase();
                match entries.iter().find(|e| e.name.to_lowercase() == lower) {
                    Some(e) => {
                        let real = e.name.clone();
                        self.block(self.vfs.lookup(parent, &real))
                    }
                    None => Err(libc::ENOENT),
                }
            }
            other => other,
        }
    }

    fn resolve(&self, path: &U16CStr) -> Result<VirtualFsAttr, FspError> {
        let mut attr = self.vfs.getattr(ROOT_INODE).map_err(errno_to_nt)?;
        let parts = components(path);
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.iter().enumerate() {
            attr = match self.lookup(attr.ino, part) {
                Ok(a) => a,
                Err(libc::ENOENT) if i < last => return Err(nt(STATUS_OBJECT_PATH_NOT_FOUND)),
                Err(e) => return Err(errno_to_nt(e)),
            };
            if i < last && attr.kind != InodeKind::Directory {
                return Err(nt(STATUS_OBJECT_PATH_NOT_FOUND));
            }
        }
        Ok(attr)
    }

    /// Resolves the parent directory and returns (parent ino, actual child name if it exists, given name).
    fn resolve_parent(&self, path: &U16CStr) -> Result<(u64, String), FspError> {
        let mut parts = components(path);
        let name = parts.pop().ok_or_else(|| nt(STATUS_INVALID_PARAMETER))?;
        let mut ino = ROOT_INODE;
        for part in &parts {
            let attr = self.lookup(ino, part).map_err(|e| {
                if e == libc::ENOENT { nt(STATUS_OBJECT_PATH_NOT_FOUND) } else { errno_to_nt(e) }
            })?;
            if attr.kind != InodeKind::Directory {
                return Err(nt(STATUS_OBJECT_PATH_NOT_FOUND));
            }
            ino = attr.ino;
        }
        Ok((ino, name))
    }

    /// Actual (case-preserved) child name for an existing entry, or the given one.
    fn real_name(&self, parent: u64, name: &str) -> String {
        if self.block(self.vfs.lookup(parent, name)).is_ok() {
            return name.to_string();
        }
        if let Ok(entries) = self.block(self.vfs.readdir(parent)) {
            let lower = name.to_lowercase();
            if let Some(e) = entries.iter().find(|e| e.name.to_lowercase() == lower) {
                return e.name.clone();
            }
        }
        name.to_string()
    }

    fn info_for(&self, ino: u64, info: &mut FileInfo) -> Result<(), FspError> {
        let attr = self.vfs.getattr(ino).map_err(errno_to_nt)?;
        fill_info(&attr, self.read_only, info);
        Ok(())
    }

    /// Returns a handle that allows writing when `write` is true, reopening if needed.
    fn handle(&self, ctx: &HfFileContext, write: bool) -> Result<u64, FspError> {
        let mut guard = ctx.handle.lock().map_err(|_| nt(STATUS_UNEXPECTED_IO_ERROR))?;
        if let Some((fh, writable)) = *guard {
            if writable || !write {
                return Ok(fh);
            }
            // Upgrade a read-only handle: release it and open writable.
            let _ = self.block(self.vfs.release(fh));
            *guard = None;
        }
        let fh = self
            .block(self.vfs.open(ctx.ino, write, false, None))
            .map_err(errno_to_nt)?;
        *guard = Some((fh, write));
        Ok(fh)
    }

    fn wants_write(access: FILE_ACCESS_RIGHTS) -> bool {
        access & (FILE_WRITE_DATA | FILE_APPEND_DATA | GENERIC_WRITE | GENERIC_ALL | MAXIMUM_ALLOWED) != 0
    }

    fn new_context(attr: &VirtualFsAttr) -> HfFileContext {
        HfFileContext {
            ino: attr.ino,
            is_dir: attr.kind == InodeKind::Directory,
            handle: Mutex::new(None),
            modified: AtomicBool::new(false),
            delete_on_cleanup: AtomicBool::new(false),
            dir_buffer: DirBuffer::new(),
        }
    }
}

impl FileSystemContext for HfFileSystem {
    type FileContext = HfFileContext;

    fn get_security_by_name(
        &self,
        file_name: &U16CStr,
        security_descriptor: Option<&mut [c_void]>,
        _reparse_point_resolver: impl FnOnce(&U16CStr) -> Option<FileSecurity>,
    ) -> winfsp::Result<FileSecurity> {
        let attr = self.resolve(file_name)?;
        let mut info = FileInfo::default();
        fill_info(&attr, self.read_only, &mut info);
        let size = write_security(security_descriptor)?;
        Ok(FileSecurity { reparse: false, sz_security_descriptor: size, attributes: info.file_attributes })
    }

    fn open(
        &self,
        file_name: &U16CStr,
        _create_options: u32,
        granted_access: FILE_ACCESS_RIGHTS,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Self::FileContext> {
        let attr = self.resolve(file_name)?;
        fill_info(&attr, self.read_only, file_info.as_mut());
        let ctx = Self::new_context(&attr);
        // Open eagerly only when the caller will write; reads open on demand so
        // Explorer listing files (attribute-only opens) stays cheap.
        if !ctx.is_dir && Self::wants_write(granted_access) && !self.read_only {
            let _ = self.handle(&ctx, true);
        }
        Ok(ctx)
    }

    fn close(&self, context: Self::FileContext) {
        if let Ok(mut guard) = context.handle.lock() {
            if let Some((fh, _)) = guard.take() {
                if let Err(e) = self.block(self.vfs.release(fh)) {
                    warn!("winfsp: release ino={} failed: {}", context.ino, e);
                }
            }
        }
    }

    fn create(
        &self,
        file_name: &U16CStr,
        create_options: u32,
        _granted_access: FILE_ACCESS_RIGHTS,
        _file_attributes: FILE_FLAGS_AND_ATTRIBUTES,
        _security_descriptor: Option<&[c_void]>,
        _allocation_size: u64,
        _extra_buffer: Option<&[u8]>,
        _extra_buffer_is_reparse_point: bool,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Self::FileContext> {
        if self.read_only {
            return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
        }
        let (parent, name) = self.resolve_parent(file_name)?;
        if self.lookup(parent, &name).is_ok() {
            return Err(nt(STATUS_OBJECT_NAME_COLLISION));
        }
        let (uid, gid) = self.uid_gid();
        if create_options & FILE_DIRECTORY_FILE != 0 {
            let attr = self
                .block(self.vfs.mkdir(parent, &name, 0o755, uid, gid))
                .map_err(errno_to_nt)?;
            fill_info(&attr, self.read_only, file_info.as_mut());
            Ok(Self::new_context(&attr))
        } else {
            let (attr, fh) = self
                .block(self.vfs.create(parent, &name, 0o644, uid, gid, None))
                .map_err(errno_to_nt)?;
            fill_info(&attr, self.read_only, file_info.as_mut());
            let ctx = Self::new_context(&attr);
            *ctx.handle.lock().map_err(|_| nt(STATUS_UNEXPECTED_IO_ERROR))? = Some((fh, true));
            ctx.modified.store(true, Ordering::Relaxed);
            Ok(ctx)
        }
    }

    fn cleanup(&self, context: &Self::FileContext, file_name: Option<&U16CStr>, flags: u32) {
        let delete = flags & FSP_CLEANUP_DELETE != 0 || context.delete_on_cleanup.load(Ordering::Relaxed);
        if delete {
            if let Some(name) = file_name {
                // Release our handle first so the inode can go away.
                if let Ok(mut guard) = context.handle.lock() {
                    if let Some((fh, _)) = guard.take() {
                        let _ = self.block(self.vfs.release(fh));
                    }
                }
                match self.resolve_parent(name) {
                    Ok((parent, child)) => {
                        let real = self.real_name(parent, &child);
                        let result = if context.is_dir {
                            self.block(self.vfs.rmdir(parent, &real))
                        } else {
                            self.block(self.vfs.unlink(parent, &real))
                        };
                        if let Err(e) = result {
                            warn!("winfsp: delete {} failed: {}", name.to_string_lossy(), e);
                        }
                    }
                    Err(_) => warn!("winfsp: delete {}: parent not found", name.to_string_lossy()),
                }
            }
            return;
        }
        // Push written data towards the bucket when the last handle is cleaned up.
        if context.modified.swap(false, Ordering::Relaxed) {
            if let Ok(guard) = context.handle.lock() {
                if let Some((fh, true)) = *guard {
                    if let Err(e) = self.block(self.vfs.flush(context.ino, fh, None)) {
                        warn!("winfsp: flush ino={} failed: {}", context.ino, e);
                    }
                }
            }
        }
    }

    fn flush(&self, context: Option<&Self::FileContext>, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let Some(ctx) = context else { return Ok(()) };
        if let Ok(guard) = ctx.handle.lock() {
            if let Some((fh, true)) = *guard {
                self.block(self.vfs.flush(ctx.ino, fh, None)).map_err(errno_to_nt)?;
            }
        }
        self.info_for(ctx.ino, file_info)
    }

    fn get_file_info(&self, context: &Self::FileContext, file_info: &mut FileInfo) -> winfsp::Result<()> {
        self.info_for(context.ino, file_info)
    }

    fn get_security(&self, _context: &Self::FileContext, security_descriptor: Option<&mut [c_void]>) -> winfsp::Result<u64> {
        write_security(security_descriptor)
    }

    fn set_security(
        &self,
        _context: &Self::FileContext,
        _security_information: u32,
        _modification_descriptor: winfsp::filesystem::ModificationDescriptor,
    ) -> winfsp::Result<()> {
        // ACLs are not stored in the bucket; accept and ignore.
        Ok(())
    }

    fn overwrite(
        &self,
        context: &Self::FileContext,
        _file_attributes: FILE_FLAGS_AND_ATTRIBUTES,
        _replace_file_attributes: bool,
        _allocation_size: u64,
        _extra_buffer: Option<&[u8]>,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if self.read_only {
            return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
        }
        // Reopen with truncate so the old content is dropped.
        {
            let mut guard = context.handle.lock().map_err(|_| nt(STATUS_UNEXPECTED_IO_ERROR))?;
            if let Some((fh, _)) = guard.take() {
                let _ = self.block(self.vfs.release(fh));
            }
            let fh = self
                .block(self.vfs.open(context.ino, true, true, None))
                .map_err(errno_to_nt)?;
            *guard = Some((fh, true));
        }
        context.modified.store(true, Ordering::Relaxed);
        self.info_for(context.ino, file_info)
    }

    fn read_directory(
        &self,
        context: &Self::FileContext,
        _pattern: Option<&U16CStr>,
        marker: DirMarker,
        buffer: &mut [u8],
    ) -> winfsp::Result<u32> {
        if marker.is_none() {
            let entries = self.block(self.vfs.readdir(context.ino)).map_err(errno_to_nt)?;
            let lock = context.dir_buffer.acquire(true, Some(entries.len() as u32 + 2))?;
            if context.ino != ROOT_INODE {
                for dot in [".", ".."] {
                    let mut di: DirInfo = DirInfo::new();
                    if let Ok(attr) = self.vfs.getattr(context.ino) {
                        fill_info(&attr, self.read_only, di.file_info_mut());
                    }
                    set_dir_name(&mut di, dot)?;
                    lock.write(&mut di)?;
                }
            }
            for entry in &entries {
                if entry.name == "." || entry.name == ".." {
                    continue;
                }
                let mut di: DirInfo = DirInfo::new();
                match self.vfs.getattr(entry.ino) {
                    Ok(attr) => fill_info(&attr, self.read_only, di.file_info_mut()),
                    Err(_) => {
                        let fi = di.file_info_mut();
                        fi.file_attributes = if entry.kind == InodeKind::Directory {
                            FILE_ATTRIBUTE_DIRECTORY
                        } else {
                            FILE_ATTRIBUTE_ARCHIVE
                        };
                        fi.index_number = entry.ino;
                    }
                }
                if set_dir_name(&mut di, entry.name.as_str()).is_err() {
                    debug!("winfsp: skipping long name {}", entry.name);
                    continue;
                }
                lock.write(&mut di)?;
            }
        }
        Ok(context.dir_buffer.read(marker, buffer))
    }

    fn rename(
        &self,
        _context: &Self::FileContext,
        file_name: &U16CStr,
        new_file_name: &U16CStr,
        replace_if_exists: bool,
    ) -> winfsp::Result<()> {
        if self.read_only {
            return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
        }
        let (parent, name) = self.resolve_parent(file_name)?;
        let real = self.real_name(parent, &name);
        let (new_parent, new_name) = self.resolve_parent(new_file_name)?;
        // A case-only rename of the same entry must not be treated as a collision.
        let same_entry = parent == new_parent && real.to_lowercase() == new_name.to_lowercase();
        if !same_entry && !replace_if_exists && self.lookup(new_parent, &new_name).is_ok() {
            return Err(nt(STATUS_OBJECT_NAME_COLLISION));
        }
        self.block(self.vfs.rename(parent, &real, new_parent, &new_name, !replace_if_exists && !same_entry))
            .map_err(errno_to_nt)
    }

    fn set_basic_info(
        &self,
        context: &Self::FileContext,
        _file_attributes: u32,
        _creation_time: u64,
        last_access_time: u64,
        last_write_time: u64,
        _last_change_time: u64,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        let atime = from_filetime(last_access_time);
        let mtime = from_filetime(last_write_time);
        if !self.read_only && (atime.is_some() || mtime.is_some()) && !context.is_dir {
            if let Err(e) = self.block(self.vfs.setattr(context.ino, None, None, None, None, atime, mtime)) {
                debug!("winfsp: set times ino={} ignored: {}", context.ino, e);
            }
        }
        self.info_for(context.ino, file_info)
    }

    fn set_delete(&self, context: &Self::FileContext, _file_name: &U16CStr, delete_file: bool) -> winfsp::Result<()> {
        if delete_file {
            if self.read_only {
                return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
            }
            if context.is_dir {
                let entries = self.block(self.vfs.readdir(context.ino)).map_err(errno_to_nt)?;
                if entries.iter().any(|e| e.name != "." && e.name != "..") {
                    return Err(nt(STATUS_DIRECTORY_NOT_EMPTY));
                }
            }
        }
        context.delete_on_cleanup.store(delete_file, Ordering::Relaxed);
        Ok(())
    }

    fn set_file_size(
        &self,
        context: &Self::FileContext,
        new_size: u64,
        set_allocation_size: bool,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if self.read_only {
            return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
        }
        let current = self.vfs.getattr(context.ino).map_err(errno_to_nt)?;
        // Allocation size only matters when it cuts the file short.
        let target = if set_allocation_size {
            if new_size < current.size { Some(new_size) } else { None }
        } else if new_size != current.size {
            Some(new_size)
        } else {
            None
        };
        if let Some(size) = target {
            self.handle(context, true)?;
            self.block(self.vfs.setattr(context.ino, Some(size), None, None, None, None, None))
                .map_err(errno_to_nt)?;
            context.modified.store(true, Ordering::Relaxed);
        }
        self.info_for(context.ino, file_info)
    }

    fn read(&self, context: &Self::FileContext, buffer: &mut [u8], offset: u64) -> winfsp::Result<u32> {
        if context.is_dir {
            return Err(nt(STATUS_FILE_IS_A_DIRECTORY));
        }
        let size = self.vfs.getattr(context.ino).map_err(errno_to_nt)?.size;
        if offset >= size {
            return Err(nt(STATUS_END_OF_FILE));
        }
        let fh = self.handle(context, false)?;
        let want = buffer.len().min((size - offset) as usize);
        let mut done = 0usize;
        while done < want {
            let chunk = (want - done).min(u32::MAX as usize) as u32;
            let (data, eof) = self
                .block(self.vfs.read(fh, offset + done as u64, chunk))
                .map_err(errno_to_nt)?;
            if data.is_empty() {
                break;
            }
            buffer[done..done + data.len()].copy_from_slice(&data);
            done += data.len();
            if eof {
                break;
            }
        }
        if done == 0 {
            return Err(nt(STATUS_END_OF_FILE));
        }
        Ok(done as u32)
    }

    fn write(
        &self,
        context: &Self::FileContext,
        buffer: &[u8],
        offset: u64,
        write_to_eof: bool,
        constrained_io: bool,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<u32> {
        if self.read_only {
            return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
        }
        let size = self.vfs.getattr(context.ino).map_err(errno_to_nt)?.size;
        let mut offset = offset;
        let mut len = buffer.len();
        if constrained_io {
            // Paging I/O must not extend the file.
            if offset >= size {
                self.info_for(context.ino, file_info)?;
                return Ok(0);
            }
            len = len.min((size - offset) as usize);
        }
        if write_to_eof {
            offset = size;
        }
        let fh = self.handle(context, true)?;
        let written = self
            .vfs
            .write(context.ino, fh, offset, &buffer[..len])
            .map_err(errno_to_nt)?;
        context.modified.store(true, Ordering::Relaxed);
        self.info_for(context.ino, file_info)?;
        Ok(written)
    }

    fn get_volume_info(&self, out_volume_info: &mut VolumeInfo) -> winfsp::Result<()> {
        let (total, free) = crate::live_status::volume_size();
        out_volume_info.total_size = total;
        out_volume_info.free_size = free;
        out_volume_info.set_volume_label(&self.label);
        Ok(())
    }
}

/// Mounts `vfs` at `mount_point` (a drive letter like "U:") and blocks until
/// the process is asked to stop (Ctrl+C / console close / service stop).
pub fn mount_winfsp(
    vfs: Arc<VirtualFs>,
    runtime: tokio::runtime::Handle,
    mount_point: &str,
    read_only: bool,
    label: &str,
) -> Result<(), String> {
    let mut params = VolumeParams::new();
    params
        .sector_size(4096)
        .sectors_per_allocation_unit(1)
        .max_component_length(255)
        .volume_creation_time(to_filetime(SystemTime::now()))
        .volume_serial_number(0x4846_4452) // "HFDR"
        .file_info_timeout(1000)
        .case_sensitive_search(false)
        .case_preserved_names(true)
        .unicode_on_disk(true)
        .persistent_acls(true)
        .post_cleanup_when_modified_only(false)
        .read_only_volume(read_only)
        .filesystem_name("HFDrive");
    // Network-drive mode (WinFsp.Net): Explorer deletes files directly instead
    // of moving them into a $RECYCLE.BIN folder that would end up in the bucket.
    let share: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let share = if share.is_empty() { "drive".to_string() } else { share };
    params.prefix(format!("\\hfdrive\\{share}"));

    // Loads winfsp-x64.dll from the WinFsp install (needed with delay-loading).
    winfsp::winfsp_init().map_err(|_| "WinFsp is not installed or could not be loaded".to_string())?;
    let fs = HfFileSystem { vfs: vfs.clone(), runtime, read_only, label: label.chars().take(32).collect() };
    let mut host = FileSystemHost::new(params, fs).map_err(|e| format!("WinFsp init failed: {e:?}"))?;
    host.mount(mount_point).map_err(|e| format!("WinFsp mount {mount_point} failed: {e:?}"))?;
    host.start().map_err(|e| format!("WinFsp start failed: {e:?}"))?;
    info!("WinFsp mount active at {}", mount_point);

    // Wait for Ctrl+C / Ctrl+Break / console close / logoff.
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let tx = Mutex::new(Some(tx));
    let _ = ctrlc_like::install(move || {
        if let Ok(mut t) = tx.lock() {
            if let Some(t) = t.take() {
                let _ = t.send(());
            }
        }
    });
    // A front-end without a console (HF Drive) asks for a clean stop by
    // creating this file.
    let stop_file = std::env::var_os("HF_MOUNT_STOP_FILE").map(std::path::PathBuf::from);
    if let Some(f) = &stop_file {
        let _ = std::fs::remove_file(f);
    }
    let shutdown = vfs.shutdown_flag();
    loop {
        if rx.recv_timeout(Duration::from_millis(500)).is_ok() || shutdown.load(Ordering::Relaxed) {
            break;
        }
        if stop_file.as_ref().is_some_and(|f| f.exists()) {
            info!("Stop requested via stop file");
            if let Some(f) = &stop_file {
                let _ = std::fs::remove_file(f);
            }
            break;
        }
    }
    info!("Unmounting {}...", mount_point);
    host.stop();
    host.unmount();
    vfs.shutdown();
    Ok(())
}

/// Minimal console control handler (no extra dependency).
mod ctrlc_like {
    use std::sync::Mutex;

    static HANDLER: Mutex<Option<Box<dyn FnMut() + Send>>> = Mutex::new(None);

    unsafe extern "system" fn on_ctrl(_ctrl_type: u32) -> windows::core::BOOL {
        if let Ok(mut h) = HANDLER.lock() {
            if let Some(f) = h.as_mut() {
                f();
            }
        }
        // Give the main thread time to unmount and flush before Windows kills us.
        std::thread::sleep(std::time::Duration::from_secs(5));
        true.into()
    }

    pub fn install(f: impl FnMut() + Send + 'static) -> Result<(), ()> {
        if let Ok(mut h) = HANDLER.lock() {
            *h = Some(Box::new(f));
        }
        unsafe {
            windows::Win32::System::Console::SetConsoleCtrlHandler(Some(on_ctrl), true).map_err(|_| ())
        }
    }
}
