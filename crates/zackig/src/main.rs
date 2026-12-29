#![cfg_attr(windows, windows_subsystem = "windows")]
use gpui_kit::QuitMode;
use zackig_platform::Instance;

fn main() -> std::io::Result<()> {
    let dir = dirs::data_local_dir()
        .ok_or_else(|| std::io::Error::other("Missing user data directory"))?
        .join("Zackig");
    let Some(instance) = Instance::acquire(&dir)? else {
        eprintln!("Zackig is already running.");
        return Ok(());
    };
    let config = zackig::ConfigFile::user()?;
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            let cache = dirs::cache_dir()
                .map(|root| zackig::AppCache::new(root.join("Zackig").join("Cache")));
            let task = zackig::start_resident(cx, instance, config, dir, cache);
            cx.spawn(async move |cx| {
                if let Err(error) = task.await {
                    eprintln!("Cannot open Zackig: {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    Ok(())
}
