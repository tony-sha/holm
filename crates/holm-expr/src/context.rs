use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::value::ExprValue;

/// Deterministic clock explicitly injected into expression evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalClock {
    /// Current UTC epoch time in milliseconds.
    pub now_ms: i64,
    /// Local timezone offset from UTC in seconds (e.g. `+28800` for UTC+8).
    pub tz_offset_secs: i32,
}

impl EvalClock {
    /// Creates a new `EvalClock` from UTC epoch milliseconds and timezone offset seconds.
    pub const fn new(now_ms: i64, tz_offset_secs: i32) -> Self {
        Self {
            now_ms,
            tz_offset_secs,
        }
    }
}

/// Row-level evaluation context: single row fields plus view/action/query scalars and clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowEvalContext {
    pub fields: BTreeMap<String, ExprValue>,
    pub state: BTreeMap<String, ExprValue>,
    pub params: BTreeMap<String, ExprValue>,
    pub args: BTreeMap<String, ExprValue>,
    pub form: BTreeMap<String, ExprValue>,
    pub queries: BTreeMap<String, BTreeMap<String, ExprValue>>,
    pub clock: EvalClock,
}

impl RowEvalContext {
    /// Creates an empty `RowEvalContext` with the given deterministic clock.
    pub fn new(clock: EvalClock) -> Self {
        Self {
            fields: BTreeMap::new(),
            state: BTreeMap::new(),
            params: BTreeMap::new(),
            args: BTreeMap::new(),
            form: BTreeMap::new(),
            queries: BTreeMap::new(),
            clock,
        }
    }

    pub fn with_field(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.fields.insert(key.into(), val.into());
        self
    }

    pub fn with_fields(mut self, fields: BTreeMap<String, ExprValue>) -> Self {
        self.fields = fields;
        self
    }

    pub fn with_state(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.state.insert(key.into(), val.into());
        self
    }

    pub fn with_param(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.params.insert(key.into(), val.into());
        self
    }

    pub fn with_arg(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.args.insert(key.into(), val.into());
        self
    }

    pub fn with_form(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.form.insert(key.into(), val.into());
        self
    }

    pub fn with_query_scalar(
        mut self,
        query_id: impl Into<String>,
        field: impl Into<String>,
        val: impl Into<ExprValue>,
    ) -> Self {
        self.queries
            .entry(query_id.into())
            .or_default()
            .insert(field.into(), val.into());
        self
    }
}

/// Group-level evaluation context: multiple rows plus shared state/params/queries and clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupEvalContext {
    pub rows: Vec<BTreeMap<String, ExprValue>>,
    pub state: BTreeMap<String, ExprValue>,
    pub params: BTreeMap<String, ExprValue>,
    pub args: BTreeMap<String, ExprValue>,
    pub form: BTreeMap<String, ExprValue>,
    pub queries: BTreeMap<String, BTreeMap<String, ExprValue>>,
    pub clock: EvalClock,
}

impl GroupEvalContext {
    /// Creates an empty `GroupEvalContext` with the given deterministic clock.
    pub fn new(clock: EvalClock) -> Self {
        Self {
            rows: Vec::new(),
            state: BTreeMap::new(),
            params: BTreeMap::new(),
            args: BTreeMap::new(),
            form: BTreeMap::new(),
            queries: BTreeMap::new(),
            clock,
        }
    }

    pub fn with_rows(mut self, rows: Vec<BTreeMap<String, ExprValue>>) -> Self {
        self.rows = rows;
        self
    }

    pub fn with_row(mut self, row: BTreeMap<String, ExprValue>) -> Self {
        self.rows.push(row);
        self
    }

    pub fn with_state(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.state.insert(key.into(), val.into());
        self
    }

    pub fn with_param(mut self, key: impl Into<String>, val: impl Into<ExprValue>) -> Self {
        self.params.insert(key.into(), val.into());
        self
    }

    pub fn with_query_scalar(
        mut self,
        query_id: impl Into<String>,
        field: impl Into<String>,
        val: impl Into<ExprValue>,
    ) -> Self {
        self.queries
            .entry(query_id.into())
            .or_default()
            .insert(field.into(), val.into());
        self
    }
}
