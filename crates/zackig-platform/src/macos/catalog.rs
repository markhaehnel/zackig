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
use objc2_foundation::{NSString, NSURL};
use std::{
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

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

pub fn scan(paths: &[PathBuf], installed: bool) -> Result<Registrations, ScanError> {
    let mut apps = Registrations::default();
    if installed {
        for root in roots() {
            if root.try_exists().map_err(|_| ScanError)? {
                visit(&root, |p| inspect(&mut apps, p))?;
            }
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
                        && let Some(path) = app.path()
                    {
                        inspect(&mut apps, Path::new(&path.to_string()));
                    }
                }
            }
        });
    }
    for root in paths {
        visit(root, |p| inspect(&mut apps, p))?;
    }
    Ok(apps)
}

fn inspect(apps: &mut Registrations, path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    {
        return false;
    }
    // Never descend into bundles, including malformed ones.
    register(apps, path);
    true
}

fn register(apps: &mut Registrations, path: &Path) -> Option<()> {
    let path = path.canonicalize().ok()?;
    let contents = path.join("Contents");
    let plist = plist::Value::from_file(contents.join("Info.plist")).ok()?;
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
    let binary = contents.join("MacOS").join(exe).canonicalize().ok()?;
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
    let name = string("CFBundleDisplayName")
        .filter(|s| !s.is_empty())
        .unwrap_or(path.file_stem()?.to_str()?);
    apps.bundle(path.clone(), name, string("CFBundleIdentifier"));
    Some(())
}

pub fn icon(target: Target) -> Option<IconBytes> {
    let Target::File(path) = target else {
        return None;
    };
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
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Some(IconBytes {
            width: 40,
            height: 40,
            pixels,
        })
    })
}
