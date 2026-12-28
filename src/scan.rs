use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    time::Instant,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_SEQUENTIAL_SCAN, GetFileInformationByHandle,
};

pub struct Entry {
    pub path: PathBuf,
    pub parent: usize,
    pub size: u64,
    pub count: u64,
    pub dir: bool,
    pub label: Option<&'static str>,
    modified: u64,
    created: u64,
}

impl Entry {
    pub fn matches(&self, meta: &fs::Metadata) -> bool {
        // Directory write times from FindFirstFile can lag GetFileAttributesEx.
        // The cleanup preflight checks every child separately.
        !special(meta)
            && self.dir == meta.is_dir()
            && self.created == meta.creation_time()
            && (self.dir || (self.size == meta.len() && self.modified == meta.last_write_time()))
    }

    pub fn name(&self) -> &str {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_str()
            .unwrap_or("�")
    }
}

#[derive(Default)]
pub struct Index {
    pub rows: Vec<Entry>,
    pub children: HashMap<usize, std::ops::Range<usize>>,
    pub files: Vec<usize>,
    pub caches: Vec<usize>,
    pub guarded_folders: HashSet<usize>,
    pub sequences: Vec<Sequence>,
    pub skipped: usize,
    pub notes: Vec<String>,
}

pub struct Sequence {
    pub first: usize,
    pub last: usize,
    pub size: u64,
    pub count: usize,
    pub members: Vec<usize>,
}

// Match numeric suffixes within one folder. Gaps, prefixes and extensions split runs.
fn sequences(children: &[Entry], start: usize, output: &mut Vec<Sequence>) {
    const MIN_FRAMES: usize = 24;
    if children.len() < MIN_FRAMES {
        return;
    }
    let mut frames = Vec::new();
    for (i, r) in children.iter().enumerate() {
        if r.dir {
            continue;
        }
        let Some((stem, ext)) = r.name().rsplit_once('.') else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "exr" | "tif" | "tiff" | "webp"
        ) {
            continue;
        }
        let prefix = stem.trim_end_matches(|c: char| c.is_ascii_digit());
        if let Ok(n) = stem[prefix.len()..].parse::<u64>() {
            frames.push((prefix, ext, n, i));
        }
    }
    frames.sort_unstable();
    for run in frames.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1 && a.2.checked_add(1) == Some(b.2)) {
        if run.len() >= MIN_FRAMES {
            output.push(Sequence {
                first: start + run[0].3,
                last: start + run[run.len() - 1].3,
                size: run.iter().map(|f| children[f.3].size).sum(),
                count: run.len(),
                members: run.iter().map(|f| start + f.3).collect(),
            });
        }
    }
}

#[derive(Default)]
pub struct Matches {
    pub groups: Vec<Vec<usize>>,
    pub skipped: usize,
    pub linked: usize,
}

impl Index {
    fn skip(&mut self, path: &Path, reason: &str) {
        self.skipped += 1;
        if self.notes.len() < 12 {
            self.notes.push(format!("{}  ·  {reason}", path.display()));
        }
    }

    pub fn scan(
        root: PathBuf,
        mut progress: impl FnMut(u64, u64, &Path) -> bool,
    ) -> io::Result<Self> {
        let meta = root.symlink_metadata()?;
        if !meta.is_dir() || special(&meta) {
            return Err(io::Error::other(
                "请选择本地可用的真实文件夹，跳过链接和脱机目录。",
            ));
        }
        let mut index = Self::default();
        index.rows.push(Entry {
            path: root,
            parent: 0,
            size: 0,
            count: 0,
            dir: true,
            label: None,
            modified: 0,
            created: meta.creation_time(),
        });
        let mut folders = vec![0];
        let mut total = 0;
        let mut tick = Instant::now();
        while let Some(id) = folders.pop() {
            let path = index.rows[id].path.clone();
            let dir = match fs::read_dir(&path) {
                Ok(dir) => dir,
                Err(e) if id == 0 => return Err(e),
                Err(e) => {
                    index.skip(&path, &e.to_string());
                    index.guarded_folders.insert(id);
                    continue;
                }
            };
            let start = index.rows.len();
            let skipped = index.skipped;
            for item in dir {
                if tick.elapsed().as_millis() >= 100 {
                    if !progress(index.files.len() as u64, total, &path) {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    tick = Instant::now();
                }
                let item = match item {
                    Ok(item) => item,
                    Err(e) => {
                        index.skip(&path, &e.to_string());
                        continue;
                    }
                };
                let child = item.path();
                let meta = match item.metadata() {
                    Ok(m) => m,
                    Err(e) => {
                        index.skip(&child, &e.to_string());
                        continue;
                    }
                };
                if special(&meta) {
                    index.skip(&child, "链接、重解析点或脱机文件");
                    continue;
                }
                let n = index.rows.len();
                let dir = meta.is_dir();
                let size = if dir { 0 } else { meta.len() };
                if dir {
                    folders.push(n);
                } else {
                    total += size;
                    index.files.push(n);
                }
                index.rows.push(Entry {
                    path: child,
                    parent: id,
                    size,
                    count: u64::from(!dir),
                    dir,
                    label: None,
                    modified: meta.last_write_time(),
                    created: meta.creation_time(),
                });
            }
            // Each folder's immediate children occupy one continuous slice.
            index.children.insert(id, start..index.rows.len());
            let children = &index.rows[start..];
            sequences(children, start, &mut index.sequences);
            let has = |name: &str, dir: bool| {
                children
                    .iter()
                    .any(|r| r.dir == dir && r.name().eq_ignore_ascii_case(name))
            };
            let unreal = children.iter().any(|r| {
                !r.dir
                    && r.path.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("uproject") || e.eq_ignore_ascii_case("uplugin")
                    })
            });
            let cargo = has("Cargo.toml", false);
            let node = has("package.json", false);
            let unity = has("Assets", true) && has("ProjectSettings", true);
            if index.skipped != skipped || unreal || cargo || node || unity {
                index.guarded_folders.insert(id);
            }
            for (offset, r) in index.rows[start..].iter_mut().enumerate() {
                let name = r.name();
                if [".git", ".hg", ".svn"]
                    .iter()
                    .any(|marker| name.eq_ignore_ascii_case(marker))
                {
                    index.guarded_folders.insert(id);
                }
                if !r.dir {
                    continue;
                }
                r.label = match name.to_ascii_lowercase().as_str() {
                    "assets" | "projectsettings" if unity => {
                        index.guarded_folders.insert(start + offset);
                        None
                    }
                    "intermediate" if unreal => Some("UE 编译中间文件"),
                    "deriveddatacache" if unreal => Some("UE 派生数据"),
                    "target" if cargo => Some("Rust 构建产物"),
                    "node_modules" if node => Some("Node.js 依赖"),
                    "library" if unity => Some("Unity 导入缓存"),
                    "__pycache__" => Some("Python 字节码"),
                    _ => None,
                };
            }
        }
        for i in (1..index.rows.len()).rev() {
            let r = &index.rows[i];
            let (p, size, count) = (r.parent, r.size, r.count);
            // A protected project or a skipped entry also blocks deletion of its ancestors.
            if r.dir && index.guarded_folders.contains(&i) {
                index.guarded_folders.insert(p);
            }
            index.rows[p].size += size;
            index.rows[p].count += count;
        }
        // Count only outermost build directories, even in nested package trees.
        for i in 1..index.rows.len() {
            if index.rows[i].label.is_none() || index.rows[i].size == 0 {
                continue;
            }
            let mut p = index.rows[i].parent;
            while p != 0 && index.rows[p].label.is_none() {
                p = index.rows[p].parent;
            }
            if p == 0 {
                index.caches.push(i);
            }
        }
        let by_size = |&i: &usize| std::cmp::Reverse(index.rows[i].size);
        index.files.sort_unstable_by_key(by_size);
        index.caches.sort_unstable_by_key(by_size);
        index.sequences.sort_by_key(|s| std::cmp::Reverse(s.size));
        Ok(index)
    }

    pub fn duplicates(
        &self,
        min: u64,
        mut progress: impl FnMut(u64, u64, &Path) -> bool,
    ) -> io::Result<Matches> {
        let mut result = Matches::default();
        let files = &self.files[..self.files.partition_point(|&i| self.rows[i].size >= min)];
        let blocks = files
            .chunk_by(|&a, &b| self.rows[a].size == self.rows[b].size)
            .filter(|block| block.len() > 1);
        let total: u64 = blocks
            .clone()
            .map(|block| self.rows[block[0]].size * block.len() as u64)
            .sum();
        let mut done = 0;
        let mut buf = vec![0; 512 * 1024];
        for block in blocks {
            let mut same: HashMap<blake3::Hash, Vec<usize>> = HashMap::new();
            for &i in block {
                let row = &self.rows[i];
                let digest = hash(row, &mut buf, |pos| progress(done + pos, total, &row.path));
                match digest {
                    Ok(Some(key)) => same.entry(key).or_default().push(i),
                    Ok(None) => result.linked += 1,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                    Err(_) => result.skipped += 1,
                }
                done += row.size;
            }
            result
                .groups
                .extend(same.into_values().filter(|v| v.len() > 1));
        }
        result
            .groups
            .sort_by_key(|v| std::cmp::Reverse(self.rows[v[0]].size * (v.len() as u64 - 1)));
        Ok(result)
    }
}

pub fn special(m: &fs::Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

fn unchanged(file: &File, row: &Entry) -> io::Result<()> {
    let m = file.metadata()?;
    if special(&m) || !m.is_file() || m.len() != row.size || m.last_write_time() != row.modified {
        return Err(io::Error::other("文件已变化"));
    }
    Ok(())
}

fn hash(
    row: &Entry,
    buf: &mut [u8],
    mut progress: impl FnMut(u64) -> bool,
) -> io::Result<Option<blake3::Hash>> {
    if !progress(0) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
        .open(&row.path)?;
    unchanged(&f, row)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file owns a valid handle throughout this call.
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks > 1 {
        return Ok(None);
    }
    let mut h = blake3::Hasher::new();
    let mut pos = 0;
    while pos < row.size {
        let len = (row.size - pos).min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..len])?;
        h.update(&buf[..len]);
        pos += len as u64;
        if !progress(pos) {
            return Err(io::ErrorKind::Interrupted.into());
        }
    }
    unchanged(&f, row)?;
    Ok(Some(h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn scan(path: &Path) -> Index {
        Index::scan(path.into(), |_, _, _| true).unwrap()
    }

    #[test]
    fn totals_and_evidence() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        for name in [
            "项目甲/Intermediate/__pycache__",
            "项目甲/Saved",
            "图纸/Intermediate",
            "目录/target",
        ] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("文件"), b"123").unwrap();
        }
        fs::write(root.join("项目甲/Game.uproject"), b"{}").unwrap();
        let index = scan(root);
        assert_eq!(index.rows[0].size, 14);
        assert_eq!(index.rows[0].count, 5);
        assert_eq!(index.caches.len(), 1);
        assert_eq!(
            index.rows[index.caches[0]].path,
            root.join("项目甲/Intermediate")
        );
        assert_eq!(index.rows[index.caches[0]].size, 3);
    }

    #[test]
    fn compare_content_threshold_hardlinks_and_changes() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        for (file, bytes) in [
            ("一", "abc"),
            ("二", "abc"),
            ("三", "xyz"),
            ("四", "abc"),
            ("五", "abc"),
        ] {
            fs::write(root.join(file), bytes).unwrap();
        }
        fs::hard_link(root.join("四"), root.join("链接")).unwrap();
        let idx = scan(root);
        fs::write(root.join("五"), "changed").unwrap();
        let m = idx.duplicates(3, |_, _, _| true).unwrap();
        assert_eq!(
            (m.groups.len(), m.groups[0].len(), m.linked, m.skipped),
            (1, 2, 2, 1)
        );
        assert!(idx.duplicates(4, |_, _, _| true).unwrap().groups.is_empty());
        assert!(idx.duplicates(3, |_, _, _| false).is_err());
    }

    #[test]
    fn consecutive_images_only_in_the_same_sequence() {
        let tmp = tempdir().unwrap();
        for i in (1..=24).chain(26..=48) {
            fs::write(tmp.path().join(format!("飞行{i:04}.png")), b"abc").unwrap();
            fs::write(tmp.path().join(format!("笔记{i:04}.txt")), b"d").unwrap();
        }
        fs::write(tmp.path().join("飞行0025.jpg"), b"x").unwrap();
        fs::write(tmp.path().join("落地0025.png"), b"x").unwrap();
        let index = scan(tmp.path());
        assert_eq!(index.sequences.len(), 1);
        let seq = &index.sequences[0];
        assert_eq!((seq.size, seq.count), (72, 24));
        assert_eq!(index.rows[seq.first].name(), "飞行0001.png");
        assert_eq!(index.rows[seq.last].name(), "飞行0024.png");
    }

    #[test]
    fn cache_rules_require_project_markers() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        for name in [
            "rust/target",
            "web/node_modules",
            "unity/Library",
            "ordinary/Library",
            "ordinary/node_modules",
            "ordinary/target",
        ] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("sample"), b"data").unwrap();
        }
        fs::write(root.join("rust/Cargo.toml"), "").unwrap();
        fs::write(root.join("web/package.json"), "{}").unwrap();
        fs::create_dir(root.join("unity/Assets")).unwrap();
        fs::create_dir(root.join("unity/ProjectSettings")).unwrap();
        let idx = scan(root);
        assert_eq!(idx.caches.len(), 3);
        assert_eq!(idx.summary(&Default::default())["cache"], 12);
        assert!(
            idx.caches
                .iter()
                .all(|&i| !idx.rows[i].path.starts_with(root.join("ordinary")))
        );
    }

    #[test]
    fn empty_and_invalid_roots() {
        let dir = tempdir().unwrap();
        assert_eq!(scan(dir.path()).rows.len(), 1);
        let file = dir.path().join("a");
        assert!(Index::scan(file.clone(), |_, _, _| true).is_err());
        fs::write(&file, "").unwrap();
        assert!(Index::scan(file, |_, _, _| true).is_err());
    }
}
