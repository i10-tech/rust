use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use hmac::{Hmac, Mac};
use reqwest::Method;
use sha2::Sha256;

use crate::{
    Config, Error, Result,
    list_opts::{AfterPagination, ListOptions, ListResponse},
    types::{
        CreateWebhookOptions, CreateWebhookResponse, DeleteWebhookResponse,
        ReplayWebhookEventResponse, RotateWebhookSigningSecretResponse, UpdateWebhookOptions,
        UpdateWebhookResponse, VerifyWebhookOptions, Webhook, WebhookEventAttemptListResponse,
        WebhookEventDetails, WebhookEventListResponse,
    },
};

/// Default timestamp tolerance for webhook signature verification (5 minutes).
pub const DEFAULT_WEBHOOK_TOLERANCE_SECONDS: i64 = 300;

/// `I10` APIs for `/webhooks` endpoints.
#[derive(Clone, Debug)]
pub struct WebhookSvc(pub(crate) Arc<Config>);

impl WebhookSvc {
    /// Create a webhook to receive real-time notifications about email events.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/create-webhook>
    #[maybe_async::maybe_async]
    pub async fn create(&self, webhook: CreateWebhookOptions) -> Result<CreateWebhookResponse> {
        let request = self.0.build(Method::POST, "/webhooks");
        let response = self.0.send(request.json(&webhook)).await?;
        let content = response.json::<CreateWebhookResponse>().await?;

        Ok(content)
    }

    /// Retrieve a single webhook for the authenticated user.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/get-webhook>
    #[maybe_async::maybe_async]
    pub async fn get(&self, webhook_id: &str) -> Result<Webhook> {
        let path = format!("/webhooks/{webhook_id}");

        let request = self.0.build(Method::GET, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<Webhook>().await?;

        Ok(content)
    }

    /// Update an existing webhook configuration.
    #[maybe_async::maybe_async]
    pub async fn update(
        &self,
        webhook_id: &str,
        update: UpdateWebhookOptions,
    ) -> Result<UpdateWebhookResponse> {
        let path = format!("/webhooks/{webhook_id}");

        let request = self.0.build(Method::PATCH, &path);
        let response = self.0.send(request.json(&update)).await?;
        let content = response.json::<UpdateWebhookResponse>().await?;

        Ok(content)
    }

    /// Retrieve a list of webhooks for the authenticated user.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/list-webhooks>
    #[maybe_async::maybe_async]
    pub async fn list<T>(&self, list_opts: ListOptions<T>) -> Result<ListResponse<Webhook>> {
        let request = self.0.build(Method::GET, "/webhooks").query(&list_opts);
        let response = self.0.send(request).await?;
        let content = response.json::<ListResponse<Webhook>>().await?;

        Ok(content)
    }

    /// Retrieve a list of events delivered to a webhook.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/list-events>
    #[maybe_async::maybe_async]
    pub async fn list_events<T: AfterPagination>(
        &self,
        webhook_id: &str,
        list_opts: ListOptions<T>,
    ) -> Result<WebhookEventListResponse> {
        let path = format!("/webhooks/{webhook_id}/events");
        let request = self.0.build(Method::GET, &path).query(&list_opts);
        let response = self.0.send(request).await?;
        let content = response.json::<WebhookEventListResponse>().await?;

        Ok(content)
    }

    /// Retrieve a single event delivered to a webhook.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/get-event>
    #[maybe_async::maybe_async]
    pub async fn get_event(&self, webhook_id: &str, event_id: &str) -> Result<WebhookEventDetails> {
        let path = format!("/webhooks/{webhook_id}/events/{event_id}");
        let request = self.0.build(Method::GET, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<WebhookEventDetails>().await?;

        Ok(content)
    }

    /// Queue one more delivery of a webhook event to its webhook.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/replay-event>
    #[maybe_async::maybe_async]
    pub async fn replay_event(
        &self,
        webhook_id: &str,
        event_id: &str,
    ) -> Result<ReplayWebhookEventResponse> {
        let path = format!("/webhooks/{webhook_id}/events/{event_id}/replay");
        let request = self.0.build(Method::POST, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<ReplayWebhookEventResponse>().await?;

        Ok(content)
    }

    /// Rotate the signing secret of a webhook. The previous secret keeps working for 24 hours.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/rotate-signing-secret>
    #[maybe_async::maybe_async]
    pub async fn rotate_signing_secret(
        &self,
        webhook_id: &str,
    ) -> Result<RotateWebhookSigningSecretResponse> {
        let path = format!("/webhooks/{webhook_id}/signing-secret/rotate");
        let request = self.0.build(Method::POST, &path);
        let response = self.0.send(request).await?;
        let content = response
            .json::<RotateWebhookSigningSecretResponse>()
            .await?;

        Ok(content)
    }

    /// Retrieve the delivery attempts for a webhook event.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/list-event-attempts>
    #[maybe_async::maybe_async]
    pub async fn list_event_attempts<T: AfterPagination>(
        &self,
        webhook_id: &str,
        event_id: &str,
        list_opts: ListOptions<T>,
    ) -> Result<WebhookEventAttemptListResponse> {
        let path = format!("/webhooks/{webhook_id}/events/{event_id}/attempts");
        let request = self.0.build(Method::GET, &path).query(&list_opts);
        let response = self.0.send(request).await?;
        let content = response.json::<WebhookEventAttemptListResponse>().await?;

        Ok(content)
    }

    /// Remove an existing webhook.
    ///
    /// <https://docs.i10.tech/api-reference/webhooks/delete-webhook>
    #[maybe_async::maybe_async]
    pub async fn delete(&self, webhook_id: &str) -> Result<bool> {
        let path = format!("/webhooks/{webhook_id}");

        let request = self.0.build(Method::DELETE, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<DeleteWebhookResponse>().await?;

        Ok(content.deleted)
    }

    /// Verify a webhook payload signature using HMAC-SHA256.
    ///
    /// Supports signing secrets prefixed with `i10_whsec_`, `whsec_`, or unprefixed base64.
    /// Rejects empty payloads, missing headers, secrets that decode to an empty key,
    /// timestamps outside the tolerance window (default 300 seconds), and invalid signatures.
    pub fn verify(&self, options: VerifyWebhookOptions) -> Result<()> {
        verify_webhook_signature(&options)
    }
}

/// Verify a webhook payload signature without needing an [`I10`](crate::I10) client instance.
pub fn verify_webhook_signature(options: &VerifyWebhookOptions) -> Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| Error::Other(format!("system clock before UNIX epoch: {e}")))?
        .as_secs();
    let now = i64::try_from(now)
        .map_err(|e| Error::Other(format!("system timestamp exceeds i64 range: {e}")))?;
    verify_webhook_signature_at(options, now)
}

fn verify_webhook_signature_at(options: &VerifyWebhookOptions, now_seconds: i64) -> Result<()> {
    if options.payload.is_empty() {
        return Err(Error::Other("payload cannot be empty".to_owned()));
    }
    if options.webhook_secret.is_empty() {
        return Err(Error::Other("webhook secret cannot be empty".to_owned()));
    }
    if options.headers.id.is_empty() {
        return Err(Error::Other("webhook-id header is required".to_owned()));
    }
    if options.headers.timestamp.is_empty() {
        return Err(Error::Other(
            "webhook-timestamp header is required".to_owned(),
        ));
    }
    if options.headers.signature.is_empty() {
        return Err(Error::Other(
            "webhook-signature header is required".to_owned(),
        ));
    }

    let timestamp: i64 = options
        .headers
        .timestamp
        .parse()
        .map_err(|e| Error::Other(format!("invalid webhook timestamp format: {e}")))?;

    let tolerance = options
        .tolerance_seconds
        .unwrap_or(DEFAULT_WEBHOOK_TOLERANCE_SECONDS);
    let diff = now_seconds.saturating_sub(timestamp).abs();
    if diff > tolerance {
        return Err(Error::Other(format!(
            "timestamp outside tolerance window: difference of {diff} seconds"
        )));
    }

    let secret_body = options
        .webhook_secret
        .strip_prefix("i10_whsec_")
        .or_else(|| options.webhook_secret.strip_prefix("whsec_"))
        .unwrap_or(options.webhook_secret.as_str());

    let decoded_secret = base64::engine::general_purpose::STANDARD
        .decode(secret_body)
        .map_err(|e| Error::Other(format!("failed to decode webhook secret: {e}")))?;

    if decoded_secret.is_empty() {
        return Err(Error::Other("webhook secret cannot be empty".to_owned()));
    }

    let signed_content = format!(
        "{}.{}.{}",
        options.headers.id, options.headers.timestamp, options.payload
    );

    let mut mac = Hmac::<Sha256>::new_from_slice(&decoded_secret)
        .map_err(|e| Error::Other(format!("invalid webhook signing key: {e}")))?;
    mac.update(signed_content.as_bytes());

    for candidate in options.headers.signature.split(' ') {
        let Some((version, encoded_sig)) = candidate.split_once(',') else {
            continue;
        };
        if version != "v1" {
            continue;
        }
        let Ok(received_sig) = base64::engine::general_purpose::STANDARD.decode(encoded_sig) else {
            continue;
        };
        if mac.clone().verify_slice(&received_sig).is_ok() {
            return Ok(());
        }
    }

    Err(Error::Other("no matching signature found".to_owned()))
}

#[allow(unreachable_pub)]
pub mod types {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    use crate::events::EventType;

    crate::define_id_type!(WebhookId);
    crate::define_id_type!(WebhookEventId);
    crate::define_id_type!(WebhookEventAttemptId);

    #[non_exhaustive]
    #[must_use]
    #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "lowercase")]
    pub enum WebhookEventStatus {
        Pending,
        Attempting,
        Success,
        Failed,
        /// A value this version of the SDK does not recognize.
        #[serde(other)]
        Unknown,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WebhookEvent {
        pub id: WebhookEventId,
        #[serde(rename = "type")]
        pub event_type: String,
        pub created_at: String,
        pub status: WebhookEventStatus,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WebhookEventListResponse {
        pub object: String,
        pub has_more: bool,
        pub data: Vec<WebhookEvent>,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WebhookEventDetails {
        pub object: String,
        pub id: WebhookEventId,
        #[serde(rename = "type")]
        pub event_type: String,
        pub created_at: String,
        pub status: WebhookEventStatus,
        pub next_attempt_at: Option<String>,
        pub payload: Value,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct ReplayWebhookEventResponse {
        pub object: String,
        pub id: WebhookEventId,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WebhookEventAttempt {
        pub id: WebhookEventAttemptId,
        pub http_status_code: u16,
        pub response: String,
        pub sent_at: String,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WebhookEventAttemptListResponse {
        pub object: String,
        pub has_more: bool,
        pub data: Vec<WebhookEventAttempt>,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize)]
    pub struct CreateWebhookOptions {
        endpoint: String,
        events: Vec<EventType>,
    }

    impl CreateWebhookOptions {
        pub fn new(
            endpoint: impl Into<String>,
            events: impl IntoIterator<Item = impl Into<EventType>>,
        ) -> Self {
            Self {
                endpoint: endpoint.into(),
                events: events.into_iter().map(Into::into).collect::<Vec<_>>(),
            }
        }
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct CreateWebhookResponse {
        pub id: WebhookId,
        pub signing_secret: String,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct RotateWebhookSigningSecretResponse {
        pub object: String,
        pub id: WebhookId,
        pub signing_secret: String,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Webhook {
        pub id: WebhookId,
        pub created_at: String,
        pub status: String,
        pub endpoint: String,
        #[serde(default, deserialize_with = "nullable_events")]
        pub events: Vec<EventType>,
    }

    /// Deserializes an `array | null` events field, treating `null` as an empty list.
    fn nullable_events<'de, D>(deserializer: D) -> Result<Vec<EventType>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(Option::<Vec<EventType>>::deserialize(deserializer)?.unwrap_or_default())
    }

    #[derive(Debug, Clone, Copy, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum WebhookStatus {
        Enabled,
        Disabled,
    }

    #[must_use]
    #[derive(Debug, Clone, Serialize, Default)]
    pub struct UpdateWebhookOptions {
        #[serde(skip_serializing_if = "Option::is_none")]
        endpoint: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        events: Option<Vec<EventType>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<WebhookStatus>,
    }

    impl UpdateWebhookOptions {
        #[inline]
        pub fn with_endpoint(mut self, endpoint: &str) -> Self {
            self.endpoint = Some(endpoint.to_owned());
            self
        }

        #[inline]
        pub fn with_events(
            mut self,
            events: impl IntoIterator<Item = impl Into<EventType>>,
        ) -> Self {
            self.events = Some(events.into_iter().map(Into::into).collect());
            self
        }

        #[inline]
        pub fn with_status(mut self, status: WebhookStatus) -> Self {
            self.status = Some(status);
            self
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct UpdateWebhookResponse {
        /// Unique identifier for the updated webhook.
        pub id: WebhookId,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct DeleteWebhookResponse {
        /// The ID of the webhook.
        #[allow(dead_code)]
        pub id: WebhookId,
        /// Indicates whether the webhook was deleted successfully.
        pub deleted: bool,
    }

    /// Webhook verification headers (`webhook-id` / `svix-id`, `webhook-timestamp` /
    /// `svix-timestamp`, and `webhook-signature` / `svix-signature`).
    #[must_use]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct WebhookHeaders {
        pub id: String,
        pub timestamp: String,
        pub signature: String,
    }

    impl WebhookHeaders {
        /// Creates a new [`WebhookHeaders`] value.
        pub fn new(
            id: impl Into<String>,
            timestamp: impl Into<String>,
            signature: impl Into<String>,
        ) -> Self {
            Self {
                id: id.into(),
                timestamp: timestamp.into(),
                signature: signature.into(),
            }
        }
    }

    /// Parameters for verifying a webhook signature via [`WebhookSvc::verify`](super::WebhookSvc::verify).
    #[must_use]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct VerifyWebhookOptions {
        /// Raw webhook payload body.
        pub payload: String,
        /// Webhook headers extracted from the incoming HTTP request.
        pub headers: WebhookHeaders,
        /// Signing secret (`i10_whsec_...`, `whsec_...`, or raw base64).
        pub webhook_secret: String,
        /// Optional timestamp tolerance in seconds. Defaults to 300 seconds.
        pub tolerance_seconds: Option<i64>,
    }

    impl VerifyWebhookOptions {
        /// Creates a new [`VerifyWebhookOptions`] value.
        pub fn new(
            payload: impl Into<String>,
            headers: WebhookHeaders,
            webhook_secret: impl Into<String>,
        ) -> Self {
            Self {
                payload: payload.into(),
                headers,
                webhook_secret: webhook_secret.into(),
                tolerance_seconds: None,
            }
        }

        /// Sets a custom timestamp tolerance window in seconds.
        #[inline]
        pub fn with_tolerance_seconds(mut self, seconds: i64) -> Self {
            self.tolerance_seconds = Some(seconds);
            self
        }
    }
}

#[cfg(test)]
mod test {
    use crate::{
        events::EmailEventType,
        list_opts::ListOptions,
        types::{CreateWebhookOptions, CreateWebhookResponse},
        types::{
            RotateWebhookSigningSecretResponse, Webhook, WebhookEventAttemptListResponse,
            WebhookEventDetails, WebhookEventListResponse,
        },
    };
    #[cfg(not(feature = "blocking"))]
    use crate::{
        test::{CLIENT, DebugResult},
        types::{UpdateWebhookOptions, WebhookStatus},
    };

    #[tokio_shared_rt::test(shared = true)]
    #[serial_test::serial]
    #[cfg(not(feature = "blocking"))]
    async fn all() -> DebugResult<()> {
        let i10 = &*CLIENT;

        let events = [
            EmailEventType::EmailSent,
            EmailEventType::EmailDelivered,
            EmailEventType::EmailBounced,
        ];
        let webhook = CreateWebhookOptions::new("https://webhook.example.com/handler", events);
        let id = i10.webhooks.create(webhook).await?.id;

        let webhook = i10.webhooks.get(&id).await?;
        assert_eq!(webhook.events.len(), 3);
        let webhooks = i10.webhooks.list(ListOptions::default()).await?;
        assert!(!webhooks.is_empty());

        let update = UpdateWebhookOptions::default()
            .with_endpoint("https://new-webhook.example.com/handler")
            .with_events([EmailEventType::EmailSent, EmailEventType::EmailDelivered])
            .with_status(WebhookStatus::Enabled);
        let _webhook = i10.webhooks.update(&id, update).await?;
        let webhook = i10.webhooks.get(&id).await?;
        assert_eq!(webhook.events.len(), 2);

        let deleted = i10.webhooks.delete(&id).await?;
        assert!(deleted);

        let webhooks = i10.webhooks.list(ListOptions::default()).await?;
        assert!(webhooks.is_empty());

        Ok(())
    }

    #[test]
    fn serialize_test() {
        let events = [EmailEventType::EmailSent];

        let webhook =
            CreateWebhookOptions::new("https://webhook.example.com/handler".to_owned(), events);

        let res = serde_json::to_string(&webhook);
        assert!(res.is_ok());
    }

    #[test]
    fn deserialize_test() {
        let create_webhook_res = r#"{
  "object": "webhook",
  "id": "4dd369bc-aa82-4ff3-97de-514ae3000ee0",
  "signing_secret": "whsec_xxxxxxxxxx"
}"#;

        let res = serde_json::from_str::<CreateWebhookResponse>(create_webhook_res);
        assert!(res.is_ok());

        let webhook = r#"{
  "object": "webhook",
  "id": "4dd369bc-aa82-4ff3-97de-514ae3000ee0",
  "created_at": "2023-08-22 15:28:00+00",
  "status": "enabled",
  "endpoint": "https://webhook.example.com/handler",
  "events": ["email.sent", "email.received"],
  "signing_secret": "whsec_xxxxxxxxxx"
}"#;

        let res = serde_json::from_str::<Webhook>(webhook);
        assert!(res.is_ok());
    }

    #[test]
    fn deserialize_webhook_null_events() -> serde_json::Result<()> {
        let webhook = r#"{
  "object": "webhook",
  "id": "4dd369bc-aa82-4ff3-97de-514ae3000ee0",
  "created_at": "2023-08-22 15:28:00+00",
  "status": "enabled",
  "endpoint": "https://webhook.example.com/handler",
  "events": null
}"#;

        let webhook = serde_json::from_str::<Webhook>(webhook)?;
        assert!(webhook.events.is_empty());
        Ok(())
    }

    #[test]
    fn deserialize_rotate_signing_secret_response() -> serde_json::Result<()> {
        let rotated = r#"{
  "object": "webhook",
  "id": "4dd369bc-aa82-4ff3-97de-514ae3000ee0",
  "signing_secret": "whsec_yyyyyyyyyy"
}"#;

        let rotated = serde_json::from_str::<RotateWebhookSigningSecretResponse>(rotated)?;

        assert_eq!(rotated.id.as_ref(), "4dd369bc-aa82-4ff3-97de-514ae3000ee0");
        assert_eq!(rotated.signing_secret, "whsec_yyyyyyyyyy");

        Ok(())
    }

    #[test]
    fn deserialize_webhook_event_responses() -> serde_json::Result<()> {
        let events = r#"{
  "object": "list",
  "has_more": false,
  "data": [{
    "id": "msg_1srOrx2ZWZBpBUvZwXKQmoEYga2",
    "type": "email.sent",
    "created_at": "2026-08-22T15:28:00.000Z",
    "status": "success"
  }]
}"#;
        let event = r#"{
  "object": "webhook_event",
  "id": "msg_1srOrx2ZWZBpBUvZwXKQmoEYga2",
  "type": "email.sent",
  "created_at": "2026-08-22T15:28:00.000Z",
  "status": "attempting",
  "next_attempt_at": null,
  "payload": {"type": "email.sent", "data": {"email_id": "abc"}}
}"#;
        let attempts = r#"{
  "object": "list",
  "has_more": false,
  "data": [{
    "id": "atmpt_2ZbUCwvGmIT4mLIN6d3Yz0Ainbd",
    "http_status_code": 200,
    "response": "{\"ok\":true}",
    "sent_at": "2026-08-22T15:28:05.000Z"
  }]
}"#;

        let events = serde_json::from_str::<WebhookEventListResponse>(events)?;
        let event = serde_json::from_str::<WebhookEventDetails>(event)?;
        let attempts = serde_json::from_str::<WebhookEventAttemptListResponse>(attempts)?;

        assert_eq!(
            events.data.first().map(|event| event.id.as_ref()),
            Some("msg_1srOrx2ZWZBpBUvZwXKQmoEYga2")
        );
        assert!(event.next_attempt_at.is_none());
        assert_eq!(
            event.payload.get("type"),
            Some(&serde_json::json!("email.sent"))
        );
        assert_eq!(
            attempts.data.first().map(|attempt| attempt.id.as_ref()),
            Some("atmpt_2ZbUCwvGmIT4mLIN6d3Yz0Ainbd")
        );

        Ok(())
    }

    #[test]
    fn serialize_after_only_pagination() -> serde_json::Result<()> {
        let options = ListOptions::default()
            .with_limit(10)
            .list_after("msg_1srOrx2ZWZBpBUvZwXKQmoEYga2");
        let query = serde_json::to_value(options)?;

        assert_eq!(query.get("limit"), Some(&serde_json::json!(10)));
        assert_eq!(
            query.get("after"),
            Some(&serde_json::json!("msg_1srOrx2ZWZBpBUvZwXKQmoEYga2"))
        );
        assert_eq!(query.get("before"), Some(&serde_json::Value::Null));

        Ok(())
    }

    #[test]
    fn verify_webhook_signature_valid_prefixes_and_multi_sig() {
        use base64::Engine as _;
        use hmac::{Hmac, Mac};
        use sha2::Sha256;

        use super::verify_webhook_signature_at;
        use crate::types::{VerifyWebhookOptions, WebhookHeaders};

        let raw_key = b"super-secret-webhook-key-bytes!!";
        let b64_key = base64::engine::general_purpose::STANDARD.encode(raw_key);
        let payload = r#"{"type":"email.sent","data":{"email_id":"em_123"}}"#;
        let msg_id = "msg_2p5test123";
        let now = 1_766_700_000_i64;
        let ts = now.to_string();

        let mut mac = Hmac::<Sha256>::new_from_slice(raw_key).expect("valid key");
        mac.update(format!("{msg_id}.{ts}.{payload}").as_bytes());
        let expected_sig =
            base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        let header_sig = format!("v1,invalidSig== v1,{expected_sig}");

        for secret in [
            format!("i10_whsec_{b64_key}"),
            format!("whsec_{b64_key}"),
            b64_key,
        ] {
            let opts = VerifyWebhookOptions::new(
                payload,
                WebhookHeaders::new(msg_id, &ts, &header_sig),
                secret,
            );
            assert!(verify_webhook_signature_at(&opts, now).is_ok());
        }
    }

    #[test]
    fn verify_webhook_signature_rejects_invalid_cases() {
        use base64::Engine as _;
        use hmac::{Hmac, Mac};
        use sha2::Sha256;

        use super::verify_webhook_signature_at;
        use crate::types::{VerifyWebhookOptions, WebhookHeaders};

        let raw_key = b"another-webhook-secret-key";
        let b64_key = base64::engine::general_purpose::STANDARD.encode(raw_key);
        let secret = format!("i10_whsec_{b64_key}");
        let payload = r#"{"type":"email.delivered"}"#;
        let msg_id = "msg_abc";
        let now = 1_766_700_000_i64;
        let ts = now.to_string();

        let mut mac = Hmac::<Sha256>::new_from_slice(raw_key).expect("valid key");
        mac.update(format!("{msg_id}.{ts}.{payload}").as_bytes());
        let sig = format!(
            "v1,{}",
            base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
        );

        // Empty decoded key (prefix only or whitespace/padding only)
        for empty_secret in ["", "i10_whsec_", "whsec_"] {
            let opts = VerifyWebhookOptions::new(
                payload,
                WebhookHeaders::new(msg_id, &ts, &sig),
                empty_secret,
            );
            assert!(verify_webhook_signature_at(&opts, now).is_err());
        }

        // Tampered payload
        let opts = VerifyWebhookOptions::new(
            r#"{"type":"email.bounced"}"#,
            WebhookHeaders::new(msg_id, &ts, &sig),
            &secret,
        );
        assert!(verify_webhook_signature_at(&opts, now).is_err());

        // Timestamp outside tolerance (past and future)
        let opts =
            VerifyWebhookOptions::new(payload, WebhookHeaders::new(msg_id, &ts, &sig), &secret);
        assert!(verify_webhook_signature_at(&opts, now + 301).is_err());
        assert!(verify_webhook_signature_at(&opts, now - 301).is_err());

        // Non-v1 signature version ignored
        let v2_sig = sig.replace("v1,", "v2,");
        let opts =
            VerifyWebhookOptions::new(payload, WebhookHeaders::new(msg_id, &ts, v2_sig), &secret);
        assert!(verify_webhook_signature_at(&opts, now).is_err());

        // Missing headers or payload
        let opts = VerifyWebhookOptions::new("", WebhookHeaders::new(msg_id, &ts, &sig), &secret);
        assert!(verify_webhook_signature_at(&opts, now).is_err());

        let opts = VerifyWebhookOptions::new(payload, WebhookHeaders::new("", &ts, &sig), &secret);
        assert!(verify_webhook_signature_at(&opts, now).is_err());
    }
}
