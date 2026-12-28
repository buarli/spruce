use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Context as _};
use futures::channel::oneshot;
use futures::future::BoxFuture;
use futures::AsyncReadExt as _;
use gpui::http_client::http::header::HeaderValue;
use gpui::http_client::{
    self, AsyncBody, HttpClient, RedirectPolicy, Request, RequestTimeout, Response, Url,
};

const USER_AGENT: &str = "Spruce/0.2 (native GPUI)";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// A minimal [`HttpClient`] backed by `reqwest::blocking`.
///
/// GPUI's `img()` element fetches remote URIs through the application's
/// `HttpClient`. Requests are executed on a dedicated OS thread so the
/// blocking client never stalls the UI thread.
pub struct ReqwestHttpClient {
    pool: Arc<ClientPool>,
    user_agent: HeaderValue,
}

impl ReqwestHttpClient {
    pub fn new() -> Self {
        Self {
            pool: Arc::new(ClientPool::new()),
            user_agent: HeaderValue::from_static(USER_AGENT),
        }
    }
}

impl HttpClient for ReqwestHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let pool = Arc::clone(&self.pool);
        let method = req.method().clone();
        let uri = req.uri().to_string();
        let headers = req.headers().clone();
        let redirect = req
            .extensions()
            .get::<RedirectPolicy>()
            .cloned()
            .unwrap_or_default();
        let timeout = req
            .extensions()
            .get::<RequestTimeout>()
            .map(|timeout| timeout.0)
            .unwrap_or(DEFAULT_TIMEOUT);
        let mut body = req.into_body();

        Box::pin(async move {
            let mut body_bytes = Vec::new();
            body.read_to_end(&mut body_bytes)
                .await
                .map_err(|error| anyhow!("failed to read HTTP request body: {error}"))?;

            let (sender, receiver) = oneshot::channel();
            std::thread::spawn(move || {
                let result = execute_request(
                    &pool,
                    &method,
                    &uri,
                    &headers,
                    &redirect,
                    timeout,
                    body_bytes,
                );
                let _ = sender.send(result);
            });

            receiver
                .await
                .map_err(|_| anyhow!("HTTP request task was cancelled"))?
        })
    }
}

struct ClientPool {
    clients: Mutex<HashMap<RedirectPolicy, reqwest::blocking::Client>>,
}

impl ClientPool {
    fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, policy: &RedirectPolicy) -> anyhow::Result<reqwest::blocking::Client> {
        let mut clients = self
            .clients
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(client) = clients.get(policy) {
            return Ok(client.clone());
        }
        let redirect = match policy {
            RedirectPolicy::NoFollow => reqwest::redirect::Policy::none(),
            RedirectPolicy::FollowLimit(limit) => {
                reqwest::redirect::Policy::limited(*limit as usize)
            }
            RedirectPolicy::FollowAll => reqwest::redirect::Policy::limited(10),
        };
        let client = reqwest::blocking::Client::builder()
            .redirect(redirect)
            .user_agent(USER_AGENT)
            .build()
            .context("failed to build HTTP client")?;
        clients.insert(policy.clone(), client.clone());
        Ok(client)
    }
}

fn execute_request(
    pool: &ClientPool,
    method: &http_client::http::Method,
    uri: &str,
    headers: &http_client::http::HeaderMap,
    redirect: &RedirectPolicy,
    timeout: Duration,
    body: Vec<u8>,
) -> anyhow::Result<Response<AsyncBody>> {
    let client = pool.get(redirect)?;
    let method = reqwest::Method::from_bytes(method.as_str().as_bytes())?;
    let mut request = client.request(method, uri).timeout(timeout);

    for (name, value) in headers.iter() {
        let name = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes())?;
        let value = reqwest::header::HeaderValue::from_bytes(value.as_bytes())?;
        request = request.header(name, value);
    }
    if !body.is_empty() {
        request = request.body(body);
    }

    let response = request
        .send()
        .with_context(|| format!("HTTP request failed for {uri}"))?;
    let status = http_client::http::StatusCode::from_u16(response.status().as_u16())?;
    let response_headers = response.headers().clone();
    let bytes = response
        .bytes()
        .with_context(|| format!("failed to read HTTP response body from {uri}"))?;

    let mut builder = http_client::http::Response::builder().status(status);
    for (name, value) in response_headers.iter() {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    builder
        .body(AsyncBody::from(bytes.to_vec()))
        .context("failed to build HTTP response")
}
