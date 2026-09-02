//! Dashboard statistics.
//!
//! The dashboard is otherwise a menu: it tells you what exists, never what
//! needs attention. A resource can contribute [`StatCard`]s — a number, what it
//! means, and optionally where to go about it — and they are gathered onto the
//! landing page.
//!
//! Opt-in: [`Resource::stat_cards`](crate::resource::Resource::stat_cards)
//! returns nothing by default, so an existing panel is unchanged until a
//! resource implements it.

use serde::Serialize;

use crate::storage::{storage, FilterClause, FilterOp, QueryOptions};

/// How a figure should read at a glance.
///
/// This is semantic, not decorative: `Attention` means a human has work to do,
/// and the dashboard sorts those first. Do not use it for emphasis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StatTone {
    /// A plain figure — revenue, total orders.
    Neutral,
    /// Something going well worth surfacing.
    Good,
    /// Someone needs to act: pending approvals, stock running out.
    Attention,
}

impl StatTone {
    /// Attention first, so the dashboard leads with work rather than trivia.
    fn rank(self) -> u8 {
        match self {
            StatTone::Attention => 0,
            StatTone::Good => 1,
            StatTone::Neutral => 2,
        }
    }
}

/// One figure on the dashboard.
#[derive(Debug, Clone, Serialize)]
pub struct StatCard {
    /// What the number is. Keep it short — it is a heading, not a sentence.
    pub label: String,
    /// The figure, already formatted. The caller owns presentation: adminx does
    /// not know your currency, locale, or whether 4500 is money or grams.
    pub value: String,
    /// Optional qualifier, e.g. "last 30 days" or "excludes cancelled".
    pub hint: Option<String>,
    pub tone: StatTone,
    /// Where to act on it. Relative to the panel mount, e.g.
    /// `"/orders/list?status=confirmed"`; the dashboard prefixes the mount.
    pub href: Option<String>,
}

impl StatCard {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            hint: None,
            tone: StatTone::Neutral,
            href: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn tone(mut self, tone: StatTone) -> Self {
        self.tone = tone;
        self
    }

    /// Mark as needing action. Equivalent to `.tone(StatTone::Attention)`.
    pub fn attention(self) -> Self {
        self.tone(StatTone::Attention)
    }

    pub fn good(self) -> Self {
        self.tone(StatTone::Good)
    }

    /// Link the card to a place where the work gets done.
    pub fn href(mut self, href: impl Into<String>) -> Self {
        self.href = Some(href.into());
        self
    }
}

/// Count rows in a table, optionally filtered, for use in a [`StatCard`].
///
/// A convenience over `storage().list` with a one-row page — the backend
/// reports `total` separately, so this never loads the rows it counts.
pub async fn count_where(table: &str, filters: Vec<FilterClause>) -> u64 {
    let opts = QueryOptions {
        page: 1,
        per_page: 1,
        sort_by: None,
        sort_desc: false,
        filters,
    };
    match storage().list(table, &opts).await {
        Ok(page) => page.total,
        Err(e) => {
            // A broken stat must never take the dashboard down with it.
            tracing::warn!("adminx stats: counting `{table}` failed: {e:?}");
            0
        }
    }
}

/// Count every row in a table.
pub async fn count(table: &str) -> u64 {
    count_where(table, Vec::new()).await
}

/// Sum a numeric column over the rows matching `filters`, for a total rather
/// than a count.
///
/// The unit is the column's own — for money in paise, divide at the point you
/// format the card, never in the database.
pub async fn sum_where(table: &str, column: &str, filters: Vec<FilterClause>) -> i64 {
    match storage().sum(table, column, &filters).await {
        Ok(total) => total,
        Err(e) => {
            tracing::warn!("adminx stats: summing `{table}.{column}` failed: {e:?}");
            0
        }
    }
}

/// Sum a numeric column across a whole table.
pub async fn sum(table: &str, column: &str) -> i64 {
    sum_where(table, column, Vec::new()).await
}

/// `field = value`, for building the filter lists the helpers above take.
pub fn eq(field: &str, value: impl Into<String>) -> FilterClause {
    clause(field, FilterOp::Eq, value)
}

/// `field >= value`. With an ISO date or timestamp this is the "since" half of
/// a window — "orders in the last 7 days".
pub fn gte(field: &str, value: impl Into<String>) -> FilterClause {
    clause(field, FilterOp::Gte, value)
}

/// `field <= value`.
pub fn lte(field: &str, value: impl Into<String>) -> FilterClause {
    clause(field, FilterOp::Lte, value)
}

/// Case-insensitive substring match.
pub fn contains(field: &str, value: impl Into<String>) -> FilterClause {
    clause(field, FilterOp::Contains, value)
}

fn clause(field: &str, op: FilterOp, value: impl Into<String>) -> FilterClause {
    FilterClause {
        field: field.to_string(),
        op,
        value: value.into(),
    }
}

/// Gather cards from every registered resource the caller may see.
///
/// Resources are asked in registration order; within that, cards needing
/// attention float to the front.
pub async fn collect(ctx: &crate::request::ReqCtx) -> Vec<StatCard> {
    let mut cards = Vec::new();
    for resource in crate::registry::all_resources() {
        // Never surface a figure from a resource this admin cannot open —
        // a count is still a disclosure.
        if !resource.authorize(ctx, crate::authz::Action::List) {
            continue;
        }
        cards.extend(resource.stat_cards().await);
    }
    cards.sort_by_key(|c| c.tone.rank());
    cards
}
