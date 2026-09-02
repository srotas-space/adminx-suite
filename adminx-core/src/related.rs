//! Ordered has-many curation.
//!
//! Some lists are *curated*: the rows a merchandiser picks into a collection,
//! and the order they picked them in, is itself the content. A plain CRUD table
//! cannot express that — the join row's key is a pair of columns, so it has no
//! id to edit by, and "third from the top" is not a value anyone can type.
//!
//! A resource declares a [`RelatedList`] and gains a page that shows the
//! members in order with add, remove and move controls.
//!
//! ```ignore
//! fn related_lists(&self) -> Vec<RelatedList> {
//!     vec![RelatedList::new("products", "collection_products",
//!                           "collection_id", "product_id")
//!         .members("products", "id", "name")
//!         .label("Products in this collection")]
//! }
//! ```
//!
//! The join table needs an integer position column (`position` by default).
//! adminx renumbers it densely from 0 on every change, so gaps and duplicate
//! positions — from hand-editing, or an import — heal on the next move.

use serde::Serialize;

use crate::stats::eq;
use crate::storage::{storage, QueryOptions, StorageError};

/// How many candidates the "add" picker offers.
///
/// The picker is a `<select>`, and a select of ten thousand products helps
/// nobody; past this the page says so rather than silently truncating.
const CANDIDATE_CAP: u64 = 500;

/// The most members one curated list may hold. A curated list is human-sized
/// by definition — this only stops a runaway join table from rendering
/// forever.
const MEMBER_CAP: u64 = 1_000;

/// An ordered many-to-many, curated from the owning record's page.
#[derive(Debug, Clone, Serialize)]
pub struct RelatedList {
    /// Route segment and identifier, e.g. `"products"` →
    /// `/collections/{id}/related/products`.
    pub name: String,
    /// Heading on the page and the link from the record. Defaults to `name`.
    pub label: String,
    /// The join table, e.g. `"collection_products"`.
    pub join_table: String,
    /// Join column pointing back at the owning record.
    pub owner_key: String,
    /// Join column pointing at the member.
    pub member_key: String,
    /// Integer column the members are ordered by.
    pub position_column: String,
    /// Table the members themselves live in.
    pub member_table: String,
    /// The member table's primary key.
    pub member_pk: String,
    /// The column to show a member by — a name, a title, a slug. Falls back to
    /// the id when the column is missing or empty.
    pub member_label_column: String,
}

impl RelatedList {
    pub fn new(
        name: impl Into<String>,
        join_table: impl Into<String>,
        owner_key: impl Into<String>,
        member_key: impl Into<String>,
    ) -> Self {
        let name = name.into();
        Self {
            label: name.clone(),
            name,
            join_table: join_table.into(),
            owner_key: owner_key.into(),
            member_key: member_key.into(),
            position_column: "position".to_string(),
            // Sensible only if the member table shares the join column's stem;
            // `members()` exists because it usually does not.
            member_table: String::new(),
            member_pk: "id".to_string(),
            member_label_column: "name".to_string(),
        }
    }

    /// Where the members live and how to show them.
    pub fn members(
        mut self,
        table: impl Into<String>,
        pk: impl Into<String>,
        label_column: impl Into<String>,
    ) -> Self {
        self.member_table = table.into();
        self.member_pk = pk.into();
        self.member_label_column = label_column.into();
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Override the ordering column when the join table does not call it
    /// `position`.
    pub fn position(mut self, column: impl Into<String>) -> Self {
        self.position_column = column.into();
        self
    }
}

/// One row of the curated list, ready to render.
#[derive(Debug, Clone, Serialize)]
pub struct Member {
    pub id: String,
    /// The member's display column, or its id when that column is empty.
    pub label: String,
    /// 0-based rank, for the "move up"/"move down" affordances.
    pub index: usize,
    pub is_first: bool,
    pub is_last: bool,
}

/// The current members, in curated order.
///
/// Reads each member with its own `get` rather than listing the member table
/// and matching in memory: a curated list is short, and the alternative would
/// quietly lose members that fell outside a page of a large catalogue.
pub async fn members(rel: &RelatedList, owner_id: &str) -> Result<Vec<Member>, StorageError> {
    let ids = member_ids(rel, owner_id).await?;
    let last = ids.len().saturating_sub(1);

    let mut out = Vec::with_capacity(ids.len());
    for (index, id) in ids.into_iter().enumerate() {
        // A join row whose member has since been deleted still lists, showing
        // its raw id — better than hiding a row that is genuinely there.
        let label = storage()
            .get(&rel.member_table, &rel.member_pk, &id)
            .await
            .ok()
            .flatten()
            .and_then(|row| {
                row.get(&rel.member_label_column)
                    .and_then(scalar_to_string)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| id.clone());

        out.push(Member {
            id,
            label,
            index,
            is_first: index == 0,
            is_last: index == last,
        });
    }
    Ok(out)
}

/// Members this list could still take: the member table minus what it already
/// holds. Returns the candidates and whether the catalogue overflowed the cap.
pub async fn candidates(
    rel: &RelatedList,
    owner_id: &str,
) -> Result<(Vec<Member>, bool), StorageError> {
    let taken = member_ids(rel, owner_id).await?;

    let page = storage()
        .list(
            &rel.member_table,
            &QueryOptions {
                page: 1,
                per_page: CANDIDATE_CAP,
                // Alphabetical: the picker is scanned by eye, not by rank.
                sort_by: Some(rel.member_label_column.clone()),
                sort_desc: false,
                filters: Vec::new(),
            },
        )
        .await?;
    let truncated = page.total > CANDIDATE_CAP;

    let mut out = Vec::new();
    for row in page.rows {
        let Some(id) = row.get(&rel.member_pk).and_then(scalar_to_string) else {
            continue;
        };
        if taken.contains(&id) {
            continue;
        }
        let label = row
            .get(&rel.member_label_column)
            .and_then(scalar_to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| id.clone());
        out.push(Member {
            id,
            label,
            index: 0,
            is_first: false,
            is_last: false,
        });
    }
    Ok((out, truncated))
}

/// Append a member. Adding one that is already in the list is a no-op rather
/// than an error — the same click twice should not be a failure.
pub async fn add(rel: &RelatedList, owner_id: &str, member_id: &str) -> Result<(), StorageError> {
    let ids = member_ids(rel, owner_id).await?;
    if ids.iter().any(|id| id == member_id) {
        return Ok(());
    }

    let mut row = serde_json::Map::new();
    row.insert(rel.owner_key.clone(), owner_id.into());
    row.insert(rel.member_key.clone(), member_id.into());
    row.insert(rel.position_column.clone(), ids.len().into());
    storage().create(&rel.join_table, row).await?;
    Ok(())
}

/// Drop a member, then close the gap it left so positions stay dense.
pub async fn remove(
    rel: &RelatedList,
    owner_id: &str,
    member_id: &str,
) -> Result<(), StorageError> {
    storage()
        .delete_where(
            &rel.join_table,
            &[eq(&rel.owner_key, owner_id), eq(&rel.member_key, member_id)],
        )
        .await?;

    let remaining = member_ids(rel, owner_id).await?;
    renumber(rel, owner_id, &remaining).await
}

/// Move a member one place towards the top (`up`) or the bottom (`down`).
///
/// Swaps in the id list and rewrites every position, so a list that arrived
/// with duplicate or sparse positions comes out dense and unambiguous.
pub async fn shift(
    rel: &RelatedList,
    owner_id: &str,
    member_id: &str,
    up: bool,
) -> Result<(), StorageError> {
    let mut ids = member_ids(rel, owner_id).await?;
    let Some(i) = ids.iter().position(|id| id == member_id) else {
        return Ok(());
    };

    // At either end there is nowhere to go. Not an error: the button simply
    // should not have been offered.
    let j = if up {
        if i == 0 {
            return Ok(());
        }
        i - 1
    } else {
        if i + 1 >= ids.len() {
            return Ok(());
        }
        i + 1
    };

    ids.swap(i, j);
    renumber(rel, owner_id, &ids).await
}

/// The member ids for one owner, in curated order.
async fn member_ids(rel: &RelatedList, owner_id: &str) -> Result<Vec<String>, StorageError> {
    let page = storage()
        .list(
            &rel.join_table,
            &QueryOptions {
                page: 1,
                per_page: MEMBER_CAP,
                sort_by: Some(rel.position_column.clone()),
                sort_desc: false,
                filters: vec![eq(&rel.owner_key, owner_id)],
            },
        )
        .await?;

    Ok(page
        .rows
        .iter()
        .filter_map(|row| row.get(&rel.member_key).and_then(scalar_to_string))
        .collect())
}

/// Write `0..n` into the position column, following the given order.
async fn renumber(rel: &RelatedList, owner_id: &str, ids: &[String]) -> Result<(), StorageError> {
    for (position, id) in ids.iter().enumerate() {
        let mut data = serde_json::Map::new();
        data.insert(rel.position_column.clone(), position.into());
        storage()
            .update_where(
                &rel.join_table,
                &[eq(&rel.owner_key, owner_id), eq(&rel.member_key, id)],
                data,
            )
            .await?;
    }
    Ok(())
}

/// Read an id or label out of a JSON row.
///
/// Ids arrive as strings on Postgres and Mongo but as numbers on an integer
/// primary key, and both have to compare against the same text form the URL
/// carries — so numbers stringify rather than being skipped.
fn scalar_to_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
