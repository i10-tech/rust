use axum::{routing::get, Router};
use i10::{types::CreateEmailBaseOptions, I10};
use tower_service::Service;
use worker::*;

fn router() -> Router {
    Router::new().route("/", get(root))
}

#[event(fetch)]
async fn fetch(
    req: HttpRequest,
    env: Env,
    _ctx: Context,
) -> Result<axum::http::Response<axum::body::Body>> {
    console_error_panic_hook::set_once();

    let api_key = env.secret("I10_API_KEY")?.to_string();
    let i10 = I10::new(&api_key);

    let from = "Acme <onboarding@example.com>";
    let to = ["delivered@example.com"];
    let subject = "hello world";
    let html = "<p>it works!</p>";

    let email = CreateEmailBaseOptions::new(from, to, subject).with_html(html);

    let _email = i10.emails.send(email).await.unwrap();

    Ok(router().call(req).await?)
}

pub async fn root() -> &'static str {
    "Hello Axum!"
}
