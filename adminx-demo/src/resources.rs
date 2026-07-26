// adminx-demo/src/resources.rs
//
// A single demo resource — Posts — showing a custom form layout and a custom
// action ("publish") that flips a column and redirects back to the record.

use adminx::prelude::*;
use adminx::core::storage::storage;
use async_trait::async_trait;
use serde_json::{json, Map, Value};

/// Custom action: mark a post published, then return to its detail page.
fn publish(ctx: ReqCtx, id: String, _body: Value) -> ActionFuture {
    Box::pin(async move {
        let mut data = Map::new();
        data.insert("published".to_string(), json!(true));
        if let Err(e) = storage().update("posts", "id", &id, data).await {
            return ApiResponse::error(CoreError::Internal(format!("{e:?}")));
        }
        ApiResponse::redirect(format!("{}/posts/view/{}", ctx.mount, id))
    })
}

#[derive(Clone)]
pub struct PostResource;

#[async_trait]
impl Resource for PostResource {
    fn resource_name(&self) -> &'static str {
        "Posts"
    }
    fn base_path(&self) -> &'static str {
        "posts"
    }
    fn table_name(&self) -> &'static str {
        "posts"
    }
    fn clone_box(&self) -> Box<dyn Resource> {
        Box::new(self.clone())
    }
    fn menu_group(&self) -> Option<&'static str> {
        Some("Content")
    }
    /// A cover image, attached from the post's detail page. Requires the
    /// `adminx-storage` backend (wired up in `main`); without it the widget is
    /// simply hidden.
    fn file_fields(&self) -> Vec<adminx::attach::FileField> {
        vec![adminx::attach::FileField::new("cover", "Cover image").images()]
    }
    /// Full-text search over title + body. With the `adminx-search` backend
    /// registered (see `main`), the list page gains a search box and writes keep
    /// the index in sync automatically.
    fn search_fields(&self) -> Vec<&'static str> {
        vec!["title", "body"]
    }
    fn permit_keys(&self) -> Vec<&'static str> {
        vec!["title", "body", "published"]
    }

    fn form_structure(&self) -> Option<Value> {
        Some(json!({
            "groups": [{
                "title": "Post",
                "fields": [
                    { "name": "title", "field_type": "text", "label": "Title" },
                    { "name": "body", "field_type": "textarea", "label": "Body" },
                    { "name": "published", "field_type": "checkbox", "label": "Published" }
                ]
            }]
        }))
    }

    fn custom_actions(&self) -> Vec<CustomAction> {
        vec![CustomAction::labeled("publish", "Publish", publish)]
    }
}
