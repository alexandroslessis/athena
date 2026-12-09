//! Images an editor sends with a prompt (`athena_core::attachments` holds the logic,
//! `crate::attachments` the shapes): `image.attach_bytes` holds an image for the session's next
//! prompt.

use std::sync::Arc;

use serde_json::json;

use super::Gateway;
use super::rpc::{ImageAttach, Reply, RpcError};

impl Gateway {
    /// Saves the image and holds it for the next prompt.
    pub(super) async fn image_attach_bytes(self: &Arc<Self>, p: ImageAttach) -> Reply {
        let id = p.session.id()?;
        // Decodes and saves the picture: off the async workers.
        let (dir, raw) = (self.data_dir.clone(), p.raw.clone());
        let (status, saved) = self
            .blocking(move |_| crate::attachments::image_from_base64(&dir, &raw))
            .await?;
        if status != 200 {
            let detail = saved["detail"]
                .as_str()
                .unwrap_or("The image wasn't saved.");
            return Err(RpcError::invalid(detail));
        }
        let path = saved["path"].as_str().unwrap_or_default().to_string();
        self.hold_image(&id, path)
    }

    /// Held by the session's actor (`PageState::images`) until the next prompt.
    fn hold_image(&self, id: &str, path: String) -> Reply {
        let count = self.core.hold_image(id, &path).map_err(RpcError::server)?;
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Ok(
            json!({"attached": true, "path": path, "name": name, "count": count,
                  "text": format!("[User attached image: {name}]")}),
        )
    }
}
