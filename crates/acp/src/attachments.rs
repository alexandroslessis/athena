//! Images an editor attaches, in Hermes's shapes: `image.attach_bytes` saves one, and
//! `prompt.submit`'s `attachments` name the saved ones. Saving and reading the files is
//! `hermes_core::attachments`.
//!
//! Hermes: `hermes_cli/web_routers/files.py`, `tui_gateway/prompt_attachments.py`.

use std::path::Path;

use hermes_core::attachments::{self as core, AttachError, SavedImage};
use serde_json::{Value, json};

type Answer = (u16, Value);

/// A refusal as the route's status and `{"detail"}`.
fn refused(error: AttachError) -> Answer {
    let status = match &error {
        AttachError::Invalid(_) => 400,
        AttachError::TooLarge(_) => 413,
        AttachError::NotFound(_) => 404,
        AttachError::Failed(_) => 500,
    };
    (status, json!({"detail": error.message()}))
}

fn saved(image: SavedImage) -> Answer {
    (
        200,
        json!({"ok": true, "path": image.path.display().to_string(), "name": image.name,
               "bytes": image.bytes, "mime_type": image.mime}),
    )
}

/// `image.attach_bytes` `{content_base64, filename}`: the image saved under `images`.
pub fn image_from_base64(data_dir: &Path, params: &Value) -> Answer {
    core::image_from_base64(
        data_dir,
        params["content_base64"].as_str().unwrap_or_default(),
        params["filename"].as_str().unwrap_or_default(),
    )
    .map_or_else(refused, saved)
}

/// `prompt.submit`'s `attachments` (`[{path, mime}]`): the paths.
pub fn image_paths(attachments: &Value) -> Vec<String> {
    attachments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["path"].as_str())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A 1×1 PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn an_image_from_the_editor_is_saved_and_a_prompt_names_it() {
        let dir = hermes_testdir::tempdir().unwrap();
        let (status, body) = image_from_base64(
            dir.path(),
            &json!({"content_base64": PNG, "filename": "shot.png"}),
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["mime_type"], "image/png");
        assert!(body["bytes"].as_u64().unwrap() > 0);
        let path = body["path"].as_str().unwrap();
        assert!(std::path::Path::new(path).is_file());
        assert_eq!(
            image_paths(&json!([{"path": path, "mime": "image/png"}, {"mime": "x"}])),
            [path]
        );
        let (status, refused) = image_from_base64(
            dir.path(),
            &json!({"content_base64": "aGk=", "filename": "a.txt"}),
        );
        assert_eq!(status, 400, "{refused}");
        assert_eq!(
            refused["detail"],
            "Attach a PNG, JPEG, GIF, WebP, BMP or TIFF image."
        );
        let (status, refused) = image_from_base64(
            dir.path(),
            &json!({"content_base64": "not base64!", "filename": "a.png"}),
        );
        assert_eq!(status, 400, "{refused}");
    }
}
