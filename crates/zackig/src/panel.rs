use crate::{licenses::Licenses, panel_style::PanelStyle, worker::Worker};
use gpui_kit::{
    Entity, ScrollHandle, Window,
    component::button::{Button, ButtonVariants},
    component::input::{Input, InputEditsEvent, InputState},
    component::{ActiveTheme, Icon, Sizable, Theme, ThemeMode},
    div,
    prelude::*,
    px,
};
use zackig_calc::{FormatOptions, Formats};
use zackig_core::{Confirmation, CopyMode};
use zackig_platform::Desktop;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use zackig_core::{
    ActionError, Activation, AppRequest, Catalog, Config, Direction, Display, FIELD_HEIGHT,
    Modifiers, QueryId, RESULT_PADDING, Router, Row, Session, action, direct_index,
};

fn locales(config: &Config) -> (String, String) {
    let system = zackig_platform::system_locale();
    let resolve = |tag: &String| {
        if tag == "system" {
            system.clone()
        } else {
            tag.clone()
        }
    };
    (
        resolve(&config.output_locale),
        resolve(&config.clipboard_locale),
    )
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn modifiers(m: &gpui_kit::Modifiers) -> Option<Modifiers> {
    let (primary, other) = if cfg!(windows) {
        (m.control, m.platform)
    } else {
        (m.platform, m.control)
    };
    (!m.alt && !other && !m.function).then_some(Modifiers {
        primary,
        shift: m.shift,
    })
}

#[derive(PartialEq)]
enum Selection {
    Automatic,
    App,
    Preview,
}

type CopyHandler = Box<dyn Fn(&str) -> Result<(), zackig_platform::ClipboardError>>;

pub struct Panel {
    copy_handler: Option<CopyHandler>,
    pub(crate) display: Display,
    theme: Option<ThemeMode>,
    pub(crate) router: Router,
    worker: Worker,
    pub(crate) rates: crate::rates::Rates,
    locales: (String, String),
    options: Arc<FormatOptions>,
    formats: Option<Formats>,
    selection: Selection,
    row_generation: u64,
    pub(crate) index: crate::Index,
    pub(crate) discover: bool,
    pub(crate) monitor: Option<crate::index::Monitor>,
    selected: Option<usize>,
    precise: bool,
    pending: Option<Arc<AtomicBool>>,
    action_error: Option<ActionError>,
    scroll: ScrollHandle,
    pub(crate) licenses: Option<Licenses>,
    pub(crate) lifecycle: Option<crate::lifecycle::Lifecycle>,
    pub(crate) input: Entity<InputState>,
    pub(crate) session: Session,
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // GPUI dispatches bound actions before raw key capture. Suppress
        // Root's Tab navigation and Input's Enter actions just in this field.
        cx.bind_keys(
            ["tab", "enter", "shift-enter"].map(|key| {
                gpui_kit::KeyBinding::new(key, gpui_kit::NoAction, Some("Zackig > Input"))
            }),
        );
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search apps or calculate"));
        cx.subscribe(&input, |panel, _, event: &InputEditsEvent, cx| {
            if let Some((_, text)) = event.edits().last() {
                let start = event
                    .edits()
                    .iter()
                    .map(|(edit, _)| edit.start_byte)
                    .min()
                    .unwrap();
                panel.session.edit_from(start, text.to_string());
                panel.refresh_results();
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |field, cx| field.focus(window, cx));
        Self::apply_appearance(None, window, cx);
        cx.observe_window_appearance(window, |panel, window, cx| {
            if panel.theme.is_none() {
                Self::apply_appearance(None, window, cx);
            }
        })
        .detach();
        let config = Config::default();
        let locales = locales(&config);
        Self {
            copy_handler: None,
            display: Display::Primary,
            theme: None,
            router: Router::new(Activation(0)),
            rates: Default::default(),
            worker: Worker::start(cx, |input, context| async move {
                zackig_calc::evaluate(&input, &context)
            }),
            options: Arc::new(FormatOptions::new(&locales.0, &locales.1, config.precision)),
            locales,
            formats: None,
            selection: Selection::Automatic,
            row_generation: 0,
            index: crate::Index::default(),
            discover: false,
            monitor: None,
            selected: Some(0),
            precise: false,
            pending: None,
            action_error: None,
            scroll: ScrollHandle::new(),
            licenses: None,
            lifecycle: None,
            input,
            session: Session::default(),
        }
    }

    /// None follows the system. Display changes apply on the next activation.
    pub fn configure_panel(
        &mut self,
        config: &Config,
        theme: Option<ThemeMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.display = config.display;
        if self.precise != config.precise_window_control {
            self.pending = None;
        }
        self.precise = config.precise_window_control;
        self.index.search.configure(config);
        let locales = locales(config);
        let reevaluate = self.options.precision != config.precision || self.locales != locales;
        if reevaluate {
            self.options = Arc::new(FormatOptions::new(&locales.0, &locales.1, config.precision));
            self.locales = locales;
        }
        let rates_changed = self.configure_rates(config.currency_enabled, cx);
        self.refresh_catalog(reevaluate || rates_changed);
        cx.notify();
        self.theme = theme;
        Self::apply_appearance(theme, window, cx);
        #[cfg(target_os = "macos")]
        if let Some(life) = &self.lifecycle {
            life.desktop.set_glass_appearance(config.theme);
        }
    }

    fn apply_appearance(theme: Option<ThemeMode>, window: &mut Window, cx: &mut Context<Self>) {
        match theme {
            Some(mode) => Theme::change(mode, Some(window), cx),
            None => Theme::sync_system_appearance(Some(window), cx),
        }
        Theme::update(cx, |theme| {
            theme.colors.caret =
                gpui_kit::rgb(if theme.is_dark() { 0x80afff } else { 0x2658ac }).into();
        });
    }

    pub fn set_catalog(&mut self, catalog: Catalog, cx: &mut Context<Self>) {
        self.index.search.replace_catalog(catalog);
        self.refresh_catalog(false);
        cx.notify();
    }

    pub(crate) fn refresh_catalog(&mut self, reevaluate: bool) {
        let old = self.router.rows().len();
        let selected = self.selected.and_then(|i| self.router.rows().get(i));
        let previous = selected.and_then(Row::app).map(|app| app.id.clone());
        let preview = selected.is_some() && previous.is_none();
        if reevaluate && self.router.current().is_some() {
            self.pending = None;
            self.formats = None;
            let id = self.router.begin_session(&mut self.session);
            self.worker
                .submit(id, &self.session, self.options.clone(), &self.rates);
        }
        self.router.refresh_apps(&self.index.search, unix_seconds());
        if let Some(id) = previous {
            self.selected = self
                .router
                .rows()
                .iter()
                .position(|row| row.app().is_some_and(|app| app.id == id));
            if self.selected.is_none() {
                // Do not silently substitute another result for the removed row.
                self.pending = None;
                self.action_error = Some(ActionError::Unavailable);
            }
        } else if preview && self.selection == Selection::Automatic {
            self.selected = Some(0);
        } else if preview {
            self.selected = self
                .router
                .rows()
                .iter()
                .position(|row| row.app().is_none());
        }
        self.update_layout(old);
    }

    fn update_layout(&mut self, _old: usize) {
        self.row_generation += 1;
        if let Some(i) = self.selected {
            self.scroll.scroll_to_item(i);
        }
        #[cfg(windows)]
        if _old != self.router.rows().len() {
            self.resize_results();
        }
    }

    pub(crate) fn dismiss_results(&mut self) {
        self.worker.cancel();
        self.formats = None;
        self.router.dismiss();
    }

    pub(crate) fn refresh_results(&mut self) {
        self.pending = None;
        self.action_error = None;
        let old = self.router.rows().len();
        let Some(activation) = self.session.active() else {
            self.dismiss_results();
            return;
        };
        if self.router.activation() != activation {
            self.router = Router::new(activation);
        }
        self.formats = None;
        let id = self.router.begin_session(&mut self.session);
        self.worker
            .submit(id, &self.session, self.options.clone(), &self.rates);
        self.router.refresh_apps(&self.index.search, unix_seconds());
        self.selected = Some(0);
        self.selection = Selection::Automatic;
        self.update_layout(old);
    }

    pub(crate) fn publish(
        &mut self,
        id: QueryId,
        outcome: zackig_calc::Outcome,
        formats: Option<Formats>,
        cx: &mut Context<Self>,
    ) {
        if self.session.active() != Some(id.activation) {
            return;
        }
        let old = self.router.rows().len();
        let selected = self
            .selected
            .and_then(|i| self.router.rows().get(i))
            .and_then(Row::app)
            .map(|app| app.id.clone());
        if !self.router.accept(id, outcome) || old == self.router.rows().len() {
            return;
        }
        self.formats = formats;
        if self.selection == Selection::Preview {
            self.selected = self
                .router
                .rows()
                .iter()
                .position(|row| row.app().is_none());
        } else if self.selection == Selection::App
            && let Some(id) = selected
        {
            self.selected = self
                .router
                .rows()
                .iter()
                .position(|row| row.app().is_some_and(|app| app.id == id));
        }
        self.update_layout(old);
        cx.notify();
    }

    pub(crate) fn sync_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // set_value resets undo and suppresses Change, preserving the history cursor.
        let query = self.query();
        self.input
            .update(cx, |field, cx| field.set_value(query, window, cx));
        self.refresh_results();
        cx.notify();
    }

    fn direct(&self, digit: usize, rendered_generation: u64) -> Option<usize> {
        // The old frame's geometry cannot address a refreshed catalog,
        // even if its length has not changed.
        if rendered_generation != self.row_generation {
            return None;
        }
        // GPUI's top_item and bottom_item can include a row touching
        // the viewport boundary. Count only fully visible items.
        let bounds = self.scroll.bounds();
        let offset = self.scroll.offset().y;
        let mut visible = (self.scroll.top_item()..=self.scroll.bottom_item())
            .filter(|&i| {
                self.scroll.bounds_for_item(i).is_some_and(|b| {
                    b.top() + offset >= bounds.top() && b.bottom() + offset <= bounds.bottom()
                })
            })
            .take(8);
        let first = visible.next()?;
        direct_index(digit, first..first + 1 + visible.count())
    }

    /// The isolated desktop harness supplies a process-local clipboard.
    pub fn set_copy_handler(
        &mut self,
        handler: impl Fn(&str) -> Result<(), zackig_platform::ClipboardError> + 'static,
    ) {
        self.copy_handler = Some(Box::new(handler));
    }

    pub fn selected_row(&self) -> Option<(usize, &Row)> {
        let index = self.selected?;
        Some((index, self.router.rows().get(index)?))
    }

    pub fn action_error(&self) -> Option<&ActionError> {
        self.action_error.as_ref()
    }

    pub fn discovery(&self) -> Option<&zackig_platform::Discovery> {
        Some(self.lifecycle.as_ref()?.desktop.discovery.as_ref())
    }

    pub fn editor(&self) -> Entity<InputState> {
        self.input.clone()
    }

    fn continue_result(
        &mut self,
        id: QueryId,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_some()
            || self
                .lifecycle
                .as_ref()
                .is_some_and(|life| !life.desktop.key())
        {
            return;
        }
        if let (Some(Row::Calculation(value)), Some(formats)) =
            (self.router.row(id, index), &self.formats)
            && self.session.confirm(
                id,
                value.clone(),
                Confirmation::Tab(formats.display.clone()),
            )
        {
            self.sync_query(window, cx);
        }
    }

    fn perform(
        &mut self,
        id: QueryId,
        index: usize,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_some()
            || (self.selection == Selection::Preview && self.selected.is_none())
        {
            return;
        }
        let Some(activation) = self.session.active() else {
            return;
        };
        if id.activation != activation {
            return;
        }
        let Some(row) = self.router.row(id, index) else {
            return;
        };
        if let Some(mode) = CopyMode::for_row(row, mods) {
            let (Some(formats), Row::Calculation(value)) = (&self.formats, row) else {
                return;
            };
            if self
                .lifecycle
                .as_ref()
                .is_some_and(|life| !life.desktop.key())
            {
                return;
            }
            let transfer = match (&self.copy_handler, &self.lifecycle) {
                (Some(copy), _) => mode.transfer(formats, copy),
                (_, Some(life)) => mode.transfer(formats, |text| life.desktop.copy(text)),
                _ => return,
            };
            match transfer {
                Ok(event) => {
                    if self.session.confirm(id, value.clone(), Confirmation::Copy) {
                        self.dispatch(event, window, cx);
                    }
                }
                Err(error) => {
                    self.action_error = Some(error);
                    cx.notify();
                }
            }
            return;
        }
        let Some(op) = action(row, mods) else { return };
        let Some(app) = row.app() else { return };
        let request = AppRequest::new(&self.index.search, &app.id, op);
        let Some(query) = self.router.launch_query(id) else {
            return;
        };
        let currency_enabled = self.rates.enabled;
        let rates = self.rates.table.clone();
        let precision = self.options.precision;
        let ans = self.session.ans().cloned();
        let prefix = self.session.prefix().cloned();
        let (Ok(request), Some(life)) = (request, self.lifecycle.as_ref()) else {
            self.action_error = Some(ActionError::Unavailable);
            cx.notify();
            return;
        };
        let discovery = life.desktop.discovery.clone();
        let precise = self.precise;
        let token = Arc::new(AtomicBool::new(true));
        let weak = Arc::downgrade(&token);
        self.pending = Some(token);
        self.action_error = None;
        self.selected = Some(index);
        self.selection = Selection::App;
        cx.notify();
        cx.spawn_in(window, async move |panel, cx| {
            let worker = weak.clone();
            let (result, app_query) = cx
                .background_executor()
                .spawn(async move {
                    let result = request.dispatch(|id, op| {
                        discovery.dispatch(id, op, precise, |stage| {
                            // A blur blocks submission. Only an outstanding token
                            // permits post-launch work for the active destination.
                            worker.upgrade().is_some_and(|t| {
                                stage == zackig_platform::DispatchStage::FollowUp
                                    || t.load(Ordering::Acquire)
                            })
                        })
                    });
                    let app_query = result.as_ref().ok().and_then(|_| {
                        query.app_query(&zackig_calc::EvalContext {
                            currency_enabled,
                            rates,
                            ans,
                            prefix,
                            precision,
                            ..Default::default()
                        })
                    });
                    (result, app_query)
                })
                .await;
            let _ = panel.update_in(cx, |panel, window, cx| {
                // Editing, cancellation or another activation retires the token.
                if weak.upgrade().is_none() {
                    return;
                }
                panel.pending = None;
                let outcome =
                    panel
                        .index
                        .finish_launch(app_query.as_deref(), result, unix_seconds());
                match outcome {
                    Ok(()) => {
                        let event = if op == zackig_core::AppAction::Reveal {
                            zackig_core::Event::Revealed(activation)
                        } else {
                            zackig_core::Event::Launched(activation)
                        };
                        panel.dispatch(event, window, cx);
                    }
                    Err(error) => panel.action_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_action(&mut self, blur: bool) {
        if blur {
            // A destination can activate before the launch callback. Prevent
            // queued work but allow an already issued launch to report success.
            if let Some(token) = &self.pending {
                token.store(false, Ordering::Release);
            }
        } else {
            self.pending = None;
        }
    }

    pub(crate) fn open_licenses(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_action(false);
        self.licenses.get_or_insert_with(|| Licenses::new(cx));
        if self.session.active().is_none() {
            self.manual_open(window, cx);
            return;
        }
        self.focus_panel(window, cx);
        #[cfg(windows)]
        self.resize_results();
        cx.notify();
    }

    pub(crate) fn close_licenses(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.licenses = None;
        self.focus_panel(window, cx);
        #[cfg(windows)]
        self.resize_results();
        cx.notify();
    }

    fn focus_panel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(licenses) = &self.licenses {
            licenses.focus.focus(window, cx);
        } else {
            self.input.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    pub(crate) fn layout_rows(&self) -> usize {
        if self.licenses.is_some() {
            // Give the license text the same space as a full list of results.
            usize::MAX
        } else {
            self.router.rows().len()
        }
    }

    fn monitoring_warning(&self) -> Option<String> {
        if self.config_error().is_some() || self.action_error.is_some() {
            return None;
        }
        if self
            .lifecycle
            .as_ref()
            .is_some_and(|life| life.watch_failed)
        {
            return Some("Config monitoring interrupted. Restart after editing.".into());
        }
        let count = self.index.unavailable_roots;
        (count > 0).then(|| format!("Unavailable app folders: {count}. Check additional_paths."))
    }

    pub fn query(&self) -> String {
        self.session.query().to_owned()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = div().size_full();
        #[cfg(target_os = "macos")]
        let (surface, style, radius) = {
            let reveal = self.reveal_surface(window);
            let style =
                PanelStyle::glass(cx.theme().is_dark(), reveal.is_some_and(|(_, glass)| glass));
            let surface = surface.when_some(reveal, |view, (height, _)| view.h(height));
            (surface, style, crate::panel_style::GLASS_RADIUS)
        };
        #[cfg(windows)]
        let (style, radius) = (PanelStyle::classic(cx.theme().is_dark()), 15.);
        let surface = surface
            .key_context("Zackig")
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(radius))
            .border_1()
            .border_color(style.border)
            .bg(style.fill)
            .text_color(style.text);
        if let Some(licenses) = &self.licenses {
            return surface
                .child(licenses.render(&style, cx))
                .into_any_element();
        }

        self.load_icons(self.scroll.top_item(), cx);
        let hint = modifiers(&window.modifiers());
        let rendered = self.router.current();
        let rendered_generation = self.row_generation;
        surface
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_key_down(cx.listener(
                move |panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if panel.session.active().is_none() || panel.input.read(cx).is_composing() {
                        return;
                    }
                    let mods = &event.keystroke.modifiers;
                    match event.keystroke.key.as_str() {
                        "tab"
                            if !event.is_held
                                && !event.prefer_character_input
                                && !mods.modified() =>
                        {
                            if let (Some(id), Some(index)) = (rendered, panel.selected) {
                                panel.continue_result(id, index, window, cx);
                            }
                        }
                        "enter" if !event.is_held && !event.prefer_character_input => {
                            if let (Some(id), Some(index), Some(mods)) =
                                (rendered, panel.selected, modifiers(mods))
                            {
                                panel.perform(id, index, mods, window, cx);
                            }
                        }
                        key if !event.is_held
                            && !event.prefer_character_input
                            && modifiers(mods).is_some_and(|m| m.primary && !m.shift)
                            && key.len() == 1
                            && key.as_bytes()[0].is_ascii_digit() =>
                        {
                            if let Some(id) = rendered
                                && let Some(index) = panel.direct(
                                    (key.as_bytes()[0] - b'0') as usize,
                                    rendered_generation,
                                )
                            {
                                panel.perform(id, index, Modifiers::default(), window, cx);
                            }
                        }
                        "up" | "down" if !mods.modified() => {
                            let direction = if event.keystroke.key == "up" {
                                Direction::Up
                            } else {
                                Direction::Down
                            };
                            if panel.session.navigate(direction) {
                                panel.sync_query(window, cx);
                            } else if !panel.router.rows().is_empty() {
                                panel.pending = None;
                                panel.action_error = None;
                                let next = match (panel.selected, direction) {
                                    (None, _) => 0,
                                    (Some(i), Direction::Up) => i.saturating_sub(1),
                                    (Some(i), Direction::Down) => {
                                        (i + 1).min(panel.router.rows().len() - 1)
                                    }
                                };
                                panel.selected = Some(next);
                                panel.selection = if panel.router.rows()[next].app().is_some() {
                                    Selection::App
                                } else {
                                    Selection::Preview
                                };
                                panel.scroll.scroll_to_item(next);
                                cx.notify();
                            } else {
                                return;
                            }
                        }
                        "escape" => panel.dispatch(zackig_core::Event::Escape, window, cx),
                        "," if (cfg!(target_os = "macos") && mods.platform)
                            || (cfg!(windows) && mods.control) =>
                        {
                            panel.open_config(cx)
                        }
                        "l" if mods.shift && modifiers(mods).is_some_and(|m| m.primary) => {
                            panel.open_licenses(window, cx)
                        }
                        "q" if (cfg!(target_os = "macos") && mods.platform)
                            || (cfg!(windows) && mods.control) =>
                        {
                            cx.quit()
                        }
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                },
            ))
            .child(
                div()
                    .h(px(FIELD_HEIGHT as f32 - 2.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .pl(px(if cfg!(target_os = "macos") { 21. } else { 17. }))
                    .pr(px(17.))
                    .when_some(self.config_error(), |view, error| {
                        let shortcut = if cfg!(windows) { "Ctrl+," } else { "Cmd+," };
                        view.child(div().text_sm().child(format!(
                            "{}:{} {}  Open Config ({shortcut})",
                            error.line, error.column, error.message
                        )))
                    })
                    .when_some(
                        self.action_error.filter(|_| self.config_error().is_none()),
                        |view, error| view.child(div().text_sm().child(error.message())),
                    )
                    .when_some(self.monitoring_warning(), |view, warning| {
                        view.child(div().text_sm().child(warning))
                    })
                    .child({
                        let query = div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                Icon::default()
                                    .path("icons/search.svg")
                                    .size(px(22.))
                                    .text_color(style.text.opacity(0.65)),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.input)
                                        .appearance(false)
                                        .px_0()
                                        .py_0()
                                        .text_size(px(24.))
                                        .text_color(style.text),
                                ),
                            )
                            .child(
                                Button::new("open-licenses")
                                    .small()
                                    .ghost()
                                    .label("Licenses")
                                    .tab_stop(false)
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.open_licenses(window, cx)
                                    })),
                            );
                        #[cfg(target_os = "macos")]
                        let query = query.child(style.keycap("esc"));
                        query
                    }),
            )
            .when(!self.router.rows().is_empty(), |view| {
                view.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .border_t_1()
                        .border_color(style.divider)
                        .p(px(RESULT_PADDING as f32))
                        .child(
                            div()
                                .id("results")
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(self.router.rows().iter().enumerate().map(|(i, row)| {
                                    crate::result_row::render(
                                        row,
                                        self.formats.as_ref(),
                                        hint,
                                        Some(i) == self.selected,
                                        row.app().and_then(|app| self.index.icon(&app.id)),
                                        &style,
                                    )
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "../tests/fixtures/mod.rs"]
mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_kit::base::Root;
    use std::time::Duration;
    use zackig_core::Event;

    #[gpui::test]
    fn closing_licenses_returns_keyboard_focus_to_the_existing_query(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("1 + 2");
        cx.simulate_keystrokes(if cfg!(windows) {
            "ctrl-shift-l"
        } else {
            "cmd-shift-l"
        });
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| assert!(panel.licenses.is_some()));

        cx.simulate_keystrokes("escape");
        cx.simulate_input(" + 3");
        panel.read_with(cx, |panel, _| {
            assert!(panel.licenses.is_none());
            assert_eq!(panel.query(), "1 + 2 + 3");
        });
    }

    #[gpui::test]
    fn offline_rates_reload_in_editor(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let temp = tempfile::tempdir().unwrap();
        let cache = crate::AppCache::new(temp.path().to_owned());
        let rows: Vec<(&str, &str, &str)> =
            serde_json::from_str(include_str!("../tests/fixtures/rates.json")).unwrap();
        cache
            .rates()
            .save(&zackig_calc::RateTable::new("EUR", &rows).unwrap(), 123)
            .unwrap();
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.index.cache = Some(cache);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("100 USD in GBP");
        cx.run_until_parked();
        let mut config = Config {
            currency_enabled: true,
            output_locale: "en-US".into(),
            ..Default::default()
        };
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                assert!(panel.formats.is_none());
                panel.configure_panel(&config, None, window, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                let formats = panel.formats.as_ref().unwrap();
                assert_eq!(formats.display, "64 GBP");
                assert!(formats.rate_hint.as_ref().unwrap().contains("2026-03-10"));
                let id = panel.router.current().unwrap();
                config.currency_enabled = false;
                panel.configure_panel(&config, None, window, cx);
                assert!(panel.formats.is_none());
                assert!(panel.router.row(id, 0).is_none());
            })
        });
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| assert!(panel.formats.is_none()));
    }

    #[gpui::test]
    fn empty_dismissal_forgets_undo(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("private");
        panel.read_with(cx, |p, _| assert_eq!(p.query(), "private"));
        cx.simulate_keystrokes(if cfg!(windows) {
            "ctrl-a backspace"
        } else {
            "cmd-a backspace"
        });
        cx.update(|window, cx| {
            panel.update(cx, |p, cx| {
                assert!(p.query().is_empty());
                for effect in p.session.apply(Event::Escape, Duration::ZERO) {
                    if effect == zackig_core::Effect::SyncQuery {
                        p.sync_query(window, cx);
                    }
                }
                p.session.apply(Event::Open(None), Duration::from_secs(31));
            })
        });
        cx.simulate_keystrokes(if cfg!(windows) { "ctrl-z" } else { "cmd-z" });
        panel.read_with(cx, |p, cx| assert!(p.input.read(cx).value().is_empty()));
    }

    #[gpui::test]
    fn rounded_prefix_editor(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("0,3333333333".into()));
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.configure_panel(
                    &Config {
                        output_locale: "de-DE".into(),
                        ..Default::default()
                    },
                    None,
                    window,
                    cx,
                );
                panel.set_copy_handler(|_| Err(zackig_platform::ClipboardError));
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("1/3");
        cx.run_until_parked();
        panel.read_with(cx, |p, _| assert!(p.formats.is_some()));
        let stale = panel.read_with(cx, |p, _| p.router.current().unwrap());
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        panel.read_with(cx, |p, cx| {
            assert_eq!(p.query(), "0,3333333333");
            assert_eq!(p.input.read(cx).cursor(), p.query().len());
        });
        cx.simulate_input("*3");
        cx.run_until_parked();
        panel.read_with(cx, |p, _| {
            assert_eq!(p.formats.as_ref().unwrap().display, "1")
        });
        cx.update(|window, cx| {
            panel.update(cx, |p, cx| {
                p.perform(stale, 0, Modifiers::default(), window, cx);
                assert!(p.action_error.is_none());
            })
        });
        cx.simulate_keystrokes("enter");
        panel.read_with(cx, |p, _| {
            assert_eq!(p.action_error, Some(ActionError::Clipboard));
            assert_eq!(p.query(), "0,3333333333*3");
            assert_eq!(p.session.ans(), Some(&p.session.prefix().unwrap().value));
        });
        cx.simulate_keystrokes("backspace backspace");
        cx.simulate_keystrokes(if cfg!(windows) {
            "ctrl-a ctrl-v"
        } else {
            "cmd-a cmd-v"
        });
        cx.run_until_parked();
        panel.read_with(cx, |p, _| {
            assert_eq!(p.query(), "0,3333333333");
            assert!(p.session.prefix().is_none());
        });
        cx.simulate_input("*3");
        cx.run_until_parked();
        panel.read_with(cx, |p, _| {
            assert_eq!(p.formats.as_ref().unwrap().display, "0,9999999999")
        });
    }

    #[gpui::test]
    fn copy_modes_editor_reloads_and_rejects_stale_answers(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let mut config = Config {
            output_locale: "de-DE".into(),
            clipboard_locale: "en-US".into(),
            ..Default::default()
        };
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.configure_panel(&config, None, window, cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("12 inch in mm");
        cx.run_until_parked();
        let stale = panel.read_with(cx, |panel, _| {
            let formats = panel.formats.as_ref().unwrap();
            assert_eq!(formats.display, "304,8 mm");
            assert_eq!(formats.plain, "304.8");
            panel.router.current().unwrap()
        });
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                config.clipboard_locale = "de-DE".into();
                panel.configure_panel(&config, None, window, cx);
                assert!(panel.formats.is_none());
                assert!(panel.router.row(stale, 0).is_none());
            })
        });
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| {
            let formats = panel.formats.as_ref().unwrap();
            assert_eq!(formats.formatted, "304,8 mm");
            assert_eq!(formats.plain, "304,8");
        });
        cx.simulate_input("+");
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| assert!(panel.formats.is_none()));
    }

    #[gpui::test]
    fn classic_results_follow_input_and_selection(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.update(|window, cx| {
            assert_eq!(cx.theme().mode, ThemeMode::from(window.appearance()));
            for mode in [Some(ThemeMode::Dark), Some(ThemeMode::Light), None] {
                panel.update(cx, |panel, cx| {
                    panel.configure_panel(
                        &Config {
                            display: Display::Cursor,
                            ..Config::default()
                        },
                        mode,
                        window,
                        cx,
                    )
                });
                assert_eq!(
                    cx.theme().mode,
                    mode.unwrap_or_else(|| window.appearance().into())
                );
            }
        });
        panel.read_with(cx, |panel, _| assert!(panel.router.rows().is_empty()));
        cx.simulate_input("v");
        for _ in 0..9 {
            cx.simulate_keystrokes("down");
        }
        panel.read_with(cx, |panel, _| {
            assert!(panel.router.rows().len() > 9);
            assert_eq!(panel.selected, Some(9));
            assert_eq!(panel.query(), "v");
        });
        cx.simulate_input("i");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.router.rows().len(), 10);
            assert_eq!(panel.selected, Some(0));
        });
        cx.simulate_input("m");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.router.rows()[0].app().unwrap().name, "Vim");
            assert_eq!(
                panel.router.rows()[1].app().unwrap().name,
                "Virtual Machines"
            );
        });
        cx.simulate_keystrokes("backspace backspace s");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.router.rows()[0].app().unwrap().name, "Visual Studio");
            assert_eq!(
                panel.router.rows()[1].app().unwrap().name,
                "Visual Studio Code"
            );
        });
        cx.simulate_input("c");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(0));
            assert_eq!(panel.router.rows().len(), 2);
            assert_eq!(
                panel.router.rows()[1].app().unwrap().name,
                "Version Control"
            );
            assert_eq!(
                panel.router.rows()[0].app().unwrap().name,
                "Visual Studio Code"
            );
        });
    }

    #[gpui::test]
    fn stale_target_does_not_redirect_enter_to_a_neighbor(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("v");
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                let mut config = Config {
                    precision: 12,
                    ..Default::default()
                };
                config
                    .exclude
                    .push(panel.router.rows()[0].app().unwrap().name.clone());
                panel.configure_panel(&config, None, window, cx);
                assert!(!panel.router.rows().is_empty());
                assert_eq!(panel.selected, None);
            });
        });
        cx.simulate_keystrokes("enter");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, None);
            assert_eq!(panel.query(), "v");
            assert_eq!(panel.action_error, Some(ActionError::Unavailable));
        });
        cx.simulate_keystrokes("down");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(0));
            assert_eq!(panel.action_error, None);
        });
    }

    #[gpui::test]
    fn history_updates_the_editor_until_a_real_edit(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                for query in ["first", "second"] {
                    panel.session.apply(Event::Open(None), Duration::ZERO);
                    panel.session.edit(query.into());
                    panel
                        .session
                        .apply(Event::Completed { restore: false }, Duration::ZERO);
                }
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        for (key, expected) in [
            ("up", "second"),
            ("up", "first"),
            ("down", "second"),
            ("down", ""),
            ("up", "second"),
        ] {
            cx.simulate_keystrokes(key);
            panel.read_with(cx, |panel, cx| {
                assert_eq!(panel.input.read(cx).value().as_str(), expected)
            });
        }
        cx.simulate_input("!");
        cx.simulate_keystrokes("up");
        panel.read_with(cx, |panel, cx| {
            assert_eq!(panel.input.read(cx).value().as_str(), "second!")
        });
    }
    #[gpui::test]
    fn late_answer_during_typing_keeps_explicit_selection(cx: &mut TestAppContext) {
        use zackig_core::{AppEntry, AppId};
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (release, gate) = async_channel::bounded(1);
        let (started, inputs) = async_channel::bounded(4);
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.worker = Worker::start(cx, move |input, context| {
                    let gate = gate.clone();
                    started
                        .try_send((input.clone(), context.cancelled.clone()))
                        .unwrap();
                    async move {
                        if input == "2" {
                            gate.recv().await.unwrap();
                        }
                        zackig_calc::evaluate(&input, &context)
                    }
                });
                panel.set_catalog(
                    Catalog::new(["2+2 Editor", "2+2 Helper"].map(|name| AppEntry {
                        id: AppId(name.into()),
                        name: name.into(),
                        can_reveal: true,
                    })),
                    cx,
                );
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("2");
        cx.run_until_parked();
        let (first, cancelled) = inputs.try_recv().unwrap();
        assert_eq!(first, "2");
        cx.simulate_input("+");
        cx.simulate_input("2");
        cx.simulate_keystrokes("down");
        assert!(cancelled.load(Ordering::Relaxed));
        panel.read_with(cx, |panel, cx| {
            assert_eq!(panel.input.read(cx).value().as_str(), "2+2");
            assert_eq!(panel.selected, Some(1));
            assert_eq!(panel.router.rows().len(), 2);
        });
        release.try_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(inputs.try_recv().unwrap().0, "2+2");
        assert!(inputs.is_empty());
        panel.read_with(cx, |panel, _| {
            assert!(matches!(panel.router.rows()[0], Row::Calculation(_)));
            assert_eq!(panel.selected, Some(2));
            assert_eq!(panel.router.rows()[2].app().unwrap().name, "2+2 Helper");
        });
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(0));
            assert!(panel.router.rows().iter().all(|row| row.app().is_some()));
        });
    }

    #[gpui::test]
    fn late_answer_after_failed_hide_and_identical_edit(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("4");
        let first = panel.read_with(cx, |panel, _| panel.router.current().unwrap());
        cx.update(|_, cx| {
            panel.update(cx, |panel, cx| {
                panel.session.apply(Event::Escape, Duration::ZERO);
                panel.dismiss_results();
                panel
                    .session
                    .apply(Event::Failed(zackig_core::Failure::Hide), Duration::ZERO);
                panel.refresh_results();
                panel.publish(
                    first,
                    zackig_calc::evaluate("42", &Default::default()),
                    None,
                    cx,
                );
                assert!(panel.router.rows().is_empty());
            })
        });
        let second = panel.read_with(cx, |panel, _| panel.router.current().unwrap());
        assert_ne!(first, second);
        cx.simulate_keystrokes(if cfg!(windows) { "ctrl-a" } else { "cmd-a" });
        cx.simulate_input("4");
        panel.read_with(cx, |panel, _| {
            assert_ne!(panel.router.current(), Some(second));
            assert_eq!(panel.query(), "4");
        });
    }

    #[gpui::test]
    fn late_answer_stale_shortcut_cannot_dispatch_new_app(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("4");
        let old = panel.read_with(cx, |panel, _| panel.router.current().unwrap());
        cx.simulate_keystrokes("backspace");
        cx.simulate_input("vim");
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                panel.perform(old, 0, Modifiers::default(), window, cx);
                assert_eq!(panel.action_error, None);
                // Without a native desktop, a current app dispatch reaches the
                // unavailable path. The stale shortcut must never reach it.
                panel.perform(
                    panel.router.current().unwrap(),
                    0,
                    Modifiers::default(),
                    window,
                    cx,
                );
                assert_eq!(panel.action_error, Some(ActionError::Unavailable));
            })
        });
    }

    #[gpui::test]
    fn late_answer_digit_ignores_same_length_catalog_swap(cx: &mut TestAppContext) {
        use zackig_core::{AppEntry, AppId};
        fn catalog(last: &str) -> Catalog {
            Catalog::new(["Vim", last].map(|name| AppEntry {
                name: name.into(),
                id: AppId(name.into()),
                can_reveal: true,
            }))
        }
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(catalog("Vim A"), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("vim");
        let digit = if cfg!(windows) { "ctrl-2" } else { "cmd-2" };
        cx.update(|_, cx| {
            panel.update(cx, |panel, cx| {
                let rendered = panel.row_generation;
                assert_eq!(panel.direct(2, rendered), Some(1));
                assert_eq!(panel.router.rows()[1].app().unwrap().name, "Vim A");
                panel.set_catalog(catalog("Vim B"), cx);
                assert_eq!(panel.router.rows()[1].app().unwrap().name, "Vim B");
                assert_eq!(panel.action_error, None);
                assert_eq!(panel.direct(2, rendered), None);
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(digit);
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.action_error, Some(ActionError::Unavailable))
        });
    }

    #[gpui::test]
    fn late_answer_precision_preserves_selected_preview(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut config = Config::default();
        config.aliases.insert("4".into(), "Vim".into());
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.configure_panel(&config, None, window, cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("4");
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                assert_eq!(panel.selected, Some(1));
                config.precision = 12;
                panel.configure_panel(&config, None, window, cx);
                assert_eq!(panel.selected, None);
                assert_eq!(panel.router.rows().len(), 1);
                panel.perform(
                    panel.router.current().unwrap(),
                    0,
                    Modifiers::default(),
                    window,
                    cx,
                );
                assert_eq!(panel.action_error, None);
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(1));
            assert!(matches!(panel.router.rows()[1], Row::Calculation(_)));
            assert_eq!(panel.action_error, None);
        });
    }
}
