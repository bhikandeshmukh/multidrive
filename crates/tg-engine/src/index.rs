//! Folder tree of the drive. Stored as gzipped JSON, locally in the cache and
//! remotely as a pinned document in the Telegram channel.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const ROOT: u64 = 1;

/// One uploaded piece of a file: a document message in the channel.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Part {
    pub msg: i32,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: u64,
    pub parent: u64,
    pub name: String,
    pub dir: bool,
    /// Current size (local size while the file has unsent changes).
    pub size: u64,
    /// Unix time in milliseconds.
    pub mtime: i64,
    pub ctime: i64,
    /// Uploaded content, in order.
    #[serde(default)]
    pub parts: Vec<Part>,
}

impl Node {
    pub fn uploaded_size(&self) -> u64 {
        self.parts.iter().map(|p| p.size).sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub next_id: u64,
    pub nodes: HashMap<u64, Node>,
    /// Message id of the index document this one replaced (local bookkeeping).
    #[serde(default)]
    pub remote_msg: i32,
    /// children[dir] = lowercase name -> id (rebuilt on load, not stored).
    #[serde(skip)]
    children: HashMap<u64, BTreeMap<String, u64>>,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn key(name: &str) -> String {
    name.to_lowercase()
}

impl Default for Index {
    fn default() -> Self {
        Self::new()
    }
}

impl Index {
    pub fn new() -> Self {
        let now = now_ms();
        let mut nodes = HashMap::new();
        nodes.insert(
            ROOT,
            Node { id: ROOT, parent: ROOT, name: String::new(), dir: true, size: 0, mtime: now, ctime: now, parts: vec![] },
        );
        let mut idx = Index { version: 1, next_id: 2, nodes, remote_msg: 0, children: HashMap::new() };
        idx.rebuild();
        idx
    }

    /// Drops nodes that do not reach the root, then recomputes the children maps.
    pub fn rebuild(&mut self) {
        if !self.nodes.contains_key(&ROOT) {
            let now = now_ms();
            self.nodes.insert(
                ROOT,
                Node { id: ROOT, parent: ROOT, name: String::new(), dir: true, size: 0, mtime: now, ctime: now, parts: vec![] },
            );
        }
        let orphans: Vec<u64> = self.nodes.keys().copied().filter(|id| !self.reaches_root(*id)).collect();
        for id in orphans {
            self.nodes.remove(&id);
        }
        self.children.clear();
        self.children.entry(ROOT).or_default();
        let entries: Vec<(u64, u64, String, bool)> = self
            .nodes
            .values()
            .filter(|n| n.id != ROOT)
            .map(|n| (n.id, n.parent, key(&n.name), n.dir))
            .collect();
        for (id, parent, name, dir) in entries {
            self.children.entry(parent).or_default().insert(name, id);
            if dir {
                self.children.entry(id).or_default();
            }
        }
        if let Some(max) = self.nodes.keys().max() {
            self.next_id = self.next_id.max(max + 1);
        }
    }

    fn reaches_root(&self, mut id: u64) -> bool {
        for _ in 0..4096 {
            if id == ROOT {
                return true;
            }
            match self.nodes.get(&id) {
                Some(n) if self.nodes.get(&n.parent).is_some_and(|p| p.dir) => id = n.parent,
                _ => return false,
            }
        }
        false
    }

    pub fn get(&self, id: u64) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.get_mut(&id)
    }

    pub fn child(&self, dir: u64, name: &str) -> Option<u64> {
        self.children.get(&dir).and_then(|c| c.get(&key(name)).copied())
    }

    pub fn children(&self, dir: u64) -> Vec<&Node> {
        self.children
            .get(&dir)
            .map(|c| c.values().filter_map(|id| self.nodes.get(id)).collect())
            .unwrap_or_default()
    }

    pub fn is_empty_dir(&self, dir: u64) -> bool {
        self.children.get(&dir).is_none_or(|c| c.is_empty())
    }

    /// Resolves "\a\b" (any separator) to a node id.
    pub fn resolve(&self, path: &str) -> Option<u64> {
        let mut id = ROOT;
        for part in path.split(['\\', '/']).filter(|p| !p.is_empty()) {
            id = self.child(id, part)?;
        }
        Some(id)
    }

    /// Splits a path into (parent id, last name). Parent must exist and be a dir.
    pub fn resolve_parent(&self, path: &str) -> Option<(u64, String)> {
        let parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        let (last, dirs) = parts.split_last()?;
        let mut id = ROOT;
        for d in dirs {
            id = self.child(id, d)?;
            if !self.nodes.get(&id)?.dir {
                return None;
            }
        }
        Some((id, last.to_string()))
    }

    pub fn path_of(&self, mut id: u64) -> String {
        let mut parts = Vec::new();
        for _ in 0..4096 {
            if id == ROOT {
                break;
            }
            match self.nodes.get(&id) {
                Some(n) => {
                    parts.push(n.name.clone());
                    id = n.parent;
                }
                None => break,
            }
        }
        parts.reverse();
        parts.join("\\")
    }

    pub fn create(&mut self, parent: u64, name: &str, dir: bool) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let now = now_ms();
        self.nodes.insert(
            id,
            Node { id, parent, name: name.to_string(), dir, size: 0, mtime: now, ctime: now, parts: vec![] },
        );
        self.children.entry(parent).or_default().insert(key(name), id);
        if dir {
            self.children.entry(id).or_default();
        }
        self.touch(parent);
        id
    }

    pub fn touch(&mut self, id: u64) {
        if let Some(n) = self.nodes.get_mut(&id) {
            n.mtime = now_ms();
        }
    }

    /// Removes a node and its subtree; returns the removed nodes.
    pub fn remove(&mut self, id: u64) -> Vec<Node> {
        let mut removed = Vec::new();
        let Some(node) = self.nodes.get(&id).cloned() else { return removed };
        if let Some(c) = self.children.get_mut(&node.parent) {
            c.remove(&key(&node.name));
        }
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(kids) = self.children.remove(&cur) {
                stack.extend(kids.values().copied());
            }
            if let Some(n) = self.nodes.remove(&cur) {
                removed.push(n);
            }
        }
        self.touch(node.parent);
        removed
    }

    /// Moves/renames `id` to `new_parent/new_name`. The target must not exist.
    pub fn rename(&mut self, id: u64, new_parent: u64, new_name: &str) {
        let Some(node) = self.nodes.get(&id).cloned() else { return };
        if let Some(c) = self.children.get_mut(&node.parent) {
            c.remove(&key(&node.name));
        }
        self.children.entry(new_parent).or_default().insert(key(new_name), id);
        if let Some(n) = self.nodes.get_mut(&id) {
            n.parent = new_parent;
            n.name = new_name.to_string();
            n.ctime = now_ms();
        }
        self.touch(node.parent);
        self.touch(new_parent);
    }

    /// True if `ancestor` is `id` or one of its parents.
    pub fn is_ancestor(&self, ancestor: u64, mut id: u64) -> bool {
        for _ in 0..4096 {
            if id == ancestor {
                return true;
            }
            if id == ROOT {
                return false;
            }
            match self.nodes.get(&id) {
                Some(n) => id = n.parent,
                None => return false,
            }
        }
        false
    }

    pub fn used_bytes(&self) -> u64 {
        self.nodes.values().filter(|n| !n.dir).map(|n| n.size).sum()
    }

    pub fn to_gzip(&self) -> Vec<u8> {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = enc.write_all(&json);
        enc.finish().unwrap_or_default()
    }

    pub fn from_gzip(data: &[u8]) -> Result<Index, String> {
        let mut dec = flate2::read::GzDecoder::new(data);
        let mut json = Vec::new();
        dec.read_to_end(&mut json).map_err(|e| format!("index gzip: {e}"))?;
        let mut idx: Index = serde_json::from_slice(&json).map_err(|e| format!("index json: {e}"))?;
        idx.rebuild();
        Ok(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_resolve_rename_remove() {
        let mut idx = Index::new();
        let docs = idx.create(ROOT, "Docs", true);
        let f = idx.create(docs, "A.txt", false);
        assert_eq!(idx.resolve("\\docs\\a.TXT"), Some(f));
        assert_eq!(idx.path_of(f), "Docs\\A.txt");
        let other = idx.create(ROOT, "Other", true);
        idx.rename(f, other, "b.txt");
        assert_eq!(idx.resolve("\\Other\\B.txt"), Some(f));
        assert!(idx.is_empty_dir(docs));
        let removed = idx.remove(other);
        assert_eq!(removed.len(), 2);
        assert!(idx.resolve("\\Other").is_none());
        let back = Index::from_gzip(&idx.to_gzip()).unwrap();
        assert_eq!(back.resolve("\\Docs"), Some(docs));
    }
}
