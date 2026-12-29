use gpui::{AppContext, TestAppContext};
use gpui_kit::base::Root;
use zackig::Panel;

#[gpui::test]
fn edits_in_middle(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut panel = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Panel::new(window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();

    cx.simulate_input("vim");
    panel.read_with(cx, |panel, _| assert_eq!(panel.query(), "vim"));
    cx.simulate_keystrokes("left backspace");
    panel.read_with(cx, |panel, _| assert_eq!(panel.query(), "vm"));
    cx.simulate_input("i");
    panel.read_with(cx, |panel, _| assert_eq!(panel.query(), "vim"));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("vi");
    panel.read_with(cx, |panel, _| assert_eq!(panel.query(), "vi"));
}
