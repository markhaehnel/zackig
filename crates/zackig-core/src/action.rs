use crate::{AppEntry, AppId, Search};
use std::ops::Range;

use zackig_calc::{CalcError, Value};

pub enum Row {
    Calculation(Value),
    Error(CalcError),
    App(AppEntry),
}

impl Row {
    pub fn app(&self) -> Option<&AppEntry> {
        match self {
            Self::App(app) => Some(app),
            _ => None,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Modifiers {
    pub shift: bool,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppAction {
    Open,
    New,
    Reveal,
}

pub type Action = AppAction;

impl AppAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open ↵",
            Self::New => "New ↵",
            Self::Reveal => "Reveal ↵",
        }
    }
}

pub fn action(row: &Row, modifiers: Modifiers) -> Option<Action> {
    let app = row.app()?;
    match (modifiers.primary, modifiers.shift) {
        (true, false) if app.can_reveal => Some(Action::Reveal),
        (true, _) => None,
        (_, true) => Some(Action::New),
        _ => Some(Action::Open),
    }
}

pub fn direct_index(digit: usize, visible: Range<usize>) -> Option<usize> {
    if !(1..=9).contains(&digit) {
        return None;
    }
    let index = visible.start.checked_add(digit - 1)?;
    visible.contains(&index).then_some(index)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub id: AppId,
    pub action: AppAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionError {
    Unavailable,
    Failed,
    Clipboard,
}

impl ActionError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "App unavailable. Check its location or select another app.",
            Self::Clipboard => "Clipboard unavailable. Try copying again.",
            Self::Failed => "Action failed. Check the app and try again.",
        }
    }
}

/// Validate the selected identity before sending it to a worker. Never
/// resolve an alias again or dispatch the row now occupying the same index.
pub struct AppRequest {
    id: AppId,
    action: AppAction,
}

impl AppRequest {
    pub fn new(search: &Search, id: &AppId, action: AppAction) -> Result<Self, ActionError> {
        let entry = search.get(id).ok_or(ActionError::Unavailable)?;
        if action == AppAction::Reveal && !entry.can_reveal {
            return Err(ActionError::Unavailable);
        }
        Ok(Self {
            id: id.clone(),
            action,
        })
    }

    pub fn dispatch(
        self,
        dispatch: impl FnOnce(&AppId, AppAction) -> Result<Receipt, ActionError>,
    ) -> Result<Receipt, ActionError> {
        let receipt = dispatch(&self.id, self.action)?;
        if receipt.id != self.id || receipt.action != self.action {
            return Err(ActionError::Failed);
        }
        Ok(receipt)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyMode {
    Plain,
    Formatted,
}

impl CopyMode {
    pub fn for_row(row: &Row, modifiers: Modifiers) -> Option<Self> {
        if modifiers.primary || !matches!(row, Row::Calculation(_)) {
            return None;
        }
        Some(if modifiers.shift {
            Self::Formatted
        } else {
            Self::Plain
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Copy ↵",
            Self::Formatted => "Copy Formatted ↵",
        }
    }
    pub fn transfer<E>(
        self,
        formats: &zackig_calc::Formats,
        copy: impl FnOnce(&str) -> Result<(), E>,
    ) -> Result<crate::Event, ActionError> {
        let text = match self {
            Self::Plain => &formats.plain,
            Self::Formatted => &formats.formatted,
        };
        copy(text).map_err(|_| ActionError::Clipboard)?;
        Ok(crate::Event::Completed { restore: true })
    }
}
