use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use http_body_util::BodyExt;
use i10::{
    I10,
    events::try_parse_event,
    types::{VerifyWebhookOptions, WebhookHeaders},
};

#[allow(clippy::unwrap_used)]
#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/", post(handler))
        .layer(middleware::from_fn(verify_middleware));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000")
        .await
        .unwrap();

    println!("listening on {}", listener.local_addr().unwrap());

    axum::serve(listener, app).await.unwrap();
}

async fn handler(data: String) -> StatusCode {
    let event = try_parse_event(&data);
    println!("{event:?}");

    StatusCode::OK
}

fn header_value(headers: &HeaderMap, primary: &str, fallback: &str) -> Option<String> {
    headers
        .get(primary)
        .or_else(|| headers.get(fallback))
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned)
}

async fn verify_middleware(
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Result<impl IntoResponse, AppError> {
    let (parts, body) = request.into_parts();

    let bytes = body
        .collect()
        .await
        .map_err(|_e| AppError::BodyCollect)?
        .to_bytes();

    let payload = std::str::from_utf8(&bytes).map_err(|_e| AppError::WebhookVerify)?;
    let secret = std::env::var("I10_WEBHOOK_SECRET").map_err(|_e| AppError::WebhookVerify)?;

    let id = header_value(&headers, "webhook-id", "svix-id").ok_or(AppError::WebhookVerify)?;
    let timestamp = header_value(&headers, "webhook-timestamp", "svix-timestamp")
        .ok_or(AppError::WebhookVerify)?;
    let signature = header_value(&headers, "webhook-signature", "svix-signature")
        .ok_or(AppError::WebhookVerify)?;

    let i10 = I10::new("");
    let opts = VerifyWebhookOptions::new(
        payload,
        WebhookHeaders::new(id, timestamp, signature),
        secret,
    );
    i10.webhooks
        .verify(opts)
        .map_err(|_e| AppError::WebhookVerify)?;

    let request = Request::from_parts(parts, Body::from(bytes));

    Ok(next.run(request).await)
}

#[derive(Debug)]
enum AppError {
    BodyCollect,
    WebhookVerify,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::BodyCollect => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to collect body"),
            Self::WebhookVerify => (StatusCode::BAD_REQUEST, "Webhook verification failed"),
        };
        (status, message).into_response()
    }
}
