use crate::scan::{Index, Matches, special};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

#[derive(Deserialize)]
pub struct Pick {
    pub id: usize,
    #[serde(default)]
    pub frames: bool,
}

pub struct Plan {
    pub targets: Vec<usize>,
    keep: Vec<usize>,
}

fn protected(path: &Path) -> bool {
    let mut parts = path.components();
    if !matches!(parts.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || parts.next() != Some(Component::RootDir)
        || path.to_str().is_none()
    {
        return true;
    }
    for (i, part) in parts.enumerate() {
        let Component::Normal(name) = part else {
            return true;
        };
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            ".git" | ".svn" | ".hg" | "$recycle.bin" | "system volume information"
        ) || (i == 0
            && matches!(
                lower.as_str(),
                "windows"
                    | "program files"
                    | "program files (x86)"
                    | "programdata"
                    | "recovery"
                    | "boot"
                    | "efi"
                    | "pagefile.sys"
                    | "hiberfil.sys"
                    | "swapfile.sys"
            ))
            || lower.ends_with([' ', '.'])
            || lower.contains(':')
        {
            return true;
        }
    }
    false
}

pub fn real_parents(path: &Path) -> bool {
    path.ancestors().skip(1).all(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !special(&m))
    })
}

impl Index {
    pub fn selectable(&self, id: usize) -> bool {
        self.rows.get(id).is_some_and(|r| {
            if id == 0 || protected(&r.path) {
                return false;
            }
            if r.dir {
                return r.label.is_some() && self.caches.contains(&id);
            }
            let name = r.name().to_ascii_lowercase();
            !matches!(name.as_str(), "cargo.toml" | "package.json")
                && !name.ends_with(".uproject")
                && !name.ends_with(".uplugin")
        })
    }

    fn project_present(&self, id: usize) -> bool {
        let dir = &self.rows[id];
        let siblings = &self.rows[self.children[&dir.parent].clone()];
        let present =
            |r: &crate::scan::Entry| r.path.symlink_metadata().is_ok_and(|m| r.matches(&m));
        let has = |name: &str| {
            siblings
                .iter()
                .any(|r| r.name().eq_ignore_ascii_case(name) && present(r))
        };
        match dir.name().to_ascii_lowercase().as_str() {
            "intermediate" | "deriveddatacache" => siblings.iter().any(|r| {
                !r.dir
                    && r.path.extension().is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("uproject") || ext.eq_ignore_ascii_case("uplugin")
                    })
                    && present(r)
            }),
            "library" => has("Assets") && has("ProjectSettings"),
            "target" => has("Cargo.toml"),
            "node_modules" => has("package.json"),
            "__pycache__" => true,
            _ => false,
        }
    }

    pub fn plan(&self, picks: &[Pick], duplicates: Option<&Matches>) -> io::Result<Plan> {
        let mut ids = HashSet::new();
        for p in picks {
            if p.frames {
                let seq = self
                    .sequences
                    .iter()
                    .find(|s| s.first == p.id)
                    .ok_or_else(|| io::Error::other("连续图片分组已失效，请刷新。"))?;
                ids.extend(seq.members.iter().copied());
            } else {
                ids.insert(p.id);
            }
        }
        if ids.is_empty() || ids.iter().any(|&i| !self.selectable(i)) {
            return Err(io::Error::other(
                "请仅选择本地文件、已识别的工程缓存或连续图片。系统目录和版本库受保护。",
            ));
        }
        let covered = |mut i: usize| {
            while i != 0 {
                if ids.contains(&i) {
                    return true;
                }
                i = self.rows[i].parent;
            }
            false
        };
        let mut keep = Vec::new();
        if let Some(dups) = duplicates {
            for group in &dups.groups {
                if group.iter().any(|&i| covered(i)) {
                    let remaining = group.iter().find(|&&i| !covered(i)).ok_or_else(|| {
                        io::Error::other(format!(
                            "同一组重复文件至少要留一份，请检查 {} 及其所在目录。",
                            self.rows[group[0]].name()
                        ))
                    })?;
                    keep.push(*remaining);
                }
            }
        }
        // A selected cache covers its children even if they were also chosen in another view.
        let mut targets: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&i| !covered(self.rows[i].parent))
            .collect();
        targets.sort_by_key(|&i| &self.rows[i].path);
        Ok(Plan { targets, keep })
    }
}

impl Plan {
    pub fn preview(&self, idx: &Index) -> Value {
        let mut bytes = 0;
        let mut count = 0;
        let rows:Vec<_>=self.targets.iter().map(|&i| {
            let r=&idx.rows[i];
            bytes+=r.size;
            count+=r.count;
            json!({"path":r.path.to_string_lossy(),"size":r.size,"label":r.label,"count":r.count})
        }).collect();
        json!({"bytes":bytes,"count":count,"rows":rows})
    }

    // Check the entire batch before handing any paths to the shell.
    pub fn verify(&self, idx: &Index) -> io::Result<()> {
        let root = idx.rows[0].path.ancestors().last().unwrap();
        let wide: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
        if unsafe { GetDriveTypeW(wide.as_ptr()) } != 3 {
            return Err(io::Error::other("仅支持本机固定磁盘的回收站。"));
        }
        let changed = |path: &Path| {
            io::Error::other(format!(
                "项目已变化、受保护或无法完整检查。请刷新后重新选择。\n{}",
                path.display()
            ))
        };
        let exe = std::env::current_exe()?;
        let mut pending = Vec::new();
        for &i in self.targets.iter().chain(&self.keep) {
            let p = &idx.rows[i].path;
            if !real_parents(p)
                || exe.starts_with(p)
                || (idx.rows[i].dir && !idx.project_present(i))
            {
                return Err(changed(p));
            }
            pending.push(i);
        }
        while let Some(i) = pending.pop() {
            let r = &idx.rows[i];
            let p = &r.path;
            if protected(p) || !p.symlink_metadata().is_ok_and(|m| r.matches(&m)) {
                return Err(changed(p));
            }
            if r.dir {
                let Some(children) = idx.children.get(&i) else {
                    return Err(changed(p));
                };
                // Hidden, unreadable and skipped entries also count. Never recycle an incomplete scan.
                let actual = fs::read_dir(p)?.try_fold(0usize, |n, d| d.map(|_| n + 1))?;
                if actual != children.len() {
                    return Err(changed(p));
                }
                pending.extend(children.clone());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scan(root: &Path) -> Index {
        Index::scan(root.into(), |_, _, _| true).unwrap()
    }
    fn file(id: usize) -> Pick {
        Pick { id, frames: false }
    }

    #[test]
    fn protect_system_project_root_and_invalid_ids() {
        for p in [
            r"C:\Windows\temp\x",
            r"D:\work\.GIT\objects\file",
            r"\\server\share\file",
            r"D:\$Recycle.Bin\x",
        ] {
            assert!(protected(Path::new(p)));
        }
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("Saved")).unwrap();
        let idx = scan(tmp.path());
        for i in [0, 1, usize::MAX] {
            assert!(idx.plan(&[file(i)], None).is_err());
        }
        assert!(idx.plan(&[], None).is_err());
    }

    #[test]
    fn refuse_missing_project_and_protect_marker() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("Intermediate")).unwrap();
        fs::write(root.join("Intermediate/obj"), b"test").unwrap();
        fs::write(root.join("demo.uproject"), b"{}").unwrap();
        let idx = scan(root);
        let marker = idx
            .files
            .iter()
            .find(|&&i| idx.rows[i].parent == 0)
            .unwrap();
        assert!(!idx.selectable(*marker));
        let batch = idx.plan(&[file(idx.caches[0])], None).unwrap();
        fs::rename(root.join("demo.uproject"), root.join("other")).unwrap();
        assert!(batch.verify(&idx).is_err());
    }

    #[test]
    fn reject_changed_cache_and_count_overlaps_once() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("Intermediate");
        fs::create_dir(&p).unwrap();
        fs::write(tmp.path().join("game.uproject"), b"{}").unwrap();
        fs::write(p.join("a.obj"), b"cache").unwrap();
        let idx = scan(tmp.path());
        let batch = idx
            .plan(&[file(idx.caches[0]), file(idx.files[0])], None)
            .unwrap();
        assert_eq!(batch.targets.len(), 1);
        assert_eq!(batch.preview(&idx)["bytes"], 5);
        batch.verify(&idx).unwrap();
        fs::write(p.join("new.cpp"), b"important").unwrap();
        assert!(batch.verify(&idx).is_err());
    }

    #[test]
    fn keep_a_verified_duplicate_even_when_a_cache_is_selected() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("__pycache__")).unwrap();
        fs::write(root.join("__pycache__/test.bin"), b"abc").unwrap();
        fs::write(root.join("copy.bin"), b"abc").unwrap();
        let idx = scan(root);
        let dup = idx.duplicates(1, |_, _, _| true).unwrap();
        let copy = idx
            .files
            .iter()
            .copied()
            .find(|&i| idx.rows[i].parent == 0)
            .unwrap();
        assert!(
            idx.plan(&[file(idx.caches[0]), file(copy)], Some(&dup))
                .is_err()
        );
        let batch = idx.plan(&[file(idx.caches[0])], Some(&dup)).unwrap();
        fs::write(root.join("copy.bin"), b"changed").unwrap();
        assert!(batch.verify(&idx).is_err());
    }

    #[test]
    fn sequence_targets_are_exact_and_skip_the_final_video() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..24 {
            fs::write(dir.path().join(format!("素材{n:03}.png")), b"img").unwrap();
        }
        fs::write(dir.path().join("成片.mp4"), b"video").unwrap();
        let idx = scan(dir.path());
        let plan = idx
            .plan(
                &[Pick {
                    id: idx.sequences[0].first,
                    frames: true,
                }],
                None,
            )
            .unwrap();
        assert_eq!(plan.targets.len(), 24);
        assert!(
            plan.targets
                .iter()
                .all(|&i| idx.rows[i].name().ends_with(".png"))
        );
        plan.verify(&idx).unwrap();
    }
}
