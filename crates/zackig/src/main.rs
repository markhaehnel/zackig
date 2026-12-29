use gpui_kit::{
    App, AppContext, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use zackig::Panel;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(600.), px(72.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Zackig".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Panel::new(window, cx))
            });
            cx.spawn(async move |cx| {
                window.await.expect("Failed to open Zackig");
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
