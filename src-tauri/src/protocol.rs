use std::path::PathBuf;
use tauri::http::{Request, Response};
use url::Url;

const MAX_PREVIEW_BYTES: u64 = 128 * 1024 * 1024;

/// Build a `thasia://image?path={url_encoded_path}` URL for a given absolute path.
pub fn image_url(absolute_path: &std::path::Path) -> String {
    let encoded = urlencoding::encode(absolute_path.to_string_lossy().as_ref()).into_owned();
    format!("thasia://image?path={encoded}")
}

/// Synchronous handler registered with tauri::Builder::register_uri_scheme_protocol.
/// Reads the file at the decoded path and returns it with the appropriate MIME type.
pub fn handle(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let uri = request.uri().to_string();

    let path_str = match extract_path_param(&uri) {
        Some(p) => p,
        None => return error_response(400, "missing path param"),
    };

    let path = PathBuf::from(&path_str);
    if !path.is_absolute() {
        return error_response(400, "path must be absolute");
    }
    let mime = match mime_for_path(&path) {
        Some(mime) => mime,
        None => return error_response(415, "unsupported image type"),
    };
    let metadata = match std::fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return error_response(404, "file not found"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return error_response(404, "file not found");
        }
        Err(_) => return error_response(500, "metadata error"),
    };
    if metadata.len() > MAX_PREVIEW_BYTES {
        return error_response(413, "image is too large to preview");
    }
    if metadata.len() == 0 {
        return error_response(404, "file not found");
    }

    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => return error_response(500, "read error"),
    };

    response_with_headers(200, bytes, Some(mime))
}

fn extract_path_param(uri: &str) -> Option<String> {
    // Url::parse handles percent-decoding and edge cases (encoded `=`, etc.)
    // that a hand-rolled split('&') parser gets wrong.
    let url = Url::parse(uri).ok()?;
    url.query_pairs()
        .find(|(k, _)| k == "path")
        .map(|(_, v)| v.into_owned())
}

fn mime_for_path(path: &std::path::Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("png") => Some("image/png"),
        Some("webp") => Some("image/webp"),
        Some("avif") => Some("image/avif"),
        _ => None,
    }
}

fn error_response(status: u16, msg: &str) -> Response<Vec<u8>> {
    response_with_headers(status, msg.as_bytes().to_vec(), None)
}

fn response_with_headers(
    status: u16,
    body: Vec<u8>,
    content_type: Option<&'static str>,
) -> Response<Vec<u8>> {
    let mut builder = Response::builder()
        .status(status)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store");
    if let Some(content_type) = content_type {
        builder = builder.header("Content-Type", content_type);
    }
    builder
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_url_encodes_path() {
        let url = image_url(std::path::Path::new("/tmp/my file.jpg"));
        assert!(url.starts_with("thasia://image?path="));
        assert!(url.contains("%2Ftmp%2Fmy%20file.jpg") || url.contains("%2Ftmp%2Fmy+file.jpg"));
    }

    #[test]
    fn extract_path_param_decodes() {
        let uri = "thasia://image?path=%2Ftmp%2Ffoo.jpg";
        assert_eq!(extract_path_param(uri), Some("/tmp/foo.jpg".into()));
    }

    #[test]
    fn extract_path_param_handles_encoded_equals_in_path() {
        let uri = "thasia://image?path=%2Ftmp%2Ffoo%3Dbar.jpg";
        assert_eq!(extract_path_param(uri), Some("/tmp/foo=bar.jpg".into()));
    }

    #[test]
    fn extract_path_param_missing_returns_none() {
        assert!(extract_path_param("thasia://image").is_none());
    }

    #[test]
    fn mime_for_jpeg() {
        assert_eq!(
            mime_for_path(std::path::Path::new("x.jpg")),
            Some("image/jpeg")
        );
        assert_eq!(
            mime_for_path(std::path::Path::new("x.JPG")),
            Some("image/jpeg")
        );
    }

    #[test]
    fn mime_for_png() {
        assert_eq!(
            mime_for_path(std::path::Path::new("x.png")),
            Some("image/png")
        );
        assert_eq!(mime_for_path(std::path::Path::new("x.txt")), None);
    }
}
