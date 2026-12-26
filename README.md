# i10 Rust SDK

Official Rust library for the [i10](https://i10.tech) email API.

Documentation: [https://docs.i10.tech](https://docs.i10.tech)

## Install

```sh
cargo add i10
cargo add tokio -F macros,rt-multi-thread
```

## Setup

Create an API key in the [i10 Console](https://dash.i10.tech) and set `I10_API_KEY` in your environment before starting your app, or pass the key to `I10::new`:

```rust,no_run
use i10::I10;

// Reads I10_API_KEY from the environment.
let client = I10::default();
```

## Usage

Send an email:

```rust,no_run
use i10::types::CreateEmailBaseOptions;
use i10::{I10, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let client = I10::default();

    let email = CreateEmailBaseOptions::new(
        "Acme <hello@example.com>",
        ["ada@example.com"],
        "Hello world",
    )
    .with_html("<strong>It works.</strong>");

    let sent = client.emails.send(email).await?;
    println!("Email {} sent", sent.id);
    Ok(())
}
```

Send a batch of emails:

```rust,no_run
use i10::types::CreateEmailBaseOptions;
use i10::{I10, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let client = I10::default();

    let emails = vec![
        CreateEmailBaseOptions::new(
            "Acme <hello@example.com>",
            ["ada@example.com"],
            "Hello",
        )
        .with_html("<p>First email</p>"),
        CreateEmailBaseOptions::new(
            "Acme <hello@example.com>",
            ["grace@example.com"],
            "Hello",
        )
        .with_html("<p>Second email</p>"),
    ];

    let batch = client.batch.send(emails).await?;
    println!("Sent {} emails", batch.len());
    Ok(())
}
```

Verify a webhook signature:

```rust,no_run
use i10::types::{VerifyWebhookOptions, WebhookHeaders};
use i10::{I10, Result};

fn verify(raw_body: &str, id: &str, timestamp: &str, signature: &str) -> Result<()> {
    let client = I10::new("");
    let secret = std::env::var("I10_WEBHOOK_SECRET").expect("set I10_WEBHOOK_SECRET");

    client.webhooks.verify(VerifyWebhookOptions::new(
        raw_body,
        WebhookHeaders::new(id, timestamp, signature),
        secret,
    ))
}
```

`client.webhooks.verify` accepts signing secrets with `i10_whsec_`, `whsec_`, or no prefix.

Handle API errors:

```rust,no_run
use i10::{Error, I10};

async fn fetch_email(client: &I10, id: &str) {
    match client.emails.get(id).await {
        Ok(email) => println!("Status: {:?}", email.last_event),
        Err(Error::RateLimit { ratelimit_reset, .. }) => {
            eprintln!("Rate limited; retry after {ratelimit_reset:?}s");
        }
        Err(Error::I10 { status, error }) => {
            eprintln!("API error {status} ({:?}): {}", error.kind(), error.message);
        }
        Err(err) => eprintln!("Request failed: {err}"),
    }
}
```

## Features

- `native-tls`: use system-native TLS (**enabled by default**).
- `rustls-tls`: use TLS backed by `rustls`.
- `blocking`: enable the synchronous client (mutually exclusive with async).
- `reqwest-middleware`: route requests through a `reqwest_middleware::ClientWithMiddleware` (async only).
- WASM support (see [examples/cf-worker](./examples/cf-worker)).

## Configuration

| Environment variable | Option / default | Description |
| -------------------- | ---------------- | ----------- |
| `I10_API_KEY` | `I10::new(key)` | Required by `I10::default()` |
| `I10_BASE_URL` | `ConfigBuilder::base_url` | Defaults to `https://api.i10.tech` |
| `I10_RATE_LIMIT` | `ConfigBuilder::rate_limit` | Max requests per 1.1s (default `9`, async only; pass `None` to disable) |

## Feature status

The API does not have every feature yet. These work today: emails, batches, domains, API keys, templates, webhooks, suppressions, logs, and usage.

The SDK also includes methods for contacts, segments, audiences, topics, broadcasts, automations, events, inboxes, received emails, OAuth grants, security checks, domain claims, connect links, and Forge. Until the API supports them, they return an error, usually `not_found`.

## Releasing

Update `version` in `Cargo.toml` and push a semantic version tag (for example `v0.1.0`) on `main`. CI runs the full feature test and lint matrix and publishes the crate to crates.io with trusted publishing.

## License

MIT License. See [LICENSE](./LICENSE).
