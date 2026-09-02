// Integration test: what actually reaches the attachment backend, and how it
// comes back out.
//
// The two properties that matter are security ones. A multipart part's
// `content-type` is chosen by whoever is uploading, so if the panel stored and
// re-served it, an admin could be handed `text/html` from the panel's own
// origin — with their session cookie attached. So: the stored type comes from
// the bytes, and anything that could execute in a browser is served as a
// download rather than inline.

use adminx_core::attach::{set_attachments, Attachment, Attachments, FileField, UploadedFile};
use adminx_core::prelude::*;
use adminx_core::storage::{CreateOutcome, ListPage, QueryOptions, StorageError};
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::sync::Mutex;

/// Records whatever the resource layer decided to store.
static STORED: Mutex<Option<Attachment>> = Mutex::new(None);

struct MemoryAttachments;

#[async_trait]
impl Attachments for MemoryAttachments {
    async fn put(
        &self,
        _owner_type: &str,
        _owner_id: &str,
        field: &str,
        file: UploadedFile,
    ) -> Result<Attachment, StorageError> {
        let a = Attachment {
            field: field.into(),
            filename: file.filename,
            content_type: file.content_type,
            byte_size: file.bytes.len() as u64,
            storage_key: "k".into(),
        };
        *STORED.lock().unwrap() = Some(a.clone());
        Ok(a)
    }
    async fn get(
        &self,
        _owner_type: &str,
        _owner_id: &str,
        _field: &str,
    ) -> Result<Option<Attachment>, StorageError> {
        Ok(STORED.lock().unwrap().clone())
    }
    async fn list(
        &self,
        _owner_type: &str,
        _owner_id: &str,
    ) -> Result<Vec<Attachment>, StorageError> {
        Ok(STORED.lock().unwrap().clone().into_iter().collect())
    }
    async fn read(&self, _storage_key: &str) -> Result<Vec<u8>, StorageError> {
        Ok(b"bytes".to_vec())
    }
    async fn delete(
        &self,
        _owner_type: &str,
        _owner_id: &str,
        _field: &str,
    ) -> Result<(), StorageError> {
        Ok(())
    }
    async fn delete_all(&self, _owner_type: &str, _owner_id: &str) -> Result<(), StorageError> {
        Ok(())
    }
}

struct MockStorage;

#[async_trait]
impl Storage for MockStorage {
    async fn list(&self, _t: &str, _o: &QueryOptions) -> Result<ListPage, StorageError> {
        Ok(ListPage {
            rows: vec![json!({"id": 1})],
            total: 1,
        })
    }
    async fn get(&self, _t: &str, _pk: &str, _id: &str) -> Result<Option<Value>, StorageError> {
        Ok(Some(json!({"id": 1})))
    }
    async fn create(
        &self,
        _t: &str,
        _d: Map<String, Value>,
    ) -> Result<CreateOutcome, StorageError> {
        Ok(CreateOutcome {
            last_insert_id: Some("1".into()),
        })
    }
    async fn update(
        &self,
        _t: &str,
        _pk: &str,
        _id: &str,
        _d: Map<String, Value>,
    ) -> Result<u64, StorageError> {
        Ok(1)
    }
    async fn delete(
        &self,
        _t: &str,
        _pk: &str,
        _id: &str,
        _soft: bool,
    ) -> Result<u64, StorageError> {
        Ok(1)
    }
    async fn health(&self) -> bool {
        true
    }
}

#[derive(Clone)]
struct DocResource;

#[async_trait]
impl Resource for DocResource {
    fn resource_name(&self) -> &'static str {
        "Docs"
    }
    fn base_path(&self) -> &'static str {
        "docs"
    }
    fn table_name(&self) -> &'static str {
        "docs"
    }
    fn clone_box(&self) -> Box<dyn Resource> {
        Box::new(self.clone())
    }
    fn file_fields(&self) -> Vec<FileField> {
        // Opts into SVG, the one allowed format that can carry script — so the
        // serve side has something real to defend against.
        vec![
            FileField::new("logo", "Logo").images(),
            FileField::new("art", "Artwork").allow(&["image/svg+xml"]),
        ]
    }
}

fn upload(bytes: &[u8], claimed: &str) -> UploadedFile {
    UploadedFile {
        filename: "thing".into(),
        content_type: claimed.into(),
        bytes: bytes.to_vec(),
    }
}

fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&[0; 16]);
    v
}

fn header<'a>(resp: &'a ApiResponse, name: &str) -> Option<&'a str> {
    resp.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn uploads_are_judged_by_their_bytes_and_served_safely() {
    set_storage(Box::new(MockStorage));
    set_attachments(Box::new(MemoryAttachments));
    let res = DocResource;
    let ctx = ReqCtx::new().with_mount("/adminx");

    // 1. HTML dressed as a PNG is refused outright.
    let attack = res
        .attach_file(
            &ctx,
            "1",
            "logo",
            None,
            upload(
                b"<html><script>fetch('//evil')</script></html>",
                "image/png",
            ),
        )
        .await;
    assert_eq!(attack.status, 400, "an unrecognised format must be refused");
    assert!(
        STORED.lock().unwrap().is_none(),
        "nothing should have reached the backend"
    );

    // 2. A real PNG is stored — as `image/png`, not as whatever it claimed.
    let ok = res
        .attach_file(&ctx, "1", "logo", None, upload(&png(), "text/html"))
        .await;
    assert_eq!(
        ok.status, 303,
        "a valid upload redirects back to the record"
    );
    assert_eq!(
        STORED.lock().unwrap().as_ref().unwrap().content_type,
        "image/png",
        "the stored type must come from the bytes, not the request"
    );

    // 3. A PNG previews in the browser.
    let served = res.serve_file(&ctx, "1", "logo").await;
    assert_eq!(served.status, 200);
    assert!(header(&served, "Content-Disposition")
        .unwrap()
        .starts_with("inline"));
    assert_eq!(header(&served, "X-Content-Type-Options"), Some("nosniff"));

    // 4. An SVG the field opted into is stored, but never rendered in the
    //    panel's origin — it is a document that can carry script.
    let svg = res
        .attach_file(
            &ctx,
            "1",
            "art",
            None,
            upload(
                b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"x()\"/>",
                "image/svg+xml",
            ),
        )
        .await;
    assert_eq!(svg.status, 303);
    assert_eq!(
        STORED.lock().unwrap().as_ref().unwrap().content_type,
        "image/svg+xml"
    );
    let served = res.serve_file(&ctx, "1", "art").await;
    assert!(
        header(&served, "Content-Disposition")
            .unwrap()
            .starts_with("attachment"),
        "a scriptable type must download, not render"
    );

    // 5. An SVG offered to the images-only field is still refused.
    let wrong_field = res
        .attach_file(&ctx, "1", "logo", None, upload(b"<svg/>", "image/png"))
        .await;
    assert_eq!(wrong_field.status, 400);
}
