//! Set `I10_API_KEY` in your environment, then run:
//!
//! ```sh
//! cargo run --example custom-config
//! ```

#[cfg(feature = "blocking")]
fn main() {
    panic!("This example is meant for async mode.");
}

#[cfg(not(feature = "blocking"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use anyhow::Context;
    use i10::types::CreateEmailBaseOptions;
    use i10::{Config, I10};
    use std::time::Duration;

    const EMAIL_SEND_TIMEOUT: Duration = Duration::from_secs(10);

    let api_key = std::env::var("I10_API_KEY")
        .context("Set I10_API_KEY in your environment before running this example")?;

    let i10 = I10::with_config(
        Config::builder(api_key)
            .base_url(
                // this is I10's default base url, but you can provide
                // your override here, which is especially helpful when running
                // numerous parallel tests and intercepting email requests
                // in each of them
                "https://api.i10.tech"
                    .parse()
                    .context("failed to parse URL")?,
            )
            .client(
                reqwest::Client::builder()
                    .timeout(EMAIL_SEND_TIMEOUT)
                    .build()
                    .context("failed to instrantiate an http client")?,
            )
            .build(),
    );

    let _resp = i10
        .emails
        .send(
            CreateEmailBaseOptions::new(
                "onboarding@example.com",
                ["delivered@example.com"],
                "Demo",
            )
            .with_html("<strong>It works!</strong>")
            .with_text("It works!"),
        )
        .await?;

    Ok(())
}
