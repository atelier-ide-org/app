//! The Jump List of Windows: the recent projects, in the menu of the taskbar button and next to
//! "Atelier IDE" in the search of the Start menu. Windows ties the list to an application id:
//! the IDE takes it for its process, and gives it to the shortcuts the installer made, which
//! start the bootstrap, a program of another name. Nothing on the other systems.

use std::path::PathBuf;

/// The same in the shortcuts of the installer (`installer/atelier.iss`).
#[cfg(windows)]
const APP_ID: &str = "AtelierIDE.Atelier";

/// To call before the first window: its taskbar button then carries the list.
pub fn set_app_id() {
    #[cfg(windows)]
    imp::set_app_id();
}

/// Shows these projects, the most recent first, under `title`. On a thread of its own: the
/// shell can take its time, and a project on a drive that is away too.
pub fn publish(recent: Vec<PathBuf>, title: String) {
    #[cfg(windows)]
    std::thread::spawn(move || imp::publish(&recent, &title));
    #[cfg(not(windows))]
    let _ = (recent, title);
}

/// What follows the program in the command of a project: its path in quotes. Windows reads a
/// backslash before the closing quote as an escape (`"C:\"`): those are doubled.
#[cfg(any(windows, test))]
fn arguments(project: &str) -> String {
    let trailing = project.chars().rev().take_while(|c| *c == '\\').count();
    format!("\"{project}{}\"", "\\".repeat(trailing))
}

#[cfg(windows)]
mod imp {
    use super::{APP_ID, arguments};
    use crate::project;
    use std::path::{Path, PathBuf};
    use windows::{
        Win32::{
            Foundation::PROPERTYKEY,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile, STGM_READWRITE, StructuredStorage::PROPVARIANT,
            },
            UI::Shell::{
                Common::{IObjectArray, IObjectCollection},
                DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
                PropertiesSystem::IPropertyStore,
                SetCurrentProcessExplicitAppUserModelID, ShellLink,
            },
        },
        core::{GUID, HSTRING, Interface, PCWSTR, Result},
    };

    /// `System.Title`: the name of an entry of the list.
    const TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
        pid: 2,
    };
    /// `System.AppUserModel.ID`: the application a shortcut belongs to.
    const SHORTCUT_APP_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    /// Windows shows about ten entries; the others would be dropped anyway.
    const MOST: usize = 12;

    pub fn set_app_id() {
        // SAFETY: the string outlives the call, which copies it.
        let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) };
    }

    pub fn publish(recent: &[PathBuf], title: &str) {
        // SAFETY: COM is started on this thread for the calls below, and left after them; every
        // object they make is released before, at the end of the block.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            {
                let launcher = launcher();
                // An installed IDE only: a build run from its folder has no shortcut.
                if launcher
                    .file_name()
                    .is_some_and(|name| name == "atelier.exe")
                {
                    for shortcut in shortcuts() {
                        let _ = claim_shortcut(&shortcut);
                    }
                }
                let _ = fill(&launcher, recent, title);
            }
            CoUninitialize();
        }
    }

    /// What a project is started with: the bootstrap of an installed IDE (`atelier.exe`, above
    /// the `app` folder of the IDE), which updates it first; else the IDE itself.
    fn launcher() -> PathBuf {
        let ide = std::env::current_exe().unwrap_or_default();
        let bootstrap = ide
            .parent()
            .filter(|folder| folder.file_name().is_some_and(|name| name == "app"))
            .and_then(Path::parent)
            .map(|folder| folder.join("atelier.exe"));
        match bootstrap {
            Some(bootstrap) if bootstrap.is_file() => bootstrap,
            _ => ide,
        }
    }

    unsafe fn fill(launcher: &Path, recent: &[PathBuf], title: &str) -> Result<()> {
        unsafe {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            list.SetAppID(&HSTRING::from(APP_ID))?;
            let mut slots = 0;
            // What the user removed from the list: adding one of those again fails the whole list.
            let removed: IObjectArray = list.BeginList(&mut slots)?;
            let mut hidden = Vec::new();
            for index in 0..removed.GetCount().unwrap_or(0) {
                if let Ok(link) = removed.GetAt::<IShellLinkW>(index) {
                    let mut text = [0u16; 1024];
                    if link.GetArguments(&mut text).is_ok() {
                        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                        hidden.push(String::from_utf16_lossy(&text[..end]));
                    }
                }
            }
            let links: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            let mut shown = 0;
            for path in recent {
                let project = project::simplify(path);
                let arguments = arguments(&project.display().to_string());
                if shown == MOST || hidden.contains(&arguments) || !project.is_dir() {
                    continue;
                }
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(&HSTRING::from(launcher.as_os_str()))?;
                link.SetArguments(&HSTRING::from(arguments))?;
                link.SetIconLocation(&HSTRING::from(launcher.as_os_str()), 0)?;
                link.SetDescription(&HSTRING::from(project::display_path(path)))?;
                let properties: IPropertyStore = link.cast()?;
                let name = project::display_name(path);
                properties.SetValue(&TITLE, &PROPVARIANT::from(name.as_str()))?;
                properties.Commit()?;
                links.AddObject(&link)?;
                shown += 1;
            }
            if shown > 0 {
                list.AppendCategory(&HSTRING::from(title), &links)?;
            }
            list.CommitList()
        }
    }

    /// The shortcuts the installer and the user made for the IDE: the Start menu, the desktop,
    /// the taskbar.
    fn shortcuts() -> Vec<PathBuf> {
        let folder = |variable: &str, inside: &str| {
            std::env::var_os(variable).map(|base| PathBuf::from(base).join(inside))
        };
        [
            folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
            folder("USERPROFILE", "Desktop"),
            folder(
                "APPDATA",
                r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar",
            ),
        ]
        .into_iter()
        .flatten()
        .map(|folder| folder.join("Atelier IDE.lnk"))
        .filter(|shortcut| shortcut.is_file())
        .collect()
    }

    /// Gives the application id to a shortcut made before the IDE had one (the installer gives
    /// it since): without it, Windows shows no list next to the shortcut.
    unsafe fn claim_shortcut(shortcut: &Path) -> Result<()> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            file.Load(&HSTRING::from(shortcut.as_os_str()), STGM_READWRITE)?;
            let properties: IPropertyStore = link.cast()?;
            let id = PROPVARIANT::from(APP_ID);
            if properties.GetValue(&SHORTCUT_APP_ID)? == id {
                return Ok(());
            }
            properties.SetValue(&SHORTCUT_APP_ID, &id)?;
            properties.Commit()?;
            file.Save(PCWSTR::null(), true)
        }
    }
}

#[cfg(test)]
#[path = "../test/jump_list/tests.rs"]
mod tests;
