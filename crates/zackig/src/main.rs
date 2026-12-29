use global_hotkey::hotkey::{Code, HotKey, Modifiers};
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
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            let shortcut = HotKey::new(Some(Modifiers::ALT), Code::Space);
            let task = zackig::start(cx, instance, shortcut);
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
