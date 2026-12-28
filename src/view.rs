use crate::scan::{Index, Matches};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf};

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Tree,
    Files,
    Cache,
    Frames,
    Dups,
}

#[derive(Deserialize)]
pub struct Query {
    pub serial: u64,
    pub mode: Mode,
    pub id: usize,
    pub search: String,
    pub min: u64,
    pub page: usize,
}

pub type Sizes = HashMap<PathBuf, u64>;

pub fn before(old: &Index, new: &Index) -> Sizes {
    if old.rows.first().is_some_and(|r| r.path == new.rows[0].path) {
        old.rows
            .iter()
            .filter(|r| r.dir)
            .map(|r| (r.path.clone(), r.size))
            .collect()
    } else {
        Sizes::new()
    }
}

impl Index {
    pub fn summary(&self, prev: &Sizes) -> Value {
        let root = &self.rows[0];
        let cache: u64 = self.caches.iter().map(|&i| self.rows[i].size).sum();
        json!({
            "path": root.path.to_string_lossy(), "size":root.size, "files":root.count,
            "dirs": self.rows.len()-1-self.files.len(), "cache":cache, "caches":self.caches.len(),
            "before":prev.get(&root.path), "skipped":self.skipped, "notes":self.notes
        })
    }

    pub fn page(&self, q: &Query, prev: &Sizes, dup: Option<&Matches>) -> Value {
        let Some(folder) = self.rows.get(q.id).filter(|f| f.dir) else {
            return Value::Null;
        };
        let record = |i: usize| {
            let r = &self.rows[i];
            json!({"id":i, "name":r.name(), "path":r.path.to_string_lossy(), "dir":r.dir,
                "size":r.size, "count":r.count, "label":r.label, "before":prev.get(&r.path),
                "selectable":self.selectable(i),"folderDeletable":self.folder_deletable(i)})
        };
        let search = q.search.trim().to_lowercase();
        let found = |i: usize| {
            search.is_empty()
                || self.rows[i]
                    .path
                    .strip_prefix(&self.rows[0].path)
                    .unwrap()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&search)
        };
        if q.mode == Mode::Dups {
            let Some(dup) = dup else {
                return json!({"pending":true});
            };
            let groups: Vec<_> = dup
                .groups
                .iter()
                .filter(|g| g.iter().any(|&i| found(i)))
                .collect();
            let size: u64 = groups
                .iter()
                .map(|v| self.rows[v[0]].size * (v.len() - 1) as u64)
                .sum();
            let rows: Vec<_> = groups
                .iter()
                .skip(q.page * 20)
                .take(20)
                .map(|g| g.iter().map(|&i| record(i)).collect::<Vec<_>>())
                .collect();
            return json!({"total":groups.len(), "rows":rows, "size":size, "limit":20,
                "skipped":dup.skipped, "linked":dup.linked});
        }
        let mut crumbs = vec![record(q.id)];
        let mut id = q.id;
        while id != 0 {
            id = self.rows[id].parent;
            crumbs.push(record(id));
        }
        crumbs.reverse();
        if q.mode == Mode::Frames {
            let groups: Vec<_> = self
                .sequences
                .iter()
                .filter(|s| found(s.first) || found(s.last))
                .collect();
            let size: u64 = groups.iter().map(|s| s.size).sum();
            let count: usize = groups.iter().map(|s| s.count).sum();
            let rows:Vec<_>=groups.iter().skip(q.page*100).take(100).map(|s| {
                let first=&self.rows[s.first];
                json!({"id":first.parent, "dir":true, "path":self.rows[first.parent].path.to_string_lossy(),
                    "name":format!("{} … {}",first.name(),self.rows[s.last].name()),"size":s.size,
                    "count":s.count, "sequence":s.first,"selectable":self.selectable(s.first)})
            }).collect();
            return json!({"total":groups.len(), "limit":100, "size":size,"frames":count,"rows":rows});
        }
        let ids: Vec<usize> = match q.mode {
            Mode::Tree => {
                let mut ids: Vec<_> = self
                    .children
                    .get(&q.id)
                    .cloned()
                    .unwrap_or_default()
                    .filter(|&i| {
                        search.is_empty() || self.rows[i].name().to_lowercase().contains(&search)
                    })
                    .collect();
                ids.sort_by_key(|&i| std::cmp::Reverse(self.rows[i].size));
                ids
            }
            Mode::Files => self
                .files
                .iter()
                .copied()
                .take_while(|&i| self.rows[i].size >= q.min)
                .filter(|&i| found(i))
                .collect(),
            Mode::Cache => self.caches.iter().copied().filter(|&i| found(i)).collect(),
            Mode::Dups | Mode::Frames => unreachable!(),
        };
        let size: u64 = ids.iter().map(|&i| self.rows[i].size).sum();
        let rows: Vec<_> = ids
            .iter()
            .skip(q.page * 100)
            .take(100)
            .map(|&i| record(i))
            .collect();
        json!({"rows":rows, "total":ids.len(), "limit":100, "size":size,
            "folderSize":folder.size, "crumbs":crumbs})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn duplicate_rows_count_only_extra_copies_and_search_whole_groups() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["原版.png", "副本.png", "test.png"] {
            fs::write(temp.path().join(name), b"abc").unwrap();
        }
        let idx = Index::scan(temp.path().into(), |_, _, _| true).unwrap();
        let q = Query {
            serial: 1,
            mode: Mode::Dups,
            id: 0,
            search: "副本".into(),
            min: 0,
            page: 0,
        };
        let dup = idx.duplicates(1, |_, _, _| true).unwrap();
        let data = idx.page(&q, &Sizes::new(), Some(&dup));
        assert_eq!(data["total"], 1);
        assert_eq!(data["size"], 6);
        assert_eq!(data["rows"][0].as_array().unwrap().len(), 3);
    }

    #[test]
    fn views_sort_filter_and_compare_by_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("中文")).unwrap();
        for i in 0..102 {
            fs::write(root.join(format!("中文/{i}.png")), vec![0; i]).unwrap();
        }
        let scan = || Index::scan(root.into(), |_, _, _| true).unwrap();
        let first = scan();
        fs::write(root.join("中文/1.png"), [0; 4]).unwrap();
        let now = scan();
        let prev = before(&first, &now);
        let mut q = Query {
            serial: 1,
            mode: Mode::Tree,
            id: 0,
            search: String::new(),
            min: 0,
            page: 0,
        };
        let tree = now.page(&q, &prev, None);
        assert_eq!(tree["rows"][0]["folderDeletable"], true);
        assert_eq!(tree["rows"][0]["selectable"], false);
        assert_eq!(tree["crumbs"][0]["folderDeletable"], false);
        assert_eq!(tree["rows"][0]["before"], 5151);
        assert_eq!(tree["size"], 5154);
        q.mode = Mode::Files;
        q.search = "中文".into();
        q.page = 1;
        let page = now.page(&q, &prev, None);
        assert_eq!(page["rows"].as_array().unwrap().len(), 2);
        q.page = 0;
        q.min = 100;
        let page = now.page(&q, &prev, None);
        assert_eq!(page["total"], 2);
        assert_eq!(page["rows"][0]["name"], "101.png");
    }
}
