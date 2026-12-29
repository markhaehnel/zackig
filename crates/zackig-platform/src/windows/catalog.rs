use crate::{IconBytes, Registrations, ScanError, Target, visit};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, RPC_E_CHANGED_MODE, SIZE},
        Graphics::Gdi::*,
        Storage::{FileSystem::*, Packaging::Appx::GetPackagesByPackageFamily},
        System::{Com::*, Environment::ExpandEnvironmentStringsW},
        UI::Shell::*,
    },
    core::{HSTRING, Interface, PWSTR},
};
use winreg::{RegKey, enums::*};

pub(super) struct Apartment(bool);
impl Apartment {
    pub(super) fn enter() -> Result<Self, ScanError> {
        // SAFETY: thread-local initialization, balanced only on success.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(ScanError);
        }
        Ok(Self(hr.is_ok()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

fn string(value: PWSTR) -> Option<String> {
    // SAFETY: shell display names and known folder paths are null-terminated
    // and transfer ownership of a CoTaskMem allocation.
    unsafe {
        let s = value.to_string().ok();
        CoTaskMemFree(Some(value.0.cast()));
        s
    }
}

pub fn roots() -> Vec<PathBuf> {
    [FOLDERID_Programs, FOLDERID_CommonPrograms]
        .into_iter()
        .filter_map(|id| {
            let path = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None) }.ok()?;
            string(path).map(PathBuf::from)
        })
        .collect()
}

fn readable(attrs: u32) -> bool {
    attrs
        & (FILE_ATTRIBUTE_REPARSE_POINT.0
            | FILE_ATTRIBUTE_OFFLINE.0
            | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0)
        == 0
}

pub(crate) fn local(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return false;
    };
    let root = HSTRING::from(format!("{}:\\", drive as char));
    if !path.is_absolute() || !matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3 | 5 | 6) {
        return false;
    }
    // Test components in order so a junction is never followed to query
    // its children. INVALID_FILE_ATTRIBUTES also fails the mask.
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component);
        match component {
            Component::ParentDir => return false,
            Component::Normal(_)
                if !readable(unsafe { GetFileAttributesW(&HSTRING::from(prefix.as_os_str())) }) =>
            {
                return false;
            }
            _ => {}
        }
    }
    true
}

pub fn scan(paths: &[PathBuf], installed: bool) -> Result<Registrations, ScanError> {
    let _com = Apartment::enter()?;
    let mut apps = Registrations::default();
    if installed {
        let menus = roots();
        if menus.is_empty() {
            return Err(ScanError);
        }
        for path in menus {
            if local(&path) && path.try_exists().map_err(|_| ScanError)? {
                directory(&mut apps, &path)?;
            }
        }
        app_paths(&mut apps);
        packages(&mut apps).map_err(|_| ScanError)?;
    }
    for path in paths {
        if !local(path) {
            return Err(ScanError);
        }
        directory(&mut apps, path)?;
    }
    Ok(apps)
}

fn directory(apps: &mut Registrations, root: &Path) -> Result<(), ScanError> {
    visit(root, local, |path| {
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            return false;
        };
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
        {
            if let Some(target) = link(path).and_then(|p| executable(&p)) {
                apps.shortcut(&target, name, "");
            }
        } else if let Some(target) = executable(path) {
            apps.executable(target, name);
        }
        false
    })
}

pub(super) fn executable(path: &Path) -> Option<PathBuf> {
    if !path.extension()?.eq_ignore_ascii_case("exe") || !local(path) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    if !path.extension()?.eq_ignore_ascii_case("exe") || !local(&path) || !path.is_file() {
        return None;
    }
    // Check both DOS and PE signatures and reject DLLs renamed to .exe.
    let mut file = File::open(&path).ok()?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let offset = u32::from_le_bytes(dos[60..].try_into().ok()?);
    file.seek(SeekFrom::Start(offset.into())).ok()?;
    let mut pe = [0; 24];
    file.read_exact(&mut pe).ok()?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    (&pe[..4] == b"PE\0\0" && flags & 0x2002 == 2).then_some(path)
}

fn link(path: &Path) -> Option<PathBuf> {
    // SAFETY: apartment active, all strings and output buffers live through
    // the calls. Never Resolve (may search network shares) or invoke the link.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(shell_path(path).as_os_str()), STGM_READ)
            .ok()?;
        let mut buf = vec![0; 32768];
        link.GetArguments(&mut buf).ok()?;
        if buf[0] != 0 {
            return None;
        }
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let end = buf.iter().position(|v| *v == 0)?;
        expand(&String::from_utf16(&buf[..end]).ok()?)
    }
}

fn expand(value: &str) -> Option<PathBuf> {
    let mut buf = vec![0; 32768];
    let len = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(value), Some(&mut buf)) } as usize;
    if len == 0 || len > buf.len() {
        return None;
    }
    Some(String::from_utf16(&buf[..len - 1]).ok()?.into())
}

fn app_paths(apps: &mut Registrations) {
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(keys) = RegKey::predef(hive).open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\App Paths",
                KEY_READ | view,
            ) else {
                continue;
            };
            for key in keys.enum_keys().flatten() {
                let Ok(value) = keys
                    .open_subkey(key)
                    .and_then(|k| k.get_value::<String, _>(""))
                else {
                    continue;
                };
                if let Some(path) =
                    expand(value.trim().trim_matches('"')).and_then(|p| executable(&p))
                    && let Some(name) = path.file_stem().and_then(|s| s.to_str())
                {
                    apps.executable(path.clone(), name);
                }
            }
        }
    }
}

pub(super) fn packages(apps: &mut Registrations) -> windows::core::Result<()> {
    // SAFETY: shell objects stay in the current apartment. Request only
    // display names and use a sizing call to check for installed packages.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut slot = [None];
            items.Next(&mut slot, None)?;
            let Some(item) = slot[0].take() else { break };
            let display = |kind| item.GetDisplayName(kind).ok().and_then(string);
            let Some(id) = display(SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let Some((family, _)) = id.split_once('!') else {
                continue;
            };
            let mut count = 0;
            let mut length = 0;
            if GetPackagesByPackageFamily(
                &HSTRING::from(family),
                &mut count,
                None,
                &mut length,
                None,
            ) == ERROR_INSUFFICIENT_BUFFER
                && let Some(name) = display(SIGDN_NORMALDISPLAY)
            {
                apps.package(&id, &name);
            }
        }
    }
    Ok(())
}

// The shell rejects verbatim drive paths. Keep canonical identities and
// simplify only when the legacy representation is unambiguous.
pub(super) fn shell_path(path: &Path) -> &Path {
    dunce::simplified(path)
}

pub fn icon(target: Target) -> Option<IconBytes> {
    let _com = Apartment::enter().ok()?;
    let path = match target {
        Target::File(path) if local(&path) => HSTRING::from(shell_path(&path).as_os_str()),
        Target::File(_) => return None,
        Target::Package(id) => HSTRING::from(format!(r"shell:AppsFolder\{id}")),
    };
    // SAFETY: release both GDI objects after copying the top-down BGRA bits.
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&path, None).ok()?;
        let bitmap = factory
            .GetImage(SIZE { cx: 40, cy: 40 }, SIIGBF_ICONONLY)
            .ok()?;
        let pixels = bitmap_pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        pixels
    }
}

fn bitmap_pixels(bitmap: HBITMAP) -> Option<IconBytes> {
    // The shell may return a smaller icon than requested. Size the DIB
    // using the actual bitmap before handing the pixel buffer to GDI.
    unsafe {
        let mut size = BITMAP::default();
        if GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some(std::ptr::addr_of_mut!(size).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (size.bmWidth as u32, size.bmHeight as u32);
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size.bmWidth;
        info.bmiHeader.biHeight = -size.bmHeight;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut pixels = vec![0; (width * height * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        (lines == size.bmHeight).then_some(IconBytes {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_path_accepts_canonical_drive_names() {
        let path = Path::new(r"\\?\C:\Apps\Probe.exe");
        assert_eq!(shell_path(path), Path::new(r"C:\Apps\Probe.exe"));
        let unc = Path::new(r"\\?\UNC\server\share\Probe.exe");
        assert_eq!(shell_path(unc), unc);
    }

    #[test]
    fn placeholders_and_reparse_points_are_not_read() {
        for flag in [
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        ] {
            assert!(!readable(FILE_ATTRIBUTE_DIRECTORY.0 | flag.0));
            assert!(!readable(FILE_ATTRIBUTE_ARCHIVE.0 | flag.0));
        }
        assert!(readable(FILE_ATTRIBUTE_DIRECTORY.0));
        assert!(!local(Path::new(r"\\?\UNC\server\share\app")));
    }
}
