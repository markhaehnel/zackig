use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn open_config(path: &Path) -> io::Result<()> {
    Command::new("/usr/bin/open")
        .arg("-e")
        .arg(path)
        .status()?
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("Cannot open config"))
}

const LABEL: &str = "local.zackig.launcher";

fn agent() -> io::Result<(PathBuf, plist::Value)> {
    let path = dirs::home_dir()
        .ok_or_else(|| io::Error::other("Missing home directory"))?
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"));
    let exe = std::env::current_exe()?
        .into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidData)?;
    let mut dict = plist::Dictionary::new();
    dict.insert("Label".into(), LABEL.into());
    dict.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![exe.into()]),
    );
    dict.insert("RunAtLoad".into(), true.into());
    Ok((path, plist::Value::Dictionary(dict)))
}

pub fn owns_login() -> bool {
    agent().is_ok_and(|(path, value)| plist::Value::from_file(path).is_ok_and(|v| v == value))
}

pub fn set_login(enable: bool) -> io::Result<()> {
    let (path, value) = agent()?;
    if path.try_exists()? {
        if plist::Value::from_file(&path).map_err(io::Error::other)? != value {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if !enable {
            fs::remove_file(path)?;
        }
    } else if enable {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        value.to_writer_xml(&mut tmp).map_err(io::Error::other)?;
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}
