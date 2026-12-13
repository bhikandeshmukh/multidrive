//! Core of TG Drive: the folder index, local copies and block cache, the
//! background uploader, the index saver and the live status file.
//!
//! - Reading a file that is not cached locally downloads only the 512 KB
//!   chunks that are read (plus a small read-ahead) into a block cache.
//! - Writing makes a full local copy first; changes upload in the background
//!   a couple of seconds after the last handle closes.
//! - Rename/move/mkdir only change the index; nothing is re-uploaded.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::index::{now_ms, Index, Node, Part, ROOT};
use crate::tg::{Remote, CHUNK, PART_SIZE};

/// Errors map to NTSTATUS in fs.rs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    NotFound,
    PathNotFound,
    Exists,
    NotEmpty,
    IsDir,
    NotDir,
    ReadOnly,
    Invalid,
    Io(String),
}

pub type FsResult<T> = Result<T, FsError>;

fn io_err<E: std::fmt::Display>(e: E) -> FsError {
    FsError::Io(e.to_string())
}

#[cfg(windows)]
fn pread(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    f.seek_read(buf, off)
}
#[cfg(unix)]
fn pread(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    f.read_at(buf, off)
}
#[cfg(windows)]
fn pwrite(f: &File, buf: &[u8], off: u64) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    f.seek_write(buf, off)
}
#[cfg(unix)]
fn pwrite(f: &File, buf: &[u8], off: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    f.write_at(buf, off)
}

fn read_full(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        let n = pread(f, &mut buf[done..], off + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

fn write_full(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let n = pwrite(f, &buf[done..], off + done as u64)?;
        if n == 0 {
            return Err(std::io::Error::other("write returned 0"));
        }
        done += n;
    }
    Ok(())
}

/// Local state of a file (not stored in the index).
#[derive(Default, Clone)]
struct Local {
    /// Full local copy exists at files/<id>.data.
    complete: bool,
    /// Local copy has changes not uploaded yet.
    dirty: bool,
    /// Bumped on every change; an upload is only committed if unchanged.
    gen: u64,
    writers: u32,
    last_write: Option<Instant>,
    retry_after: Option<Instant>,
}

#[derive(Serialize, Deserialize, Default)]
struct PersistedState {
    dirty: Vec<u64>,
    complete: Vec<u64>,
    /// Parts each complete copy was made from (to detect remote changes).
    #[serde(default)]
    complete_parts: HashMap<u64, Vec<Part>>,
}

#[derive(Default)]
pub struct Counters {
    pub uploading_files: AtomicU64,
    pub upload_session_bytes: AtomicU64,
    pub upload_session_done: Arc<AtomicU64>,
    pub upload_transfer_total: AtomicU64,
    pub download_total: AtomicU64,
    pub uploaded_files_total: AtomicU64,
    pub uploaded_bytes_total: AtomicU64,
    pub committed_files_total: AtomicU64,
    pub errors_total: AtomicU64,
    pub last_error: Mutex<String>,
}

pub struct Store {
    pub rt: tokio::runtime::Handle,
    tg: Arc<dyn Remote>,
    idx: RwLock<Index>,
    local: Mutex<HashMap<u64, Local>>,
    complete_parts: Mutex<HashMap<u64, Vec<Part>>>,
    files_dir: PathBuf,
    blocks_dir: PathBuf,
    cache_dir: PathBuf,
    cache_limit: u64,
    pub read_only: bool,
    /// Bumped on every index change; the saver uploads when it moved.
    index_rev: AtomicU64,
    saved_rev: AtomicU64,
    local_saved_rev: AtomicU64,
    last_index_change: Mutex<Instant>,
    block_locks: Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>,
    prefetching: Mutex<HashSet<i32>>,
    file_locks: Mutex<HashMap<u64, Arc<Mutex<()>>>>,
    pub counters: Counters,
    pub shutting_down: AtomicBool,
    delete_queue: Mutex<Vec<i32>>,
    part_size: AtomicU64,
}

/// Snapshot of a node for the file system layer.
#[derive(Clone, Debug)]
pub struct Info {
    pub id: u64,
    pub dir: bool,
    pub size: u64,
    pub mtime_ms: i64,
    pub ctime_ms: i64,
}

impl From<&Node> for Info {
    fn from(n: &Node) -> Self {
        Info { id: n.id, dir: n.dir, size: n.size, mtime_ms: n.mtime, ctime_ms: n.ctime }
    }
}

impl Store {
    pub async fn open(tg: Arc<dyn Remote>, cache_dir: &Path, cache_limit: u64, read_only: bool) -> Result<Arc<Store>, String> {
        let files_dir = cache_dir.join("files");
        let blocks_dir = cache_dir.join("blocks");
        fs::create_dir_all(&files_dir).map_err(|e| e.to_string())?;
        fs::create_dir_all(&blocks_dir).map_err(|e| e.to_string())?;

        let local_index = fs::read(cache_dir.join("index.json.gz")).ok().and_then(|d| Index::from_gzip(&d).ok());
        let state: PersistedState = fs::read(cache_dir.join("state.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();

        let remote = tg.load_index().await?;
        let remote_index = match remote {
            Some((_, data)) => match Index::from_gzip(&data) {
                Ok(i) => Some(i),
                Err(e) => {
                    warn!("remote index unreadable ({e}); keeping the local copy");
                    None
                }
            },
            None => None,
        };

        let has_dirty = !state.dirty.is_empty();
        let (index, source) = match (local_index, remote_index) {
            // Unsent local changes win; they are uploaded and the index is saved again.
            (Some(l), _) if has_dirty => (l, "local (unsent changes)"),
            (_, Some(r)) => (r, "Telegram"),
            (Some(l), None) => (l, "local"),
            (None, None) => (Index::new(), "new"),
        };
        info!("Index loaded from {source}: {} entries", index.nodes.len());

        let mut local = HashMap::new();
        let mut complete_parts = HashMap::new();
        for id in &state.dirty {
            if index.get(*id).is_some() && files_dir.join(format!("{id}.data")).exists() {
                local.insert(*id, Local { complete: true, dirty: true, gen: 1, ..Default::default() });
            }
        }
        for id in &state.complete {
            let Some(node) = index.get(*id) else { continue };
            let path = files_dir.join(format!("{id}.data"));
            let parts_match = state.complete_parts.get(id).is_some_and(|p| *p == node.parts);
            if path.exists() && (parts_match || local.get(id).is_some_and(|l| l.dirty)) {
                local.entry(*id).or_insert(Local { complete: true, ..Default::default() }).complete = true;
                complete_parts.insert(*id, node.parts.clone());
            } else if !local.get(id).is_some_and(|l| l.dirty) {
                let _ = fs::remove_file(path);
            }
        }

        let store = Arc::new(Store {
            rt: tokio::runtime::Handle::current(),
            tg,
            idx: RwLock::new(index),
            local: Mutex::new(local),
            complete_parts: Mutex::new(complete_parts),
            files_dir,
            blocks_dir,
            cache_dir: cache_dir.to_path_buf(),
            cache_limit,
            read_only,
            index_rev: AtomicU64::new(if source == "new" || has_dirty { 1 } else { 0 }),
            saved_rev: AtomicU64::new(0),
            local_saved_rev: AtomicU64::new(0),
            last_index_change: Mutex::new(Instant::now() - Duration::from_secs(60)),
            block_locks: Mutex::new(HashMap::new()),
            prefetching: Mutex::new(HashSet::new()),
            file_locks: Mutex::new(HashMap::new()),
            counters: Counters::default(),
            shutting_down: AtomicBool::new(false),
            delete_queue: Mutex::new(Vec::new()),
            part_size: AtomicU64::new(PART_SIZE),
        });
        store.persist_local();
        Ok(store)
    }

    // ---------------------------------------------------------------------
    // helpers
    // ---------------------------------------------------------------------

    fn data_path(&self, id: u64) -> PathBuf {
        self.files_dir.join(format!("{id}.data"))
    }

    fn mark_index_changed(&self) {
        self.index_rev.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut t) = self.last_index_change.lock() {
            *t = Instant::now();
        }
    }

    fn file_lock(&self, id: u64) -> Arc<Mutex<()>> {
        let mut m = self.file_locks.lock().expect("file locks");
        m.entry(id).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }

    pub fn record_error(&self, msg: &str) {
        error!("{msg}");
        self.counters.errors_total.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut e) = self.counters.last_error.lock() {
            *e = msg.chars().take(300).collect();
        }
    }

    /// Saves the local index and state (cheap; called by the background loop).
    fn persist_local(&self) {
        let rev = self.index_rev.load(Ordering::SeqCst);
        let data = match self.idx.read() {
            Ok(i) => i.to_gzip(),
            Err(_) => return,
        };
        let tmp = self.cache_dir.join("index.json.gz.tmp");
        if fs::write(&tmp, &data).is_ok() {
            let _ = fs::rename(&tmp, self.cache_dir.join("index.json.gz"));
        }
        let state = {
            let local = self.local.lock().expect("local");
            let parts = self.complete_parts.lock().expect("parts");
            PersistedState {
                dirty: local.iter().filter(|(_, l)| l.dirty).map(|(id, _)| *id).collect(),
                complete: local.iter().filter(|(_, l)| l.complete).map(|(id, _)| *id).collect(),
                complete_parts: parts.clone(),
            }
        };
        if let Ok(json) = serde_json::to_vec(&state) {
            let tmp = self.cache_dir.join("state.json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, self.cache_dir.join("state.json"));
            }
        }
        self.local_saved_rev.store(rev, Ordering::SeqCst);
    }

    // ---------------------------------------------------------------------
    // namespace
    // ---------------------------------------------------------------------

    pub fn lookup(&self, path: &str) -> FsResult<Info> {
        let idx = self.idx.read().map_err(io_err)?;
        if path.trim_matches(['\\', '/']).is_empty() {
            return idx.get(ROOT).map(Info::from).ok_or(FsError::NotFound);
        }
        match idx.resolve(path) {
            Some(id) => idx.get(id).map(Info::from).ok_or(FsError::NotFound),
            None if idx.resolve_parent(path).is_some() => Err(FsError::NotFound),
            None => Err(FsError::PathNotFound),
        }
    }

    pub fn info(&self, id: u64) -> FsResult<Info> {
        let idx = self.idx.read().map_err(io_err)?;
        idx.get(id).map(Info::from).ok_or(FsError::NotFound)
    }

    pub fn list(&self, dir: u64) -> FsResult<Vec<(String, Info)>> {
        let idx = self.idx.read().map_err(io_err)?;
        let node = idx.get(dir).ok_or(FsError::NotFound)?;
        if !node.dir {
            return Err(FsError::NotDir);
        }
        Ok(idx.children(dir).into_iter().map(|n| (n.name.clone(), Info::from(n))).collect())
    }

    pub fn is_empty_dir(&self, dir: u64) -> bool {
        self.idx.read().map(|i| i.is_empty_dir(dir)).unwrap_or(false)
    }

    pub fn create(&self, path: &str, dir: bool) -> FsResult<Info> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        let mut idx = self.idx.write().map_err(io_err)?;
        let (parent, name) = idx.resolve_parent(path).ok_or(FsError::PathNotFound)?;
        if name.is_empty() || name.len() > 255 {
            return Err(FsError::Invalid);
        }
        if idx.child(parent, &name).is_some() {
            return Err(FsError::Exists);
        }
        let id = idx.create(parent, &name, dir);
        let info = Info::from(idx.get(id).ok_or(FsError::NotFound)?);
        drop(idx);
        if !dir {
            File::create(self.data_path(id)).map_err(io_err)?;
            let mut local = self.local.lock().map_err(io_err)?;
            local.insert(id, Local { complete: true, dirty: true, gen: 1, last_write: Some(Instant::now()), ..Default::default() });
        }
        self.mark_index_changed();
        Ok(info)
    }

    pub fn remove(&self, id: u64) -> FsResult<()> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        if id == ROOT {
            return Err(FsError::Invalid);
        }
        let removed = {
            let mut idx = self.idx.write().map_err(io_err)?;
            let node = idx.get(id).ok_or(FsError::NotFound)?;
            if node.dir && !idx.is_empty_dir(id) {
                return Err(FsError::NotEmpty);
            }
            idx.remove(id)
        };
        self.forget_nodes(&removed);
        self.mark_index_changed();
        Ok(())
    }

    fn forget_nodes(&self, removed: &[Node]) {
        let mut msgs = Vec::new();
        {
            let mut local = self.local.lock().expect("local");
            let mut parts = self.complete_parts.lock().expect("parts");
            for n in removed {
                msgs.extend(n.parts.iter().map(|p| p.msg));
                local.remove(&n.id);
                parts.remove(&n.id);
                let _ = fs::remove_file(self.data_path(n.id));
            }
        }
        for m in &msgs {
            let _ = fs::remove_file(self.blocks_dir.join(format!("{m}.bin")));
            let _ = fs::remove_file(self.blocks_dir.join(format!("{m}.map")));
        }
        if !msgs.is_empty() {
            self.delete_queue.lock().expect("delete queue").extend(msgs);
        }
    }

    pub fn rename(&self, from: &str, to: &str, replace: bool) -> FsResult<()> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        let removed = {
            let mut idx = self.idx.write().map_err(io_err)?;
            let id = idx.resolve(from).ok_or(FsError::NotFound)?;
            let (new_parent, new_name) = idx.resolve_parent(to).ok_or(FsError::PathNotFound)?;
            if idx.is_ancestor(id, new_parent) {
                return Err(FsError::Invalid);
            }
            let mut removed = Vec::new();
            if let Some(existing) = idx.child(new_parent, &new_name) {
                if existing != id {
                    if !replace {
                        return Err(FsError::Exists);
                    }
                    let target = idx.get(existing).ok_or(FsError::NotFound)?;
                    if target.dir {
                        return Err(FsError::IsDir);
                    }
                    removed = idx.remove(existing);
                }
            }
            idx.rename(id, new_parent, &new_name);
            removed
        };
        self.forget_nodes(&removed);
        self.mark_index_changed();
        Ok(())
    }

    pub fn set_mtime(&self, id: u64, mtime_ms: i64) {
        if self.read_only {
            return;
        }
        if let Ok(mut idx) = self.idx.write() {
            if let Some(n) = idx.get_mut(id) {
                if n.mtime != mtime_ms {
                    n.mtime = mtime_ms;
                    drop(idx);
                    self.mark_index_changed();
                }
            }
        }
    }

    // ---------------------------------------------------------------------
    // writing
    // ---------------------------------------------------------------------

    /// Makes sure a full local copy exists (downloads it if needed).
    fn ensure_local(&self, id: u64) -> FsResult<()> {
        let lock = self.file_lock(id);
        let _g = lock.lock().map_err(io_err)?;
        if self.local.lock().map_err(io_err)?.get(&id).is_some_and(|l| l.complete) {
            return Ok(());
        }
        let (size, parts) = {
            let idx = self.idx.read().map_err(io_err)?;
            let n = idx.get(id).ok_or(FsError::NotFound)?;
            if n.dir {
                return Err(FsError::IsDir);
            }
            (n.size.min(n.uploaded_size()), n.parts.clone())
        };
        let tmp = self.files_dir.join(format!("{id}.tmp"));
        let f = File::create(&tmp).map_err(io_err)?;
        let mut buf = vec![0u8; 8 * 1024 * 1024];
        let mut off = 0u64;
        while off < size {
            let want = ((size - off) as usize).min(buf.len());
            let n = self.read_remote(&parts, &mut buf[..want], off, false)?;
            if n == 0 {
                return Err(FsError::Io("unexpected end of remote file".into()));
            }
            write_full(&f, &buf[..n], off).map_err(io_err)?;
            off += n as u64;
        }
        drop(f);
        fs::rename(&tmp, self.data_path(id)).map_err(io_err)?;
        self.local.lock().map_err(io_err)?.entry(id).or_default().complete = true;
        self.complete_parts.lock().map_err(io_err)?.insert(id, parts);
        Ok(())
    }

    pub fn open_write(&self, id: u64) -> FsResult<()> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        self.ensure_local(id)?;
        self.local.lock().map_err(io_err)?.entry(id).or_default().writers += 1;
        Ok(())
    }

    pub fn close_write(&self, id: u64, modified: bool) {
        if let Ok(mut local) = self.local.lock() {
            if let Some(l) = local.get_mut(&id) {
                l.writers = l.writers.saturating_sub(1);
                if modified {
                    l.dirty = true;
                    l.gen += 1;
                    l.last_write = Some(Instant::now());
                }
            }
        }
    }

    fn touch_written(&self, id: u64, new_size: u64) {
        if let Ok(mut idx) = self.idx.write() {
            if let Some(n) = idx.get_mut(id) {
                n.size = new_size;
                n.mtime = now_ms();
            }
        }
        if let Ok(mut local) = self.local.lock() {
            let l = local.entry(id).or_default();
            l.dirty = true;
            l.gen += 1;
            l.last_write = Some(Instant::now());
        }
        self.mark_index_changed();
    }

    pub fn write(&self, id: u64, offset: u64, data: &[u8], append: bool, constrained: bool) -> FsResult<(usize, u64)> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        self.ensure_local(id)?;
        let size = self.info(id)?.size;
        let offset = if append { size } else { offset };
        let mut len = data.len();
        if constrained {
            if offset >= size {
                return Ok((0, size));
            }
            len = len.min((size - offset) as usize);
        }
        let f = OpenOptions::new().write(true).open(self.data_path(id)).map_err(io_err)?;
        write_full(&f, &data[..len], offset).map_err(io_err)?;
        let new_size = size.max(offset + len as u64);
        self.touch_written(id, new_size);
        Ok((len, new_size))
    }

    pub fn set_size(&self, id: u64, size: u64) -> FsResult<()> {
        if self.read_only {
            return Err(FsError::ReadOnly);
        }
        self.ensure_local(id)?;
        let f = OpenOptions::new().write(true).open(self.data_path(id)).map_err(io_err)?;
        f.set_len(size).map_err(io_err)?;
        self.touch_written(id, size);
        Ok(())
    }

    // ---------------------------------------------------------------------
    // reading
    // ---------------------------------------------------------------------

    pub fn read(&self, id: u64, offset: u64, buf: &mut [u8]) -> FsResult<usize> {
        let (size, parts) = {
            let idx = self.idx.read().map_err(io_err)?;
            let n = idx.get(id).ok_or(FsError::NotFound)?;
            if n.dir {
                return Err(FsError::IsDir);
            }
            (n.size, n.parts.clone())
        };
        if offset >= size {
            return Ok(0);
        }
        let want = buf.len().min((size - offset) as usize);
        let complete = self.local.lock().map_err(io_err)?.get(&id).is_some_and(|l| l.complete);
        if complete {
            let f = File::open(self.data_path(id)).map_err(io_err)?;
            return read_full(&f, &mut buf[..want], offset).map_err(io_err);
        }
        self.read_remote(&parts, &mut buf[..want], offset, true)
    }

    fn block_lock(&self, msg: i32) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = self.block_locks.lock().expect("block locks");
        m.entry(msg).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
    }

    /// Reads from the uploaded parts through the block cache.
    fn read_remote(&self, parts: &[Part], buf: &mut [u8], offset: u64, prefetch: bool) -> FsResult<usize> {
        let mut done = 0usize;
        let mut part_start = 0u64;
        for part in parts {
            let part_end = part_start + part.size;
            let pos = offset + done as u64;
            if done >= buf.len() {
                break;
            }
            if pos >= part_end {
                part_start = part_end;
                continue;
            }
            let in_part = pos - part_start;
            let len = ((part.size - in_part) as usize).min(buf.len() - done);
            self.read_part(part, in_part, &mut buf[done..done + len], prefetch)?;
            done += len;
            part_start = part_end;
        }
        Ok(done)
    }

    fn read_part(&self, part: &Part, offset: u64, buf: &mut [u8], prefetch: bool) -> FsResult<()> {
        let first = offset / CHUNK;
        let last = (offset + buf.len() as u64 - 1) / CHUNK;
        let last_chunk_of_part = (part.size.saturating_sub(1)) / CHUNK;
        self.rt.block_on(self.fetch_chunks(part.msg, part.size, first, last))?;

        let bin = self.blocks_dir.join(format!("{}.bin", part.msg));
        let f = File::open(&bin).map_err(io_err)?;
        let n = read_full(&f, buf, offset).map_err(io_err)?;
        if n < buf.len() {
            return Err(FsError::Io("block cache short read".into()));
        }
        if prefetch && last < last_chunk_of_part {
            self.spawn_prefetch(part.clone(), last + 1, (last + 8).min(last_chunk_of_part));
        }
        Ok(())
    }

    fn chunk_map(&self, msg: i32, chunks: u64) -> Vec<u8> {
        let path = self.blocks_dir.join(format!("{msg}.map"));
        let mut map = fs::read(path).unwrap_or_default();
        map.resize(chunks as usize, 0);
        map
    }

    /// Downloads the missing chunks in `first..=last` into the block cache.
    async fn fetch_chunks(&self, msg: i32, part_size: u64, first: u64, last: u64) -> FsResult<()> {
        let chunks = part_size.div_ceil(CHUNK).max(1);
        let lock = self.block_lock(msg);
        let _g = lock.lock().await;
        let mut map = self.chunk_map(msg, chunks);
        let missing: Vec<u64> = (first..=last.min(chunks - 1)).filter(|c| map[*c as usize] == 0).collect();
        if missing.is_empty() {
            return Ok(());
        }
        let bin = self.blocks_dir.join(format!("{msg}.bin"));
        let f = OpenOptions::new().create(true).write(true).truncate(false).open(&bin).map_err(io_err)?;
        // Download contiguous runs of missing chunks.
        let mut i = 0;
        while i < missing.len() {
            let start = missing[i];
            let mut end = start;
            while i + 1 < missing.len() && missing[i + 1] == end + 1 {
                i += 1;
                end += 1;
            }
            i += 1;
            let data = self.tg.download_chunks(msg, start, end).await.map_err(FsError::Io)?;
            for (k, chunk) in data.iter().enumerate() {
                let c = start + k as u64;
                write_full(&f, chunk, c * CHUNK).map_err(io_err)?;
                map[c as usize] = 1;
                self.counters.download_total.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            }
            if (data.len() as u64) < end - start + 1 {
                return Err(FsError::Io(format!("message {msg}: fewer chunks than expected")));
            }
        }
        drop(f);
        fs::write(self.blocks_dir.join(format!("{msg}.map")), &map).map_err(io_err)?;
        Ok(())
    }

    fn spawn_prefetch(&self, part: Part, first: u64, last: u64) {
        {
            let mut p = self.prefetching.lock().expect("prefetching");
            if !p.insert(part.msg) {
                return;
            }
        }
        let store = STORE.get().cloned();
        self.rt.spawn(async move {
            if let Some(store) = store {
                let _ = store.fetch_chunks(part.msg, part.size, first, last).await;
                store.prefetching.lock().expect("prefetching").remove(&part.msg);
            }
        });
    }

    // ---------------------------------------------------------------------
    // background work
    // ---------------------------------------------------------------------

    pub fn volume(&self) -> (u64, u64) {
        // Telegram has no fixed quota; show 10 TB free on top of what is used.
        const FREE: u64 = 10 * 1000 * 1000 * 1000 * 1000;
        let used = self.idx.read().map(|i| i.used_bytes()).unwrap_or(0);
        (used + FREE, FREE)
    }

    fn pending(&self) -> (u64, u64) {
        let ids: Vec<u64> = self
            .local
            .lock()
            .map(|l| l.iter().filter(|(_, s)| s.dirty).map(|(id, _)| *id).collect())
            .unwrap_or_default();
        let idx = match self.idx.read() {
            Ok(i) => i,
            Err(_) => return (0, 0),
        };
        let bytes = ids.iter().filter_map(|id| idx.get(*id)).map(|n| n.size).sum();
        (ids.len() as u64, bytes)
    }

    /// Picks the next file to upload: dirty, closed, quiet for 2 s.
    fn next_upload(&self) -> Option<(u64, u64)> {
        let local = self.local.lock().ok()?;
        local
            .iter()
            .filter(|(_, l)| {
                l.dirty
                    && l.writers == 0
                    && l.last_write.is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                    && l.retry_after.is_none_or(|t| Instant::now() >= t)
            })
            .map(|(id, l)| (*id, l.gen))
            .min_by_key(|(id, _)| *id)
    }

    async fn upload_one(&self, id: u64, gen: u64) {
        let path = self.data_path(id);
        let size = match fs::metadata(&path) {
            Ok(m) => m.len(),
            Err(e) => {
                // The node was deleted, or the local copy vanished.
                if self.idx.read().map(|i| i.get(id).is_none()).unwrap_or(true) {
                    self.local.lock().expect("local").remove(&id);
                } else {
                    self.record_error(&format!("local copy of file {id} missing: {e}"));
                    self.local.lock().expect("local").entry(id).or_default().dirty = false;
                }
                return;
            }
        };
        let caption = self.idx.read().map(|i| i.path_of(id)).unwrap_or_default();
        let c = &self.counters;
        c.uploading_files.store(1, Ordering::Relaxed);
        c.upload_session_bytes.store(size, Ordering::Relaxed);
        c.upload_session_done.store(0, Ordering::Relaxed);
        let before = c.upload_session_done.load(Ordering::Relaxed);

        let mut new_parts = Vec::new();
        let mut failed = None;
        let mut off = 0u64;
        let mut k = 0;
        while off < size {
            let len = (size - off).min(self.part_size.load(Ordering::Relaxed));
            let name = format!("{id}-{gen}-{k}.bin");
            match self
                .tg
                .upload_range(&path, off, len, &name, &caption, c.upload_session_done.clone())
                .await
            {
                Ok(msg) => new_parts.push(Part { msg, size: len }),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
            off += len;
            k += 1;
        }
        let sent = c.upload_session_done.load(Ordering::Relaxed).saturating_sub(before);
        c.upload_transfer_total.fetch_add(sent, Ordering::Relaxed);
        c.uploading_files.store(0, Ordering::Relaxed);
        c.upload_session_bytes.store(0, Ordering::Relaxed);
        c.upload_session_done.store(0, Ordering::Relaxed);

        if let Some(e) = failed {
            self.record_error(&format!("Upload of {caption} failed: {e}"));
            if let Ok(mut local) = self.local.lock() {
                if let Some(l) = local.get_mut(&id) {
                    l.retry_after = Some(Instant::now() + Duration::from_secs(30));
                }
            }
            let stale: Vec<i32> = new_parts.iter().map(|p| p.msg).collect();
            self.delete_queue.lock().expect("delete queue").extend(stale);
            return;
        }

        // Commit only if nothing changed while uploading.
        let stale: Vec<i32>;
        let committed = {
            let mut idx = self.idx.write().expect("index");
            let mut local = self.local.lock().expect("local");
            match (idx.get_mut(id), local.get_mut(&id)) {
                (Some(node), Some(l)) if l.gen == gen => {
                    stale = std::mem::replace(&mut node.parts, new_parts.clone()).into_iter().map(|p| p.msg).collect();
                    node.size = size;
                    l.dirty = false;
                    l.retry_after = None;
                    true
                }
                _ => {
                    stale = new_parts.iter().map(|p| p.msg).collect();
                    false
                }
            }
        };
        if committed {
            self.complete_parts.lock().expect("parts").insert(id, new_parts);
            c.uploaded_files_total.fetch_add(1, Ordering::Relaxed);
            c.uploaded_bytes_total.fetch_add(size, Ordering::Relaxed);
            c.committed_files_total.fetch_add(1, Ordering::Relaxed);
            info!("Uploaded {caption} ({size} bytes)");
            self.mark_index_changed();
        }
        if !stale.is_empty() {
            self.delete_queue.lock().expect("delete queue").extend(stale);
        }
    }

    async fn save_index_if_needed(&self, force: bool) {
        let rev = self.index_rev.load(Ordering::SeqCst);
        if rev == self.saved_rev.load(Ordering::SeqCst) {
            return;
        }
        let quiet = self.last_index_change.lock().map(|t| t.elapsed() >= Duration::from_secs(3)).unwrap_or(true);
        if !quiet && !force {
            return;
        }
        // The remote index only references uploaded content.
        let data = {
            let idx = self.idx.read().expect("index");
            let local = self.local.lock().expect("local");
            let mut snapshot = idx.clone();
            for (id, l) in local.iter() {
                if l.dirty {
                    if let Some(n) = snapshot.get_mut(*id) {
                        n.size = n.uploaded_size();
                    }
                }
            }
            snapshot.to_gzip()
        };
        match self.tg.save_index(data).await {
            Ok(_) => {
                self.saved_rev.store(rev, Ordering::SeqCst);
            }
            Err(e) => self.record_error(&format!("Saving the folder index failed: {e}")),
        }
    }

    async fn flush_deletes(&self) {
        let ids: Vec<i32> = std::mem::take(&mut *self.delete_queue.lock().expect("delete queue"));
        if ids.is_empty() {
            return;
        }
        if let Err(e) = self.tg.delete(&ids).await {
            warn!("deleting old messages failed ({e}); will retry");
            self.delete_queue.lock().expect("delete queue").extend(ids);
        }
    }

    /// Removes cached blocks and clean local copies, oldest first, above the limit.
    fn evict_cache(&self) {
        let mut entries: Vec<(SystemTime, u64, PathBuf, Option<u64>, Option<i32>)> = Vec::new();
        let mut total = 0u64;
        let protected: HashSet<u64> = self
            .local
            .lock()
            .map(|l| l.iter().filter(|(_, s)| s.dirty || s.writers > 0).map(|(id, _)| *id).collect())
            .unwrap_or_default();
        if let Ok(rd) = fs::read_dir(&self.files_dir) {
            for e in rd.flatten() {
                let Ok(meta) = e.metadata() else { continue };
                total += meta.len();
                let name = e.file_name().to_string_lossy().to_string();
                let Some(id) = name.strip_suffix(".data").and_then(|s| s.parse::<u64>().ok()) else { continue };
                if protected.contains(&id) {
                    continue;
                }
                entries.push((meta.modified().unwrap_or(UNIX_EPOCH), meta.len(), e.path(), Some(id), None));
            }
        }
        if let Ok(rd) = fs::read_dir(&self.blocks_dir) {
            for e in rd.flatten() {
                let Ok(meta) = e.metadata() else { continue };
                total += meta.len();
                let name = e.file_name().to_string_lossy().to_string();
                let Some(msg) = name.strip_suffix(".bin").and_then(|s| s.parse::<i32>().ok()) else { continue };
                entries.push((meta.modified().unwrap_or(UNIX_EPOCH), meta.len(), e.path(), None, Some(msg)));
            }
        }
        if total <= self.cache_limit {
            return;
        }
        entries.sort_by_key(|e| e.0);
        let target = self.cache_limit / 10 * 9;
        for (_, len, path, id, msg) in entries {
            if total <= target {
                break;
            }
            if let Some(msg) = msg {
                let lock = self.block_lock(msg);
                let guard = lock.try_lock();
                if guard.is_ok() {
                    let _ = fs::remove_file(&path);
                    let _ = fs::remove_file(self.blocks_dir.join(format!("{msg}.map")));
                    total = total.saturating_sub(len);
                }
                drop(guard);
            } else if let Some(id) = id {
                let lock = self.file_lock(id);
                let guard = lock.try_lock();
                if guard.is_ok() {
                    let mut local = self.local.lock().expect("local");
                    if !local.get(&id).is_some_and(|l| l.dirty || l.writers > 0) {
                        local.remove(&id);
                        self.complete_parts.lock().expect("parts").remove(&id);
                        let _ = fs::remove_file(&path);
                        total = total.saturating_sub(len);
                    }
                }
                drop(guard);
            }
        }
    }

    fn write_status(&self, path: &Path) {
        let (pending_files, pending_bytes) = self.pending();
        let (quota, free) = self.volume();
        let c = &self.counters;
        let last_error = c.last_error.lock().map(|e| e.clone()).unwrap_or_default();
        let esc: String = last_error
            .chars()
            .map(|ch| match ch {
                '"' => '\'',
                '\\' => '/',
                c if (c as u32) < 0x20 => ' ',
                c => c,
            })
            .collect();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let body = format!(
            "{{\"pending_files\":{},\"pending_bytes\":{},\"uploading_files\":{},\"upload_session_bytes\":{},\
             \"upload_session_done\":{},\"upload_transfer_total\":{},\"download_total\":{},\
             \"uploaded_files_total\":{},\"uploaded_bytes_total\":{},\"committed_files_total\":{},\
             \"errors_total\":{},\"last_error\":\"{}\",\"quota_bytes\":{},\"free_bytes\":{},\"updated_unix\":{}}}",
            pending_files,
            pending_bytes,
            c.uploading_files.load(Ordering::Relaxed),
            c.upload_session_bytes.load(Ordering::Relaxed),
            c.upload_session_done.load(Ordering::Relaxed),
            c.upload_transfer_total.load(Ordering::Relaxed) + c.upload_session_done.load(Ordering::Relaxed),
            c.download_total.load(Ordering::Relaxed),
            c.uploaded_files_total.load(Ordering::Relaxed),
            c.uploaded_bytes_total.load(Ordering::Relaxed),
            c.committed_files_total.load(Ordering::Relaxed),
            c.errors_total.load(Ordering::Relaxed),
            esc,
            quota,
            free,
            now
        );
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, body).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }

    /// Runs uploads, index saves, deletes, cache eviction and the status file.
    pub fn spawn_background(self: &Arc<Self>, status_file: Option<PathBuf>) {
        let _ = STORE.set(self.clone());
        let store = self.clone();
        self.rt.spawn(async move {
            loop {
                if store.shutting_down.load(Ordering::Relaxed) {
                    break;
                }
                while let Some((id, gen)) = store.next_upload() {
                    store.upload_one(id, gen).await;
                    if store.shutting_down.load(Ordering::Relaxed) {
                        break;
                    }
                }
                store.save_index_if_needed(false).await;
                store.flush_deletes().await;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        let store = self.clone();
        self.rt.spawn(async move {
            let mut ticks = 0u64;
            loop {
                if let Some(p) = &status_file {
                    store.write_status(p);
                }
                if store.index_rev.load(Ordering::SeqCst) != store.local_saved_rev.load(Ordering::SeqCst) {
                    store.persist_local();
                }
                ticks += 1;
                if ticks % 300 == 0 {
                    let s = store.clone();
                    let _ = tokio::task::spawn_blocking(move || s.evict_cache()).await;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
    }

    /// Finishes pending uploads (up to `timeout`) and saves the index.
    pub async fn shutdown(&self, timeout: Duration) {
        info!("Finishing pending uploads...");
        let deadline = Instant::now() + timeout;
        // Treat closed files as quiet so they upload now.
        if let Ok(mut local) = self.local.lock() {
            for l in local.values_mut() {
                l.last_write = None;
                l.retry_after = None;
                l.writers = 0;
            }
        }
        while Instant::now() < deadline {
            match self.next_upload() {
                Some((id, gen)) => self.upload_one(id, gen).await,
                None => break,
            }
        }
        self.shutting_down.store(true, Ordering::Relaxed);
        self.save_index_if_needed(true).await;
        self.flush_deletes().await;
        self.persist_local();
        info!("Shutdown complete.");
    }
}

static STORE: std::sync::OnceLock<Arc<Store>> = std::sync::OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tg::Remote;
    use std::sync::atomic::AtomicI32;

    #[derive(Default)]
    struct MemRemote {
        docs: Mutex<HashMap<i32, Vec<u8>>>,
        next: AtomicI32,
        index_msg: AtomicI32,
    }

    #[async_trait::async_trait]
    impl Remote for MemRemote {
        async fn load_index(&self) -> Result<Option<(i32, Vec<u8>)>, String> {
            let id = self.index_msg.load(Ordering::SeqCst);
            Ok(self.docs.lock().unwrap().get(&id).cloned().map(|d| (id, d)))
        }
        async fn save_index(&self, data: Vec<u8>) -> Result<i32, String> {
            let mut id = self.index_msg.load(Ordering::SeqCst);
            if id == 0 {
                id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
                self.index_msg.store(id, Ordering::SeqCst);
            }
            self.docs.lock().unwrap().insert(id, data);
            Ok(id)
        }
        async fn upload_range(
            &self,
            path: &Path,
            offset: u64,
            len: u64,
            _name: &str,
            _caption: &str,
            counter: Arc<AtomicU64>,
        ) -> Result<i32, String> {
            let f = File::open(path).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; len as usize];
            let n = read_full(&f, &mut buf, offset).map_err(|e| e.to_string())?;
            buf.truncate(n);
            counter.fetch_add(n as u64, Ordering::Relaxed);
            let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
            self.docs.lock().unwrap().insert(id, buf);
            Ok(id)
        }
        async fn download_chunks(&self, msg: i32, first: u64, last: u64) -> Result<Vec<Vec<u8>>, String> {
            let docs = self.docs.lock().unwrap();
            let d = docs.get(&msg).ok_or("no such message")?;
            let mut out = Vec::new();
            for c in first..=last {
                let a = (c * CHUNK) as usize;
                if a >= d.len() {
                    break;
                }
                let b = ((c + 1) * CHUNK).min(d.len() as u64) as usize;
                out.push(d[a..b].to_vec());
            }
            Ok(out)
        }
        async fn delete(&self, ids: &[i32]) -> Result<(), String> {
            let mut docs = self.docs.lock().unwrap();
            for id in ids {
                docs.remove(id);
            }
            Ok(())
        }
    }

    fn pattern(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed;
        (0..len)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) as u8
            })
            .collect()
    }

    fn wait_idle(store: &Store, secs: u64) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline {
            let (files, _) = store.pending();
            let saved = store.index_rev.load(Ordering::SeqCst) == store.saved_rev.load(Ordering::SeqCst);
            if files == 0 && saved && store.delete_queue.lock().unwrap().is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("store did not become idle");
    }

    fn read_all(store: &Store, id: u64, size: usize, step: usize) -> Vec<u8> {
        let mut out = vec![0u8; size];
        let mut off = 0;
        while off < size {
            let n = store.read(id, off as u64, &mut out[off..(off + step).min(size)]).unwrap();
            assert!(n > 0);
            off += n;
        }
        out
    }

    #[test]
    fn end_to_end() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let remote = Arc::new(MemRemote::default());
        let dir1 = tempfile::tempdir().unwrap();
        let store = rt.block_on(Store::open(remote.clone(), dir1.path(), 1 << 30, false)).unwrap();
        store.part_size.store(1024 * 1024 + 4096, Ordering::Relaxed);
        {
            let _g = rt.enter();
            store.spawn_background(Some(dir1.path().join("status.json")));
        }

        // Create and write a 3 MB file in two writes.
        store.create("\\Docs", true).unwrap();
        let info = store.create("\\Docs\\a.bin", false).unwrap();
        let data = pattern(3 * 1024 * 1024 + 777, 7);
        store.write(info.id, 0, &data[..2_000_000], false, false).unwrap();
        store.write(info.id, 2_000_000, &data[2_000_000..], false, false).unwrap();
        store.close_write(info.id, true);
        wait_idle(&store, 30);
        let node_parts = store.idx.read().unwrap().get(info.id).unwrap().parts.clone();
        assert_eq!(node_parts.len(), 3, "file split into parts");
        assert_eq!(store.info(info.id).unwrap().size, data.len() as u64);

        // Read back through the block cache after dropping the local copy.
        store.local.lock().unwrap().remove(&info.id);
        assert_eq!(read_all(&store, info.id, data.len(), 300_000), data);

        // Rename is index-only; a second device sees the new name.
        store.rename("\\Docs\\a.bin", "\\b.bin", false).unwrap();
        wait_idle(&store, 30);
        assert_eq!(store.idx.read().unwrap().get(info.id).unwrap().parts, node_parts);

        let dir2 = tempfile::tempdir().unwrap();
        let store2 = rt.block_on(Store::open(remote.clone(), dir2.path(), 1 << 30, false)).unwrap();
        store2.part_size.store(1024 * 1024 + 4096, Ordering::Relaxed);
        {
            let _g = rt.enter();
            store2.spawn_background(None);
        }
        let b = store2.lookup("\\B.BIN").unwrap();
        assert_eq!(b.size, data.len() as u64);
        assert_eq!(read_all(&store2, b.id, data.len(), 65536), data);
        assert!(store2.lookup("\\Docs\\a.bin").is_err());

        // Modify on the second device: the old parts are deleted remotely.
        store2.open_write(b.id).unwrap();
        store2.write(b.id, 100, b"HELLO", false, false).unwrap();
        store2.close_write(b.id, true);
        wait_idle(&store2, 30);
        let mut expected = data.clone();
        expected[100..105].copy_from_slice(b"HELLO");
        for p in &node_parts {
            assert!(!remote.docs.lock().unwrap().contains_key(&p.msg), "old part deleted");
        }
        store2.local.lock().unwrap().remove(&b.id);
        assert_eq!(read_all(&store2, b.id, expected.len(), 1_000_000), expected);

        // Delete removes the messages.
        let parts = store2.idx.read().unwrap().get(b.id).unwrap().parts.clone();
        store2.remove(b.id).unwrap();
        wait_idle(&store2, 30);
        for p in &parts {
            assert!(!remote.docs.lock().unwrap().contains_key(&p.msg));
        }
        let status = std::fs::read_to_string(dir1.path().join("status.json")).unwrap();
        assert!(status.contains("\"pending_files\":0"));
        rt.block_on(store2.shutdown(Duration::from_secs(5)));
    }
}
