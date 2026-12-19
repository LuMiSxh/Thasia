//! Reqwest-backed GPUI `HttpClient` so `img(url)` can fetch remote manga covers.

use futures::future::BoxFuture;
use gpui_kit::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, RequestTimeout, Response, Url, http,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;

const USER_AGENT: &str = concat!("Thasia/", env!("CARGO_PKG_VERSION"));
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) struct ReqwestHttpClient {
    client: reqwest::Client,
    backend: Handle,
    user_agent: http::HeaderValue,
}

impl ReqwestHttpClient {
    pub(crate) fn new(backend: Handle) -> Arc<Self> {
        // Uses reqwest's default rustls + aws-lc-rs TLS stack with `prefer-post-quantum`
        // so outbound HTTPS offers X25519MLKEM768 first.
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(DEFAULT_TIMEOUT)
            .build()
            .expect("failed to build reqwest client");
        Arc::new(Self {
            client,
            backend,
            user_agent: http::HeaderValue::from_static(USER_AGENT),
        })
    }
}

impl HttpClient for ReqwestHttpClient {
    fn user_agent(&self) -> Option<&http::HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: http::Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let client = self.client.clone();
        let backend = self.backend.clone();

        Box::pin(async move {
            let (parts, _body) = req.into_parts();
            let timeout = parts
                .extensions
                .get::<RequestTimeout>()
                .map_or(DEFAULT_TIMEOUT, |t| t.0);
            let _redirects = parts.extensions.get::<RedirectPolicy>().cloned();
            let method = reqwest::Method::from_bytes(parts.method.as_str().as_bytes())?;
            let url = parts.uri.to_string();
            let headers = parts.headers;

            let result = backend
                .spawn(async move {
                    let mut builder = client.request(method, &url).timeout(timeout);
                    for (name, value) in &headers {
                        if let (Ok(n), Ok(v)) = (
                            reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()),
                            reqwest::header::HeaderValue::from_bytes(value.as_bytes()),
                        ) {
                            builder = builder.header(n, v);
                        }
                    }
                    let resp = builder.send().await?;
                    let status = http::StatusCode::from_u16(resp.status().as_u16())?;
                    let resp_headers = resp.headers().clone();
                    let bytes = resp.bytes().await?;
                    Ok::<_, anyhow::Error>((status, resp_headers, bytes))
                })
                .await??;

            let (status, resp_headers, bytes) = result;
            let mut response = Response::builder().status(status);
            if let Some(map) = response.headers_mut() {
                for (name, value) in &resp_headers {
                    if let (Ok(n), Ok(v)) = (
                        http::HeaderName::from_bytes(name.as_str().as_bytes()),
                        http::HeaderValue::from_bytes(value.as_bytes()),
                    ) {
                        map.append(n, v);
                    }
                }
            }
            Ok(response.body(AsyncBody::from_bytes(bytes))?)
        })
    }
}
