// adminx-core/src/attach.rs
//
// The file-attachment seam. A resource can declare `file_fields()`; the panel
// then renders an upload widget on the detail page and the web adapters expose
// attach / serve / detach routes. The actual bytes live behind a pluggable
// `Attachments` backend registered once — exactly like `storage`, `authz` and
// `audit`. Core never names object storage, S3, or a filesystem.
//
// Uploads ride a *dedicated* endpoint, not the create/edit form, so the existing
// URL-encoded form pipeline is untouched: a file is attached to a record that
// already exists.

use crate::error::CoreError;
use crate::response::ApiResponse;
use crate::storage::StorageError;
use async_trait::async_trait;
use once_cell::sync::OnceCell;

/// A file field a resource exposes on its detail page. Declared from
/// [`Resource::file_fields`](crate::resource::Resource::file_fields).
#[derive(Debug, Clone)]
pub struct FileField {
    /// Stable key for the field, used in the attach/serve URLs (e.g. `avatar`).
    pub name: String,
    /// Human label shown above the widget.
    pub label: String,
    /// Restrict what the file picker offers (the `accept` attribute), e.g.
    /// `"image/*"`. Empty means anything.
    ///
    /// A browser hint only — [`FileField::allowed`] is what is enforced.
    pub accept: String,
    /// Media types this field will actually store, checked against the file's
    /// own magic bytes rather than anything the client claimed.
    ///
    /// Defaults to [`DEFAULT_ALLOWED`].
    pub allowed: Vec<String>,
    /// Largest file this field accepts, in bytes. Defaults to
    /// [`DEFAULT_MAX_BYTES`].
    pub max_bytes: u64,
}

/// What a field accepts unless it says otherwise: the raster image formats an
/// admin panel actually needs, plus PDF for documents.
///
/// **SVG is deliberately absent.** An SVG is a document that can carry script,
/// so serving one back from the panel's own origin is stored XSS. A field that
/// genuinely needs it must ask for it by name, and it is served as a download
/// rather than inline.
pub const DEFAULT_ALLOWED: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "application/pdf",
];

/// 10 MB. Whole uploads are held in memory, so this is a memory bound as much
/// as a policy one.
pub const DEFAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Media types safe to render in the browser rather than hand over as a
/// download. Anything else is served `attachment`, whatever it claims to be.
///
/// The panel's origin holds an authenticated admin session; a type that can
/// execute in it does not belong on this list.
const INLINE_SAFE: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "application/pdf",
];

impl FileField {
    pub fn new(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            accept: String::new(),
            allowed: DEFAULT_ALLOWED.iter().map(|s| s.to_string()).collect(),
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    /// Images only — enforced, not merely hinted.
    pub fn images(mut self) -> Self {
        self.accept = "image/*".into();
        self.allowed = DEFAULT_ALLOWED
            .iter()
            .filter(|t| t.starts_with("image/"))
            .map(|t| t.to_string())
            .collect();
        self
    }

    pub fn accept(mut self, accept: impl Into<String>) -> Self {
        self.accept = accept.into();
        self
    }

    /// Replace the media types this field will store. Each must be one
    /// [`sniff`] can recognise, or nothing will ever be accepted.
    ///
    /// Also sets the picker hint, so the browser and the server agree.
    pub fn allow(mut self, types: &[&str]) -> Self {
        self.allowed = types.iter().map(|t| t.to_string()).collect();
        self.accept = types.join(",");
        self
    }

    /// Cap the upload size for this field.
    pub fn max_bytes(mut self, max: u64) -> Self {
        self.max_bytes = max;
        self
    }

    /// Check an upload against this field, returning the media type to store.
    ///
    /// The returned type comes from the file's own bytes: `content_type` on a
    /// multipart part is chosen by whoever is uploading, so it is a claim, not
    /// evidence, and storing it lets the uploader pick how the file is served
    /// back later.
    pub fn check(&self, file: &UploadedFile) -> Result<&'static str, CoreError> {
        if file.bytes.is_empty() {
            return Err(CoreError::BadRequest("the uploaded file is empty".into()));
        }
        if file.bytes.len() as u64 > self.max_bytes {
            return Err(CoreError::BadRequest(format!(
                "file is {}, which is over the {} limit for this field",
                human_size(file.bytes.len() as u64),
                human_size(self.max_bytes),
            )));
        }

        let Some(actual) = sniff(&file.bytes) else {
            return Err(CoreError::BadRequest(format!(
                "could not recognise this file's format; this field accepts {}",
                self.allowed.join(", ")
            )));
        };
        if !self.allowed.iter().any(|a| a == actual) {
            // Names what it *is*, not what it claimed — that is the useful half
            // when someone renames a .zip to .png and wonders why.
            return Err(CoreError::BadRequest(format!(
                "this is a {actual} file; this field accepts {}",
                self.allowed.join(", ")
            )));
        }
        Ok(actual)
    }
}

/// Identify a file from its leading bytes, returning a canonical media type.
///
/// Deliberately a short list: every format here is one the panel is prepared
/// to store and serve. An unrecognised file is refused rather than guessed at.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    let starts = |sig: &[u8]| bytes.len() >= sig.len() && &bytes[..sig.len()] == sig;

    if starts(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    // JPEG has several fourth bytes (JFIF, Exif, raw); the first three are the
    // stable part of the SOI + marker prefix.
    if starts(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return Some("image/gif");
    }
    // WebP is a RIFF container: the format tag sits at offset 8, after the
    // 4-byte length that follows "RIFF".
    if starts(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if starts(b"%PDF-") {
        return Some("application/pdf");
    }
    // SVG is text, so it has no magic number — accept only the two openings a
    // real SVG document starts with, after any leading whitespace or BOM.
    let head = bytes.get(..512).unwrap_or(bytes);
    let head = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let trimmed = head
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &head[i..])
        .unwrap_or(head);
    if trimmed.starts_with(b"<svg") || trimmed.starts_with(b"<?xml") {
        return Some("image/svg+xml");
    }
    None
}

/// Whether a stored file may be rendered in the browser or must be handed over
/// as a download. See [`INLINE_SAFE`].
pub fn is_inline_safe(content_type: &str) -> bool {
    // Ignore any `; charset=` parameter — the type is what decides.
    let base = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    INLINE_SAFE.contains(&base.as_str())
}

/// Byte counts for an error message a person has to act on.
fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} bytes")
    }
}

/// A file arriving on an upload request. The adapter builds this from the
/// multipart body; `bytes` is the whole file held in memory (fine for the admin
/// use-case — logos, avatars, small docs — a streaming path can come later).
#[derive(Clone)]
pub struct UploadedFile {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// One stored attachment, as the detail page and the serve route need it.
#[derive(Debug, Clone)]
pub struct Attachment {
    pub field: String,
    pub filename: String,
    pub content_type: String,
    pub byte_size: u64,
    /// Opaque key the backend uses to fetch the bytes.
    pub storage_key: String,
}

/// A pluggable attachment backend: stores the bytes somewhere and records the
/// metadata so it can be listed and served back.
#[async_trait]
pub trait Attachments: Send + Sync {
    /// Store (or replace) the file attached to `owner_type`/`owner_id` under
    /// `field`, returning the stored metadata.
    async fn put(
        &self,
        owner_type: &str,
        owner_id: &str,
        field: &str,
        file: UploadedFile,
    ) -> Result<Attachment, StorageError>;

    /// The attachment stored under a single field, if any.
    async fn get(
        &self,
        owner_type: &str,
        owner_id: &str,
        field: &str,
    ) -> Result<Option<Attachment>, StorageError>;

    /// Every attachment for a record, across all fields.
    async fn list(
        &self,
        owner_type: &str,
        owner_id: &str,
    ) -> Result<Vec<Attachment>, StorageError>;

    /// Fetch the raw bytes for a stored attachment.
    async fn read(&self, storage_key: &str) -> Result<Vec<u8>, StorageError>;

    /// Remove one field's attachment (bytes and metadata). A no-op if absent.
    async fn delete(
        &self,
        owner_type: &str,
        owner_id: &str,
        field: &str,
    ) -> Result<(), StorageError>;

    /// Remove *all* attachments for a record. Called when the record itself is
    /// deleted, so blobs don't outlive their owner.
    async fn delete_all(&self, owner_type: &str, owner_id: &str) -> Result<(), StorageError>;
}

static ATTACHMENTS: OnceCell<Box<dyn Attachments>> = OnceCell::new();

/// Register the global attachment backend. Set-once, matching the other seams.
pub fn set_attachments(backend: Box<dyn Attachments>) {
    if ATTACHMENTS.set(backend).is_err() {
        tracing::warn!("adminx attachments backend already initialized; ignoring reset");
    }
}

/// The registered backend, if any.
pub fn attachments() -> Option<&'static dyn Attachments> {
    ATTACHMENTS.get().map(|b| b.as_ref())
}

/// Whether attachment support is on. The detail page checks this before
/// rendering upload widgets, and `crud::delete` before trying to purge.
pub fn is_enabled() -> bool {
    ATTACHMENTS.get().is_some()
}

/// The error returned when a file operation is attempted with no backend
/// registered — a misconfiguration (a resource declared `file_fields()` but the
/// app never called `adminx_storage::init`).
fn not_configured() -> ApiResponse {
    CoreError::Internal(
        "file attachments are not configured; register a backend with \
         adminx_storage::init(..)"
            .into(),
    )
    .into()
}

/// Store an uploaded file, returning a ready `ApiResponse`. The adapter calls
/// this after parsing multipart; auth is the caller's responsibility (the
/// resource checks `Update` before invoking).
pub async fn store(
    owner_type: &str,
    owner_id: &str,
    field: &str,
    file: UploadedFile,
) -> Result<Attachment, ApiResponse> {
    let backend = attachments().ok_or_else(not_configured)?;
    backend
        .put(owner_type, owner_id, field, file)
        .await
        .map_err(|e| CoreError::from(e).into())
}

/// List a record's attachments for display. Returns empty (never errors to the
/// caller) so the detail page renders even when the backend hiccups.
pub async fn list(owner_type: &str, owner_id: &str) -> Vec<Attachment> {
    let Some(backend) = attachments() else {
        return Vec::new();
    };
    match backend.list(owner_type, owner_id).await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("adminx: failed to list attachments: {e}");
            Vec::new()
        }
    }
}

/// Purge every attachment for a record. Best-effort: a failure is logged, not
/// propagated, so a storage hiccup can't block a delete the user asked for.
pub async fn purge(owner_type: &str, owner_id: &str) {
    if let Some(backend) = attachments() {
        if let Err(e) = backend.delete_all(owner_type, owner_id).await {
            tracing::error!("adminx: failed to purge attachments for {owner_type}/{owner_id}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(bytes: Vec<u8>, claimed: &str) -> UploadedFile {
        UploadedFile {
            filename: "upload".into(),
            content_type: claimed.into(),
            bytes,
        }
    }

    fn png() -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend_from_slice(&[0; 32]);
        v
    }

    #[test]
    fn recognises_the_formats_it_stores() {
        assert_eq!(sniff(&png()), Some("image/png"));
        assert_eq!(sniff(b"\xff\xd8\xff\xe0 jfif"), Some("image/jpeg"));
        assert_eq!(sniff(b"GIF89a......"), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"%PDF-1.7\n"), Some("application/pdf"));
        assert_eq!(sniff(b"  <svg xmlns=\"...\">"), Some("image/svg+xml"));
    }

    #[test]
    fn refuses_what_it_cannot_identify() {
        assert_eq!(sniff(b""), None);
        assert_eq!(sniff(b"MZ\x90\x00"), None); // a Windows executable
        assert_eq!(sniff(b"RIFF\x00\x00\x00\x00WAVE"), None); // RIFF, but audio
    }

    #[test]
    fn a_claimed_type_never_overrides_the_bytes() {
        let field = FileField::new("logo", "Logo").images();
        // An HTML page announced as a PNG: the whole point of the check.
        let err = field
            .check(&upload(
                b"<html><script>steal()</script>".to_vec(),
                "image/png",
            ))
            .unwrap_err();
        assert!(format!("{err:?}").contains("recognise"), "{err:?}");

        // And a real PNG passes whatever it was announced as.
        assert_eq!(
            field
                .check(&upload(png(), "application/octet-stream"))
                .unwrap(),
            "image/png"
        );
    }

    #[test]
    fn svg_is_not_accepted_by_default() {
        let field = FileField::new("logo", "Logo");
        assert!(field
            .check(&upload(b"<svg onload=\"x()\"/>".to_vec(), "image/svg+xml"))
            .is_err());

        // Opt in and it stores — but never renders in the panel's origin.
        let opted_in = FileField::new("logo", "Logo").allow(&["image/svg+xml"]);
        assert_eq!(
            opted_in
                .check(&upload(b"<svg/>".to_vec(), "image/svg+xml"))
                .unwrap(),
            "image/svg+xml"
        );
        assert!(!is_inline_safe("image/svg+xml"));
        assert!(is_inline_safe("image/png"));
        assert!(is_inline_safe("IMAGE/PNG; charset=binary"));
    }

    #[test]
    fn enforces_the_size_cap() {
        let field = FileField::new("logo", "Logo").max_bytes(16);
        let mut big = png();
        big.resize(64, 0);
        let err = field.check(&upload(big, "image/png")).unwrap_err();
        assert!(format!("{err:?}").contains("over the"), "{err:?}");
        assert!(field.check(&upload(Vec::new(), "image/png")).is_err());
    }
}
