use std::{
    fs,
    path::{Path, PathBuf},
};
use zackig::Index;
use zackig_core::{AppId, Catalog};
use zackig_platform::{Discovery, Registrations};

#[test]
fn application_targets_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut apps = Registrations::default();
    let native = PathBuf::from("Example.app");
    apps.bundle(native.clone(), "Fallback", None);
    apps.bundle(native.clone(), "Example", Some("demo.example"));
    apps.bundle("Duplicate.app".into(), "Duplicate", Some("demo.example"));
    apps.bundle(native, "Example", None);
    apps.package("Example_123!App", "Packaged");
    apps.package("Example_123!App", "Packaged again");
    let portable = PathBuf::from("Portable.exe");
    apps.executable(portable.clone(), "Portable");
    apps.shortcut(&portable, "Duplicate", "");
    apps.shortcut(Path::new("Other.exe"), "Shortcut", "");
    for (path, args) in [
        ("Folder", ""),
        ("Doc.pdf", ""),
        ("https://example.com", ""),
        ("script.cmd", ""),
        ("script.ps1", ""),
        ("cmd.exe", "/c start"),
        ("powershell.exe", ""),
        ("explorer.exe", "shell:AppsFolder"),
        ("App.exe", "--run script"),
    ] {
        apps.shortcut(Path::new(path), "Reject", args);
    }
    let catalog = apps.catalog();
    let ids: Vec<_> = catalog.entries().map(|entry| entry.id.clone()).collect();
    let expected_app_ids = [
        "bundle:demo.example",
        "package:Example_123!App",
        "path:Other.exe",
        "path:Portable.exe",
    ]
    .map(|s| AppId(s.into()));
    assert_eq!(ids, expected_app_ids);

    let mut index = Index::default();
    assert!(index.publish(2, catalog));
    assert!(!index.publish(1, Catalog::default()));
    assert!(!index.publish(2, Catalog::default()));
    let scan = Discovery::default();
    fs::write(root.join("inaccessible"), b"file").unwrap();
    assert!(scan.scan_roots(&[root.join("inaccessible")]).is_err());
    assert!(
        expected_app_ids
            .iter()
            .all(|id| index.search.get(id).is_some())
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(root, root.join("loop")).unwrap();
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(root, root.join("loop"));
    assert!(index.publish(3, scan.scan_roots(&[root.to_owned()]).unwrap()));
    assert!(
        expected_app_ids
            .iter()
            .all(|id| index.search.get(id).is_none())
    );
}

#[test]
#[ignore = "read installed desktop registrations and verify disposable native fixtures"]
fn native_discovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let target = fixture(root);
    #[cfg(windows)]
    link_fixture(root, &target);
    let scanner = Discovery::default();
    let roots = [root.to_owned(), root.to_owned()];
    let catalog = scanner.scan(&roots).unwrap();
    let mut matches = catalog
        .entries()
        .filter(|entry| entry.name == "ZackigDiscoveryProbe");
    let id = matches.next().expect("missing fixture").id.clone();
    assert!(matches.next().is_none());
    assert!(catalog.entries().count() > 1);
    assert!(scanner.icon(&id).is_some());
    assert!(scanner.scan_roots(&[root.join("missing")]).is_err());
    assert!(scanner.target(&id).is_some());
    if target.is_dir() {
        fs::remove_dir_all(target).unwrap();
    } else {
        fs::remove_file(target).unwrap();
    }
    assert!(scanner.scan(&roots).unwrap().get(&id).is_none());
    assert!(scanner.icon(&id).is_none());
}

#[cfg(target_os = "macos")]
fn fixture(root: &Path) -> PathBuf {
    let bundle = root.join("ZackigDiscoveryProbe.app");
    let contents = bundle.join("Contents");
    fs::create_dir_all(contents.join("MacOS")).unwrap();
    fs::copy("/usr/bin/true", contents.join("MacOS/Probe")).unwrap();
    fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>test.zackig.discovery</string>
        <key>CFBundlePackageType</key><string>APPL</string>
        <key>CFBundleExecutable</key><string>Probe</string>
        </dict></plist>"#,
    )
    .unwrap();
    bundle
}

#[cfg(windows)]
fn fixture(root: &Path) -> PathBuf {
    let exe = root.join("ZackigDiscoveryProbe.exe");
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    exe
}

#[cfg(windows)]
fn link_fixture(root: &Path, exe: &Path) {
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    let links = root.join("Links");
    fs::create_dir(&links).unwrap();
    // SAFETY: this test thread owns the apartment and uses only disposable
    // file targets. No shortcut is ever invoked.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        for (name, args) in [("Rejected", "/c start"), ("Allowed", ""), ("Second", "")] {
            let item: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            item.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            item.SetArguments(&HSTRING::from(args)).unwrap();
            let file: IPersistFile = item.cast().unwrap();
            let path = links.join(format!("{name}.lnk"));
            file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
        }
        CoUninitialize();
    }
    let scan = Discovery::default();
    let catalog = scan.scan_roots(std::slice::from_ref(&links)).unwrap();
    assert_eq!(catalog.entries().count(), 1);
    assert!(catalog.entries().all(|e| e.name == "Allowed"));
    fs::remove_file(links.join("Allowed.lnk")).unwrap();
    fs::remove_file(links.join("Second.lnk")).unwrap();
    assert_eq!(scan.scan_roots(&[links]).unwrap().entries().count(), 0);
}

#[test]
fn redirected_roots_are_not_traversed() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let redirect = dir.path().join("redirect");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&nested, &redirect).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(&nested, &redirect).is_err() {
        // Unprivileged symlink creation requires Developer Mode.
        assert!(!Discovery::valid_root(Path::new(r"\\server\share\apps")));
        return;
    }
    assert!(!Discovery::valid_root(&redirect));
    assert!(Discovery::default().scan_roots(&[redirect]).is_err());
}

#[test]
fn mixed_roots_cold_start_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let healthy = dir.path().join("healthy");
    fs::create_dir(&healthy).unwrap();
    fixture(&healthy);
    let mut index = Index::default();
    for generation in 1..=2 {
        let missing = dir.path().join(format!("missing-{generation}"));
        let scanner = Discovery::default();
        let mut roots = zackig_platform::PortableRoots::new(&[missing.clone(), healthy.clone()]);
        let catalog = scanner.refresh(&mut roots, false).unwrap();
        assert_eq!(roots.unavailable(), 1);
        let id = catalog.entries().next().unwrap().id.clone();
        assert!(index.publish(generation, catalog));
        assert!(index.search.get(&id).is_some());
        assert!(scanner.target(&id).is_some());

        // The formerly missing root comes online while the healthy one
        // disconnects. Keep its last good registry only in this monitor.
        fs::create_dir(&missing).unwrap();
        let offline = dir.path().join("offline");
        fs::rename(&healthy, &offline).unwrap();
        let next = Discovery::default();
        assert!(next.refresh(&mut roots, false).unwrap().get(&id).is_some());
        assert!(next.target(&id).is_some());
        let mut replaced = zackig_platform::PortableRoots::new(&[missing, healthy.clone()]);
        assert!(
            next.refresh(&mut replaced, false)
                .unwrap()
                .get(&id)
                .is_none()
        );
        assert!(next.target(&id).is_none());
        fs::rename(offline, &healthy).unwrap();
    }
}
