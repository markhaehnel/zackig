use crate::{IconBytes, Registrations, ScanError, Target, visit};
use core_graphics::{
    base::kCGImageAlphaPremultipliedLast,
    color_space::CGColorSpace,
    context::CGContext,
    geometry::{CGPoint, CGRect, CGSize},
    image::CGImage,
};
use foreign_types::ForeignType;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSComparisonResult, NSString, NSURL};
use std::{
    fs,
    io::Read,
    os::macos::fs::MetadataExt,
    os::unix::ffi::OsStrExt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

// Read the mount table without refreshing remote filesystems. Reject
// non-local prefixes before issuing metadata requests for their children.
struct Volumes(Vec<PathBuf>);
impl Volumes {
    fn snapshot() -> Result<Self, ScanError> {
        // SAFETY: the first call requests the count. The second writes at
        // most the supplied capacity. Only initialized entries are exposed.
        unsafe {
            let count = libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT);
            if count <= 0 {
                return Err(ScanError);
            }
            let mut mounts = Vec::<libc::statfs>::with_capacity(count as usize + 8);
            let bytes = (mounts.capacity() * size_of::<libc::statfs>())
                .try_into()
                .map_err(|_| ScanError)?;
            let n = libc::getfsstat(mounts.as_mut_ptr(), bytes, libc::MNT_NOWAIT);
            if n <= 0 || n as usize >= mounts.capacity() {
                return Err(ScanError);
            }
            mounts.set_len(n as usize);
            let remote = mounts
                .iter()
                .filter(|m| m.f_flags & libc::MNT_LOCAL as u32 == 0)
                .map(|m| {
                    let bytes: Vec<_> = m
                        .f_mntonname
                        .iter()
                        .copied()
                        .take_while(|c| *c != 0)
                        .map(|c| c as u8)
                        .collect();
                    PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
                })
                .collect();
            Ok(Self(remote))
        }
    }

    fn local(&self, path: &Path) -> bool {
        self.probe(path).unwrap_or(false)
    }

    fn probe(&self, path: &Path) -> Result<bool, ScanError> {
        if !path.is_absolute() {
            return Ok(false);
        }
        let mut prefix = PathBuf::new();
        for part in path.components() {
            if part == std::path::Component::ParentDir {
                return Ok(false);
            }
            prefix.push(part);
            // System temporary directories are commonly spelled /var or /tmp.
            if prefix == Path::new("/var") || prefix == Path::new("/tmp") {
                prefix = Path::new("/private").join(part);
            }
            if self.0.iter().any(|remote| same_mount_path(&prefix, remote)) {
                return Ok(false);
            }
            let meta = match prefix.symlink_metadata() {
                Ok(metadata) => metadata,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(_) => return Err(ScanError),
            };
            const SF_DATALESS: u32 = 0x40000000;
            if meta.is_symlink() || meta.st_flags() & SF_DATALESS != 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

// Called at every component boundary before metadata lookup. Conservatively
// treat spelling variants as the same mount even on case-sensitive volumes.
fn same_mount_path(prefix: &Path, mount: &Path) -> bool {
    let (Some(a), Some(b)) = (prefix.to_str(), mount.to_str()) else {
        return true;
    };
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    autoreleasepool(|_| {
        let a = NSString::from_str(a).decomposedStringWithCanonicalMapping();
        let b = NSString::from_str(b).decomposedStringWithCanonicalMapping();
        a.caseInsensitiveCompare(&b) == NSComparisonResult::Same
    })
}

pub fn local(path: &Path) -> bool {
    Volumes::snapshot().is_ok_and(|volumes| volumes.local(path))
}

pub fn roots() -> Vec<PathBuf> {
    let mut paths = vec![
        "/Applications".into(),
        "/System/Applications".into(),
        "/System/Library/CoreServices/Applications".into(),
    ];
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join("Applications"));
    }
    paths
}

fn scan_installed_root(
    apps: &mut Registrations,
    volumes: &Volumes,
    root: &Path,
) -> Result<(), ScanError> {
    // Optional roots may be absent or excluded. A metadata error must
    // abort the replacement snapshot instead of silently dropping apps.
    if volumes.probe(root)? {
        visit(root, |p| volumes.local(p), |p| inspect(apps, p, volumes))?;
    }
    Ok(())
}

pub fn scan(paths: &mut crate::PortableRoots, installed: bool) -> Result<Registrations, ScanError> {
    let mut apps = Registrations::default();
    let volumes = Volumes::snapshot()?;
    if installed {
        for root in roots() {
            scan_installed_root(&mut apps, &volumes, &root)?;
        }
        // Public Launch Services lookups are per-handler. Query representative
        // schemes and file types without opening a resource or walking a volume.
        autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            for scheme in [
                "https:",
                "mailto:",
                "file:///example.txt",
                "file:///example.pdf",
                "file:///example.png",
                "file:///example.mp4",
                "file:///example.zip",
                "file:///example.html",
            ] {
                let Some(url) = NSURL::URLWithString(&NSString::from_str(scheme)) else {
                    continue;
                };
                for app in workspace.URLsForApplicationsToOpenURL(&url).iter() {
                    if app.isFileURL()
                        && app
                            .host()
                            .is_none_or(|h| h.is_empty() || h.to_string() == "localhost")
                        && let Some(path) = app.path()
                    {
                        inspect(&mut apps, Path::new(&path.to_string()), &volumes);
                    }
                }
            }
        });
    }
    paths.refresh(&mut apps, |apps, root| {
        visit(root, |p| volumes.local(p), |p| inspect(apps, p, &volumes))
    });
    Ok(apps)
}

fn inspect(apps: &mut Registrations, path: &Path, volumes: &Volumes) -> bool {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    {
        return false;
    }
    // Never descend into bundles, including malformed ones.
    register(apps, path, volumes);
    true
}

pub(super) fn matches(path: &Path, id: &zackig_core::AppId) -> bool {
    let mut apps = Registrations::default();
    Volumes::snapshot().is_ok_and(|volumes| {
        register(&mut apps, path, &volumes).is_some() && apps.entries.contains_key(id)
    })
}

fn register(apps: &mut Registrations, path: &Path, volumes: &Volumes) -> Option<()> {
    if !volumes.local(path) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let contents = path.join("Contents");
    let info = contents.join("Info.plist");
    if !volumes.local(&info) || !info.is_file() {
        return None;
    }
    let plist = plist::Value::from_file(info).ok()?;
    let dict = plist.as_dictionary()?;
    let string = |key| dict.get(key).and_then(plist::Value::as_string);
    if string("CFBundlePackageType").is_some_and(|ty| ty != "APPL")
        || dict
            .get("LSBackgroundOnly")
            .and_then(plist::Value::as_boolean)
            == Some(true)
    {
        return None;
    }
    let exe = string("CFBundleExecutable")?;
    if Path::new(exe).file_name()? != exe {
        return None;
    }
    let binary = contents.join("MacOS").join(exe);
    if !volumes.local(&binary) {
        return None;
    }
    let meta = binary.metadata().ok()?;
    if !binary.starts_with(&path) || !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
        return None;
    }
    let mut magic = [0; 4];
    fs::File::open(binary).ok()?.read_exact(&mut magic).ok()?;
    if !matches!(
        u32::from_be_bytes(magic),
        0xfeedface
            | 0xcefaedfe
            | 0xfeedfacf
            | 0xcffaedfe
            | 0xcafebabe
            | 0xbebafeca
            | 0xcafebabf
            | 0xbfbafeca
    ) {
        return None;
    }
    // Some bundles abbreviate the Finder name to its last word (e.g. Code).
    // Keep the full name searchable when it also contains the display name.
    let stem = path.file_stem()?.to_str()?;
    let name = string("CFBundleDisplayName")
        .filter(|s| !s.is_empty())
        .filter(|s| {
            !stem
                .strip_suffix(*s)
                .is_some_and(|prefix| prefix.ends_with(' '))
        })
        .unwrap_or(stem);
    apps.bundle(path.clone(), name, string("CFBundleIdentifier"));
    Some(())
}

pub fn icon(target: Target) -> Option<IconBytes> {
    let Target::File(path) = target else {
        return None;
    };
    if !local(&path) {
        return None;
    }
    autoreleasepool(|_| {
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?));
        // SAFETY: all optional arguments may be nil. Both bindings represent
        // CGImageRef, transfer the retained reference to core-graphics.
        let image =
            unsafe { icon.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
        let source = unsafe { CGImage::from_ptr(Retained::into_raw(image).cast()) };
        let mut ctx = CGContext::create_bitmap_context(
            None,
            40,
            40,
            8,
            160,
            &CGColorSpace::create_device_rgb(),
            kCGImageAlphaPremultipliedLast,
        );
        ctx.draw_image(
            CGRect::new(&CGPoint::new(0., 0.), &CGSize::new(40., 40.)),
            &source,
        );
        let mut pixels = ctx.data().to_vec();
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        Some(IconBytes {
            width: 40,
            height: 40,
            pixels,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_with_short_display_name_is_searchable_by_finder_name() {
        let temp = tempfile::tempdir().unwrap();
        let bundle = temp.path().join("Visual Studio Code.app");
        let contents = bundle.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        let exe = contents.join("MacOS/Code");
        fs::write(&exe, 0xfeedfacfu32.to_be_bytes()).unwrap();
        fs::set_permissions(exe, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0"?>
            <plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Code</string>
            <key>CFBundleDisplayName</key><string>Code</string>
            </dict></plist>"#,
        )
        .unwrap();
        let mut apps = Registrations::default();
        register(&mut apps, &bundle, &Volumes(vec![])).unwrap();
        let search = zackig_core::Search::new(apps.catalog(), &Default::default());
        assert_eq!(search.rank("Visual Studi", 0).len(), 1);
        assert_eq!(search.rank("Code", 0), search.rank("Visual Studi", 0));
    }

    #[test]
    fn case_variant_mount_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let alias = root.join("mounted");
        fs::create_dir(&alias).unwrap();
        let volumes = Volumes(vec![root.join("Mounted")]);
        assert!(!volumes.local(&alias));
        let alias = root.join("a\u{308}pps");
        fs::create_dir(&alias).unwrap();
        let volumes = Volumes(vec![root.join("Äpps")]);
        assert!(!volumes.local(&alias));
    }

    #[test]
    fn installed_root_metadata_failure_aborts_scan() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let volumes = Volumes(vec![root.join("excluded")]);
        let mut apps = Registrations::default();
        fs::create_dir(root.join("excluded")).unwrap();
        for path in [root.join("missing"), root.join("excluded")] {
            assert!(scan_installed_root(&mut apps, &volumes, &path).is_ok());
        }
        // Exercise an actual metadata error even when running as root.
        let broken = root.join("a".repeat(4096));
        assert_ne!(
            broken.symlink_metadata().unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(scan_installed_root(&mut apps, &volumes, &broken).is_err());
    }

    #[test]
    fn remote_volume_is_pruned_before_inspection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let remote = root.join("Mounted");
        fs::create_dir(&remote).unwrap();
        fs::write(remote.join("placeholder"), b"").unwrap();
        let volumes = Volumes(vec![remote.clone()]);
        assert!(!volumes.local(&remote));
        assert!(!volumes.local(&remote.join("placeholder")));
        let mut count = 0;
        visit(
            &root,
            |path| volumes.local(path),
            |path| {
                assert!(path == root);
                count += 1;
                false
            },
        )
        .unwrap();
        assert_eq!(count, 1);
    }
}
