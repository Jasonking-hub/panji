//! One shell operation per batch. Never fall back to filesystem deletion.
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{E_ABORT, E_FAIL},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::Shell::{
            FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING,
            FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
            IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
            IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement},
};

struct Apartment;
impl Apartment {
    fn start() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn shell_item(path: &Path) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) }
}

fn operation() -> Result<IFileOperation> {
    unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) }
}

pub struct Batch {
    entries: Vec<(PathBuf, IShellItem)>,
    _apt: Apartment,
}

pub fn send<'a>(paths: impl Iterator<Item = &'a Path>) -> Result<Batch> {
    let apt = Apartment::start()?;
    let op = operation()?;
    let recycled = Rc::new(RefCell::new(Vec::new()));
    let mut queued = 0;
    // The COM objects and callbacks stay on this STA until PerformOperations returns.
    unsafe {
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_ADDUNDORECORD
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOF_NOERRORUI
                | FOFX_EARLYFAILURE,
        )?;
        for path in paths {
            let sink: IFileOperationProgressSink = Guard(path.into(), recycled.clone()).into();
            op.DeleteItem(&shell_item(path)?, &sink)?;
            queued += 1;
        }
        if queued == 0 {
            return Err(E_ABORT.into());
        }
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool() || recycled.borrow().len() != queued {
            return Err(E_ABORT.into());
        }
    }
    Ok(Batch {
        entries: recycled.take(),
        _apt: apt,
    })
}

impl Batch {
    pub fn restore(&self) -> Result<()> {
        let undo = operation()?;
        unsafe {
            undo.SetOperationFlags(FOF_RENAMEONCOLLISION | FOF_NOERRORUI | FOFX_EARLYFAILURE)?;
            for (path, item) in &self.entries {
                if !crate::clean::real_parents(path)
                    || !matches!(path.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
                {
                    return Err(E_ABORT.into());
                }
                let dest = shell_item(path.parent().ok_or(E_FAIL)?)?;
                let name = HSTRING::from(path.file_name().ok_or(E_FAIL)?);
                undo.MoveItem(item, &dest, &name, None)?;
            }
            undo.PerformOperations()?;
            if undo.GetAnyOperationsAborted()?.as_bool()
                || self.entries.iter().any(|(p, _)| !p.exists())
            {
                return Err(E_FAIL.into());
            }
        }
        Ok(())
    }
}

fn recycle_only(flags: u32) -> Result<()> {
    if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
        return Err(E_ABORT.into());
    }
    Ok(())
}

#[implement(IFileOperationProgressSink)]
struct Guard(PathBuf, Rc<RefCell<Vec<(PathBuf, IShellItem)>>>);
type Item<'a> = Ref<'a, IShellItem>;

#[rustfmt::skip]
impl IFileOperationProgressSink_Impl for Guard_Impl {
    fn PreDeleteItem(&self, flags:u32, _:Item) -> Result<()> { recycle_only(flags) }
    fn PostDeleteItem(&self, _:u32, _:Item, hr:HRESULT, new:Item) -> Result<()> {
        hr.ok()?;
        self.1.borrow_mut().push((self.0.clone(),new.cloned().ok_or(E_FAIL)?));
        Ok(())
    }
    fn StartOperations(&self)->Result<()>{Ok(())}
    fn FinishOperations(&self,hr:HRESULT)->Result<()>{hr.ok()}
    fn UpdateProgress(&self,_:u32,_:u32)->Result<()>{Ok(())}
    fn ResetTimer(&self)->Result<()>{Ok(())}
    fn PauseTimer(&self)->Result<()>{Ok(())}
    fn ResumeTimer(&self)->Result<()>{Ok(())}
    fn PreRenameItem(&self,_:u32,_:Item,_:&PCWSTR)->Result<()>{Ok(())}
    fn PostRenameItem(&self,_:u32,_:Item,_:&PCWSTR,_:HRESULT,_:Item)->Result<()>{Ok(())}
    fn PreMoveItem(&self,_:u32,_:Item,_:Item,_:&PCWSTR)->Result<()>{Ok(())}
    fn PostMoveItem(&self,_:u32,_:Item,_:Item,_:&PCWSTR,_:HRESULT,_:Item)->Result<()>{Ok(())}
    fn PreCopyItem(&self,_:u32,_:Item,_:Item,_:&PCWSTR)->Result<()>{Ok(())}
    fn PostCopyItem(&self,_:u32,_:Item,_:Item,_:&PCWSTR,_:HRESULT,_:Item)->Result<()>{Ok(())}
    fn PreNewItem(&self,_:u32,_:Item,_:&PCWSTR)->Result<()>{Ok(())}
    fn PostNewItem(&self,_:u32,_:Item,_:&PCWSTR,_:&PCWSTR,_:u32,_:HRESULT,_:Item)->Result<()>{Ok(())}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn veto_permanent_delete() {
        assert!(recycle_only(0).is_err());
        assert!(recycle_only(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32).is_ok());
    }

    #[test]
    #[ignore = "uses the Windows Recycle Bin on throwaway test data"]
    fn recycle_and_restore_fixture() -> Result<()> {
        let tmp = tempfile::Builder::new()
            .prefix("panji-test-")
            .tempdir_in("target")
            .unwrap();
        let dir = std::path::absolute(tmp.path()).unwrap();
        let folder = dir.join("Intermediate");
        let file = dir.join("临时文件 1.txt");
        let marker = dir.join("示例.uproject");
        fs::write(&marker, b"{}").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("内容.txt"), b"folder").unwrap();
        fs::write(&file, b"file").unwrap();
        let idx = crate::scan::Index::scan(dir.clone(), |_, _, _| true).unwrap();
        let file_id = idx.rows.iter().position(|r| r.path == file).unwrap();
        let picks = [idx.caches[0], file_id].map(|id| crate::clean::Pick { id, frames: false });
        let plan = idx.plan(&picks, None).unwrap();
        plan.verify(&idx).unwrap();
        let batch = send(plan.targets.iter().map(|&i| idx.rows[i].path.as_path()))?;
        assert_eq!(batch.entries.len(), 2);
        assert!(!file.exists() && !folder.exists());
        assert_eq!(fs::read(&marker).unwrap(), b"{}");
        fs::write(&file, b"new content").unwrap();
        assert!(batch.restore().is_err());
        assert_eq!(fs::read(&file).unwrap(), b"new content");
        assert!(!folder.exists());
        fs::rename(&file, dir.join("new.txt")).unwrap();
        batch.restore()?;
        assert_eq!(fs::read(&file).unwrap(), b"file");
        assert_eq!(fs::read(folder.join("内容.txt")).unwrap(), b"folder");

        let ordinary = dir.join("普通目录");
        fs::create_dir(&ordinary).unwrap();
        fs::write(ordinary.join("内容.txt"), b"ordinary").unwrap();
        let idx = crate::scan::Index::scan(dir.clone(), |_, _, _| true).unwrap();
        let id = idx.rows.iter().position(|r| r.path == ordinary).unwrap();
        let single = idx.folder_plan(id, None).unwrap();
        single.verify(&idx).unwrap();
        let batch = send(single.targets.iter().map(|&i| idx.rows[i].path.as_path()))?;
        assert!(!ordinary.exists());
        assert!(file.exists() && folder.exists() && marker.exists());
        batch.restore()?;
        assert_eq!(fs::read(ordinary.join("内容.txt")).unwrap(), b"ordinary");
        Ok(())
    }
}
