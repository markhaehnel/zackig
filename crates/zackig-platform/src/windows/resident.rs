use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
};
use winreg::{RegKey, enums::*};

pub fn open_config(path: &Path) -> io::Result<()> {
    let mut buf = [0u16; 32768];
    // SAFETY: provide the full length of this writable UTF-16 buffer.
    let len = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    if len == 0 || len >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    let exe = PathBuf::from(OsString::from_wide(&buf[..len])).join("notepad.exe");
    Command::new(exe).arg(path).spawn()?;
    Ok(())
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Zackig";
fn command() -> io::Result<OsString> {
    let mut exe = OsString::from("\"");
    exe.push(std::env::current_exe()?);
    exe.push("\"");
    Ok(exe)
}

pub fn owns_login() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<OsString, _>(NAME))
        .is_ok_and(|value| command().is_ok_and(|exe| exe == value))
}

pub fn set_login(enable: bool) -> io::Result<()> {
    let exe = command()?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let key = if enable {
        user.create_subkey(RUN)?.0
    } else {
        user.open_subkey_with_flags(RUN, KEY_QUERY_VALUE | KEY_SET_VALUE)?
    };
    match key.get_value::<OsString, _>(NAME) {
        Ok(value) if value != exe => Err(io::ErrorKind::AlreadyExists.into()),
        Ok(_) if !enable => key.delete_value(NAME),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound && enable => key.set_value(NAME, &exe),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
