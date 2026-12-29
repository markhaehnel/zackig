use crate::{Activation, Row, Search};
use zackig_calc::{EvalContext, Outcome, evaluate};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueryId {
    pub activation: Activation,
    pub revision: u64,
}

/// Captured at dispatch so a destination taking focus cannot cancel
/// classification of the confirmed launch along with the live preview.
pub struct LaunchQuery {
    input: String,
    app_only: Option<bool>,
}

impl LaunchQuery {
    /// Resolve a still-pending classification on the launch worker.
    pub fn app_query(self, context: &EvalContext) -> Option<String> {
        self.app_only
            .unwrap_or_else(|| matches!(evaluate(&self.input, context), Outcome::NoMatch))
            .then_some(self.input)
    }
}

pub struct Router {
    id: QueryId,
    active: bool,
    input: String,
    rows: Vec<Row>,
    aliases: usize,
    app_only: Option<bool>,
}

impl Router {
    pub fn new(activation: Activation) -> Self {
        Self {
            id: QueryId {
                activation,
                revision: 0,
            },
            active: false,
            input: String::new(),
            rows: Vec::new(),
            aliases: 0,
            app_only: None,
        }
    }

    pub fn begin_session(&mut self, session: &mut crate::Session) -> QueryId {
        let id = self.begin(session.query());
        session.revision = Some(id);
        id
    }

    pub fn begin(&mut self, input: &str) -> QueryId {
        self.dismiss();
        self.id.revision += 1;
        self.active = true;
        self.input.push_str(input);
        self.id
    }

    pub fn dismiss(&mut self) {
        self.active = false;
        self.rows.clear();
        self.input.clear();
        self.aliases = 0;
        self.app_only = None;
    }

    pub fn activation(&self) -> Activation {
        self.id.activation
    }

    pub fn current(&self) -> Option<QueryId> {
        self.active.then_some(self.id)
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn row(&self, id: QueryId, index: usize) -> Option<&Row> {
        if self.current()? != id {
            return None;
        }
        self.rows.get(index)
    }

    pub fn refresh_apps(&mut self, search: &Search, now: i64) {
        if !self.active {
            return;
        }
        let preview = self.rows.drain(..).find(|row| row.app().is_none());
        let (ranked, aliases) = search.rank_with_aliases(&self.input, now);
        self.aliases = aliases;
        self.rows.extend(
            ranked
                .iter()
                .filter_map(|id| search.get(id).cloned().map(Row::App)),
        );
        if let Some(row) = preview {
            self.rows.insert(self.aliases, row);
        }
    }

    pub fn accept(&mut self, id: QueryId, result: Outcome) -> bool {
        if self.current() != Some(id) || self.app_only.is_some() {
            return false;
        }
        self.app_only = Some(matches!(result, Outcome::NoMatch));
        let row = match result {
            Outcome::Value(value) => Row::Calculation(value),
            Outcome::Invalid(error) => Row::Error(error),
            Outcome::NoMatch | Outcome::Incomplete => return true,
        };
        self.rows.insert(self.aliases, row);
        true
    }

    pub fn launch_query(&self, id: QueryId) -> Option<LaunchQuery> {
        (self.current() == Some(id)).then(|| LaunchQuery {
            input: self.input.clone(),
            app_only: self.app_only,
        })
    }

    /// An early app launch must not train on an unclassified expression.
    pub fn can_learn(&self, id: QueryId) -> bool {
        self.current() == Some(id) && self.app_only == Some(true)
    }
}
