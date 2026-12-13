//! WinFsp file system over the TG Drive store (path based, case-insensitive).

#![cfg(windows)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use tracing::{info, warn};
use winfsp::filesystem::{
    DirBuffer, DirInfo, DirMarker, FileInfo, FileSecurity, FileSystemContext, OpenFileInfo, VolumeInfo,
    WideNameInfo,
};
use winfsp::host::{FileSystemHost, VolumeParams};
use winfsp::{FspError, U16CStr};
use winfsp_sys::{FILE_ACCESS_RIGHTS, FILE_FLAGS_AND_ATTRIBUTES};

use crate::store::{FsError, Info, Store};

const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034_u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003A_u32 as i32;
const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035_u32 as i32;
const STATUS_DIRECTORY_NOT_EMPTY: i32 = 0xC000_0101_u32 as i32;
const STATUS_MEDIA_WRITE_PROTECTED: i32 = 0xC000_00A2_u32 as i32;
const STATUS_FILE_IS_A_DIRECTORY: i32 = 0xC000_00BA_u32 as i32;
const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103_u32 as i32;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000D_u32 as i32;
const STATUS_UNEXPECTED_IO_ERROR: i32 = 0xC000_00E9_u32 as i32;
const STATUS_END_OF_FILE: i32 = 0xC000_0011_u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005_u32 as i32;

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
const FILE_ATTRIBUTE_READONLY: u32 = 0x01;
const FILE_DIRECTORY_FILE: u32 = 0x01;
const FILE_WRITE_DATA: u32 = 0x02;
const FILE_APPEND_DATA: u32 = 0x04;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const FSP_CLEANUP_DELETE: u32 = 0x01;
const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;

fn nt(code: i32) -> FspError {
    FspError::NTSTATUS(code)
}

fn to_nt(e: FsError) -> FspError {
    match e {
        FsError::NotFound => nt(STATUS_OBJECT_NAME_NOT_FOUND),
        FsError::PathNotFound => nt(STATUS_OBJECT_PATH_NOT_FOUND),
        FsError::Exists => nt(STATUS_OBJECT_NAME_COLLISION),
        FsError::NotEmpty => nt(STATUS_DIRECTORY_NOT_EMPTY),
        FsError::IsDir => nt(STATUS_FILE_IS_A_DIRECTORY),
        FsError::NotDir => nt(STATUS_NOT_A_DIRECTORY),
        FsError::ReadOnly => nt(STATUS_MEDIA_WRITE_PROTECTED),
        FsError::Invalid => nt(STATUS_INVALID_PARAMETER),
        FsError::Io(msg) => {
            warn!("I/O error: {msg}");
            nt(STATUS_UNEXPECTED_IO_ERROR)
        }
    }
}

fn ms_to_filetime(ms: i64) -> u64 {
    if ms <= 0 {
        return FILETIME_UNIX_EPOCH;
    }
    FILETIME_UNIX_EPOCH + (ms as u64) * 10_000
}

fn filetime_to_ms(ft: u64) -> Option<i64> {
    if ft == 0 || ft == u64::MAX || ft < FILETIME_UNIX_EPOCH {
        return None;
    }
    Some(((ft - FILETIME_UNIX_EPOCH) / 10_000) as i64)
}

fn fill(info: &Info, read_only: bool, out: &mut FileInfo) {
    let mut attrs = if info.dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE };
    if read_only && !info.dir {
        attrs |= FILE_ATTRIBUTE_READONLY;
    }
    out.file_attributes = attrs;
    out.reparse_tag = 0;
    out.file_size = if info.dir { 0 } else { info.size };
    out.allocation_size = if info.dir { 0 } else { info.size.div_ceil(4096) * 4096 };
    out.creation_time = ms_to_filetime(info.ctime_ms.min(info.mtime_ms));
    out.last_access_time = ms_to_filetime(info.mtime_ms);
    out.last_write_time = ms_to_filetime(info.mtime_ms);
    out.change_time = ms_to_filetime(info.mtime_ms.max(info.ctime_ms));
    out.index_number = info.id;
    out.hard_links = 0;
    out.ea_size = 0;
}

fn security_descriptor() -> &'static [u8] {
    static SD: OnceLock<Vec<u8>> = OnceLock::new();
    SD.get_or_init(|| {
        use windows::core::w;
        use windows::Win32::Foundation::{LocalFree, HLOCAL};
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::PSECURITY_DESCRIPTOR;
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

fn write_security(buffer: Option<&mut [c_void]>) -> Result<u64, FspError> {
    let sd = security_descriptor();
    if let Some(buf) = buffer {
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

pub struct Handle {
    id: u64,
    dir: bool,
    path: Mutex<String>,
    writing: AtomicBool,
    modified: AtomicBool,
    delete: AtomicBool,
    dir_buffer: DirBuffer,
}

pub struct TgFs {
    store: Arc<Store>,
    label: String,
}

fn wants_write(access: FILE_ACCESS_RIGHTS) -> bool {
    access & (FILE_WRITE_DATA | FILE_APPEND_DATA | GENERIC_WRITE | GENERIC_ALL) != 0
}

impl TgFs {
    fn handle(&self, info: &Info, path: &str) -> Handle {
        Handle {
            id: info.id,
            dir: info.dir,
            path: Mutex::new(path.to_string()),
            writing: AtomicBool::new(false),
            modified: AtomicBool::new(false),
            delete: AtomicBool::new(false),
            dir_buffer: DirBuffer::new(),
        }
    }

    fn begin_write(&self, h: &Handle) -> Result<(), FspError> {
        if h.dir {
            return Err(nt(STATUS_FILE_IS_A_DIRECTORY));
        }
        if !h.writing.swap(true, Ordering::SeqCst) {
            if let Err(e) = self.store.open_write(h.id) {
                h.writing.store(false, Ordering::SeqCst);
                return Err(to_nt(e));
            }
        }
        Ok(())
    }

    fn info_of(&self, h: &Handle, out: &mut FileInfo) -> Result<(), FspError> {
        let info = self.store.info(h.id).map_err(to_nt)?;
        fill(&info, self.store.read_only, out);
        Ok(())
    }
}

impl FileSystemContext for TgFs {
    type FileContext = Handle;

    fn get_security_by_name(
        &self,
        file_name: &U16CStr,
        security_descriptor: Option<&mut [c_void]>,
        _resolver: impl FnOnce(&U16CStr) -> Option<FileSecurity>,
    ) -> winfsp::Result<FileSecurity> {
        let info = self.store.lookup(&file_name.to_string_lossy()).map_err(to_nt)?;
        let mut fi = FileInfo::default();
        fill(&info, self.store.read_only, &mut fi);
        let size = write_security(security_descriptor)?;
        Ok(FileSecurity { reparse: false, sz_security_descriptor: size, attributes: fi.file_attributes })
    }

    fn open(
        &self,
        file_name: &U16CStr,
        _create_options: u32,
        granted_access: FILE_ACCESS_RIGHTS,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Handle> {
        let path = file_name.to_string_lossy();
        let info = self.store.lookup(&path).map_err(to_nt)?;
        fill(&info, self.store.read_only, file_info.as_mut());
        let h = self.handle(&info, &path);
        if !h.dir && wants_write(granted_access) && !self.store.read_only {
            // Large remote files are downloaded here; errors surface on write.
            let _ = self.begin_write(&h);
        }
        Ok(h)
    }

    fn close(&self, h: Handle) {
        if h.writing.load(Ordering::SeqCst) {
            self.store.close_write(h.id, h.modified.load(Ordering::SeqCst));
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
    ) -> winfsp::Result<Handle> {
        let path = file_name.to_string_lossy();
        let dir = create_options & FILE_DIRECTORY_FILE != 0;
        let info = self.store.create(&path, dir).map_err(to_nt)?;
        fill(&info, self.store.read_only, file_info.as_mut());
        let h = self.handle(&info, &path);
        if !dir {
            self.begin_write(&h)?;
            h.modified.store(true, Ordering::SeqCst);
        }
        Ok(h)
    }

    fn cleanup(&self, h: &Handle, _file_name: Option<&U16CStr>, flags: u32) {
        if flags & FSP_CLEANUP_DELETE != 0 || h.delete.load(Ordering::SeqCst) {
            if h.writing.swap(false, Ordering::SeqCst) {
                self.store.close_write(h.id, false);
            }
            if let Err(e) = self.store.remove(h.id) {
                warn!("delete {} failed: {e:?}", h.path.lock().map(|p| p.clone()).unwrap_or_default());
            }
            return;
        }
        // Last handle closed after writing: queue the upload now.
        if h.writing.swap(false, Ordering::SeqCst) {
            self.store.close_write(h.id, h.modified.swap(false, Ordering::SeqCst));
        }
    }

    fn flush(&self, h: Option<&Handle>, file_info: &mut FileInfo) -> winfsp::Result<()> {
        match h {
            Some(h) => self.info_of(h, file_info),
            None => Ok(()),
        }
    }

    fn get_file_info(&self, h: &Handle, file_info: &mut FileInfo) -> winfsp::Result<()> {
        self.info_of(h, file_info)
    }

    fn get_security(&self, _h: &Handle, security_descriptor: Option<&mut [c_void]>) -> winfsp::Result<u64> {
        write_security(security_descriptor)
    }

    fn set_security(
        &self,
        _h: &Handle,
        _security_information: u32,
        _modification_descriptor: winfsp::filesystem::ModificationDescriptor,
    ) -> winfsp::Result<()> {
        Ok(())
    }

    fn overwrite(
        &self,
        h: &Handle,
        _file_attributes: FILE_FLAGS_AND_ATTRIBUTES,
        _replace_file_attributes: bool,
        _allocation_size: u64,
        _extra_buffer: Option<&[u8]>,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        self.begin_write(h)?;
        self.store.set_size(h.id, 0).map_err(to_nt)?;
        h.modified.store(true, Ordering::SeqCst);
        self.info_of(h, file_info)
    }

    fn read_directory(
        &self,
        h: &Handle,
        _pattern: Option<&U16CStr>,
        marker: DirMarker,
        buffer: &mut [u8],
    ) -> winfsp::Result<u32> {
        if marker.is_none() {
            let entries = self.store.list(h.id).map_err(to_nt)?;
            let lock = h.dir_buffer.acquire(true, Some(entries.len() as u32 + 2))?;
            if h.id != crate::index::ROOT {
                if let Ok(me) = self.store.info(h.id) {
                    for dot in [".", ".."] {
                        let mut di: DirInfo = DirInfo::new();
                        fill(&me, self.store.read_only, di.file_info_mut());
                        set_dir_name(&mut di, dot)?;
                        lock.write(&mut di)?;
                    }
                }
            }
            for (name, info) in entries {
                let mut di: DirInfo = DirInfo::new();
                fill(&info, self.store.read_only, di.file_info_mut());
                if set_dir_name(&mut di, name.as_str()).is_err() {
                    continue;
                }
                lock.write(&mut di)?;
            }
        }
        Ok(h.dir_buffer.read(marker, buffer))
    }

    fn rename(&self, h: &Handle, file_name: &U16CStr, new_file_name: &U16CStr, replace_if_exists: bool) -> winfsp::Result<()> {
        let to = new_file_name.to_string_lossy();
        self.store
            .rename(&file_name.to_string_lossy(), &to, replace_if_exists)
            .map_err(to_nt)?;
        if let Ok(mut p) = h.path.lock() {
            *p = to;
        }
        Ok(())
    }

    fn set_basic_info(
        &self,
        h: &Handle,
        _file_attributes: u32,
        _creation_time: u64,
        _last_access_time: u64,
        last_write_time: u64,
        _last_change_time: u64,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if let Some(ms) = filetime_to_ms(last_write_time) {
            self.store.set_mtime(h.id, ms);
        }
        self.info_of(h, file_info)
    }

    fn set_delete(&self, h: &Handle, _file_name: &U16CStr, delete_file: bool) -> winfsp::Result<()> {
        if delete_file {
            if self.store.read_only {
                return Err(nt(STATUS_MEDIA_WRITE_PROTECTED));
            }
            if h.dir && !self.store.is_empty_dir(h.id) {
                return Err(nt(STATUS_DIRECTORY_NOT_EMPTY));
            }
        }
        h.delete.store(delete_file, Ordering::SeqCst);
        Ok(())
    }

    fn set_file_size(&self, h: &Handle, new_size: u64, set_allocation_size: bool, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let current = self.store.info(h.id).map_err(to_nt)?.size;
        let target = if set_allocation_size {
            (new_size < current).then_some(new_size)
        } else {
            (new_size != current).then_some(new_size)
        };
        if let Some(size) = target {
            self.begin_write(h)?;
            self.store.set_size(h.id, size).map_err(to_nt)?;
            h.modified.store(true, Ordering::SeqCst);
        }
        self.info_of(h, file_info)
    }

    fn read(&self, h: &Handle, buffer: &mut [u8], offset: u64) -> winfsp::Result<u32> {
        if h.dir {
            return Err(nt(STATUS_FILE_IS_A_DIRECTORY));
        }
        let n = self.store.read(h.id, offset, buffer).map_err(to_nt)?;
        if n == 0 {
            return Err(nt(STATUS_END_OF_FILE));
        }
        Ok(n as u32)
    }

    fn write(
        &self,
        h: &Handle,
        buffer: &[u8],
        offset: u64,
        write_to_eof: bool,
        constrained_io: bool,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<u32> {
        self.begin_write(h)?;
        let (n, _) = self
            .store
            .write(h.id, offset, buffer, write_to_eof, constrained_io)
            .map_err(to_nt)?;
        h.modified.store(true, Ordering::SeqCst);
        self.info_of(h, file_info)?;
        Ok(n as u32)
    }

    fn get_volume_info(&self, out: &mut VolumeInfo) -> winfsp::Result<()> {
        let (total, free) = self.store.volume();
        out.total_size = total;
        out.free_size = free;
        out.set_volume_label(&self.label);
        Ok(())
    }
}

/// Mounts the store at `drive` and blocks until a stop is requested.
pub fn mount(store: Arc<Store>, drive: &str, label: &str, stop_file: Option<std::path::PathBuf>) -> Result<(), String> {
    let mut params = VolumeParams::new();
    params
        .sector_size(4096)
        .sectors_per_allocation_unit(1)
        .max_component_length(255)
        .volume_creation_time(ms_to_filetime(
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0),
        ))
        .volume_serial_number(0x5447_4452) // "TGDR"
        .file_info_timeout(1000)
        .irp_timeout(600_000)
        .case_sensitive_search(false)
        .case_preserved_names(true)
        .unicode_on_disk(true)
        .persistent_acls(true)
        .read_only_volume(store.read_only)
        .filesystem_name("TGDrive");
    // Network-drive mode: Explorer deletes directly (no $RECYCLE.BIN uploads).
    let share: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    params.prefix(format!("\\tgdrive\\{}", if share.is_empty() { "drive".into() } else { share }));

    // Loads winfsp-x64.dll from the WinFsp install (needed with delay-loading).
    winfsp::winfsp_init().map_err(|_| "WinFsp is not installed or could not be loaded".to_string())?;
    let fs = TgFs { store: store.clone(), label: label.chars().take(32).collect() };
    let mut host = FileSystemHost::new(params, fs).map_err(|e| format!("WinFsp init failed: {e:?}"))?;
    host.mount(drive).map_err(|e| format!("WinFsp mount {drive} failed: {e:?}"))?;
    host.start().map_err(|e| format!("WinFsp start failed: {e:?}"))?;
    info!("TG Drive mounted at {drive}");

    if let Some(f) = &stop_file {
        let _ = std::fs::remove_file(f);
    }
    let stop = Arc::new(AtomicBool::new(false));
    console_stop::install(stop.clone());
    loop {
        std::thread::sleep(Duration::from_millis(500));
        if stop.load(Ordering::SeqCst) || stop_file.as_ref().is_some_and(|f| f.exists()) {
            break;
        }
    }
    if let Some(f) = &stop_file {
        let _ = std::fs::remove_file(f);
    }
    info!("Unmounting {drive}...");
    host.stop();
    host.unmount();
    store.rt.block_on(store.shutdown(Duration::from_secs(600)));
    Ok(())
}

mod console_stop {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};

    static FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();

    unsafe extern "system" fn handler(_ctrl: u32) -> windows::core::BOOL {
        if let Some(f) = FLAG.get() {
            f.store(true, Ordering::SeqCst);
        }
        // Give the main thread time to unmount and finish pending uploads.
        std::thread::sleep(std::time::Duration::from_secs(10));
        true.into()
    }

    pub fn install(flag: Arc<AtomicBool>) {
        let _ = FLAG.set(flag);
        unsafe {
            let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(Some(handler), true);
        }
    }
}
