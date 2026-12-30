pub const PANEL_WIDTH: f64 = 600.;
pub const FIELD_HEIGHT: f64 = 64.;
pub const ROW_HEIGHT: f64 = 52.;
pub const RESULT_PADDING: f64 = 7.;
const RESULT_CHROME: f64 = RESULT_PADDING * 2. + 1.; // Padding and divider.

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    #[default]
    Primary,
    Focused,
    Cursor,
}

impl Display {
    /// Resolve against a fresh snapshot on every activation.
    pub fn resolve(
        self,
        primary: WorkArea,
        selected: impl FnOnce() -> Option<WorkArea>,
    ) -> WorkArea {
        if self == Self::Primary {
            primary
        } else {
            selected().unwrap_or(primary)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkArea {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

impl WorkArea {
    /// Native coordinates round trip using this monitor's scale, including its origin.
    pub fn from_physical(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Self {
        Self {
            left: x / scale,
            top: y / scale,
            width: width / scale,
            height: height / scale,
            scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub visible_rows: usize,
}

pub fn layout(area: WorkArea, count: usize) -> Rect {
    let width = area.width.min(PANEL_WIDTH);
    let field = area.height.min(FIELD_HEIGHT);
    let capacity = ((area.height - field - RESULT_CHROME) / ROW_HEIGHT)
        .floor()
        .clamp(0., 8.) as usize;
    let list_height = |rows| {
        if rows == 0 {
            0.
        } else {
            RESULT_CHROME + rows as f64 * ROW_HEIGHT
        }
    };
    // Reserve room for a full list before anchoring even an empty field.
    let inset = (area.height / 3.)
        .min(area.height - field - list_height(capacity))
        .max(0.);
    let visible_rows = capacity.min(count);
    Rect {
        left: area.left + (area.width - width) / 2.,
        top: area.top + inset,
        width,
        height: field + list_height(visible_rows),
        visible_rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_anchor() {
        let area = WorkArea::from_physical(-1920., -150., 1920., 1080., 1.5);
        let empty = layout(area, 0);
        let full = layout(area, 12);
        assert_eq!(layout(area, 0).top, layout(area, 12).top);
        assert_eq!((empty.left, empty.top), (-940., 125.));
        assert_eq!((empty.width, empty.height), (PANEL_WIDTH, FIELD_HEIGHT));
        assert_eq!(full.visible_rows, 8);
        assert_eq!(full.height, empty.height + RESULT_CHROME + 8. * ROW_HEIGHT);
        assert_eq!(full, layout(area, usize::MAX));
        for height in 1..650 {
            let small = WorkArea::from_physical(-250., 0., 250., height as f64, 1.);
            let rect = layout(small, 12);
            assert_eq!(rect.width, 250.);
            assert!(rect.top >= 0. && rect.top + rect.height <= height as f64);
            assert_eq!(rect.top, layout(small, 0).top);
        }
        let primary = WorkArea::from_physical(0., 0., 1440., 900., 1.);
        assert_eq!(Display::Focused.resolve(primary, || Some(area)), area);
        assert_eq!(Display::Focused.resolve(primary, || None), primary);
        assert_eq!(Display::Cursor.resolve(primary, || None), primary);
        assert_eq!(Display::Primary.resolve(primary, || panic!()), primary);
    }
}
