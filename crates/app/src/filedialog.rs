//! Windows' own Save and Open dialogs for a mix file. Each runs on a thread of its own: a dialog
//! waits for the user, and the window's thread must go on running the music meanwhile.

use crate::{UserEvent, log::log};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use tao::event_loop::EventLoopProxy;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
            SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, Interface, w},
};

/// One dialog at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

/// A mix's name as a file name Windows takes.
fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').trim();
    format!("{}.duetport-mix.json", if s.is_empty() { "Mix" } else { s })
}

fn ask(owner: isize, save_as: Option<&str>) -> windows::core::Result<PathBuf> {
    unsafe {
        let d: IFileDialog = match save_as {
            Some(_) => CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?.cast()?,
            None => CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?.cast()?,
        };
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | if save_as.is_some() { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST })?;
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Duetport mix"), pszSpec: w!("*.json") }])?;
        d.SetTitle(if save_as.is_some() { w!("Export the mix") } else { w!("Import a mix") })?;
        if let Some(name) = save_as {
            d.SetDefaultExtension(w!("json"))?;
            d.SetFileName(&HSTRING::from(file_name(name)))?;
        }
        d.Show(Some(HWND(owner as *mut core::ffi::c_void)))?; // an error when cancelled
        let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(p.to_hstring().to_os_string());
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        Ok(path)
    }
}

fn run(owner: isize, name: Option<String>, id: Option<u32>, proxy: EventLoopProxy<UserEvent>) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        match ask(owner, name.as_deref()) {
            Ok(path) => {
                let _ = proxy.send_event(UserEvent::MixFile { id, path });
            }
            Err(e) => log(format!("mix: file dialog closed ({:08x})", e.code().0)),
        }
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// Asks where to save mix `id`.
pub fn save(owner: isize, name: &str, id: u32, proxy: EventLoopProxy<UserEvent>) {
    run(owner, Some(name.to_string()), Some(id), proxy);
}

/// Asks for a mix file to read.
pub fn open(owner: isize, proxy: EventLoopProxy<UserEvent>) {
    run(owner, None, None, proxy);
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn mix_names_make_file_names() {
        assert_eq!(file_name("Road trip"), "Road trip.duetport-mix.json");
        assert_eq!(file_name("AC/DC: \"live\"?..."), "AC-DC- -live--.duetport-mix.json");
        assert_eq!(file_name(" . "), "Mix.duetport-mix.json");
    }
}
