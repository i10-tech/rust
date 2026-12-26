//! Contract test verifying every one of the 150 `OpenAPI` operations against
//! HTTP method, path template, query parameter names, and request body field names.
//!
//! Runs completely offline against a local recording server using the embedded
//! `tests/fixtures/openapi_operations.json` manifest (no outside files required).
//! When `I10_OPENAPI_SPEC`, `OPENAPI_SPEC`, or `OPENAPI_SPEC_PATH` is set to an
//! `OpenAPI` YAML/JSON file, an additional test cross-checks the embedded manifest
//! against that file.

#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    clippy::literal_string_with_formatting_args,
    let_underscore_drop
)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Deserialize;
use serde_json::Value;

const FIXTURE_JSON: &str = include_str!("fixtures/openapi_operations.json");

#[derive(Debug, Clone, Deserialize)]
struct OperationSpec {
    method: String,
    path: String,
    query_params: BTreeSet<String>,
    body_fields: BTreeSet<String>,
}

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    path: String,
    query_params: BTreeSet<String>,
    body_fields: BTreeSet<String>,
}

struct RecordingServer {
    base_url: String,
    last: Arc<Mutex<Option<CapturedRequest>>>,
}

impl RecordingServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind recording server");
        let addr = listener.local_addr().expect("recording server addr");
        let last = Arc::new(Mutex::new(None));
        let last_bg = Arc::clone(&last);

        let _handle = thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let captured = read_request_and_reply(stream);
                if let Some(req) = captured {
                    *last_bg.lock().expect("lock recorder") = Some(req);
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            last,
        }
    }

    fn take(&self) -> Option<CapturedRequest> {
        self.last.lock().expect("lock recorder").take()
    }
}

fn read_request_and_reply(mut stream: std::net::TcpStream) -> Option<CapturedRequest> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();

    let mut content_length: usize = 0;
    let mut is_chunked = false;
    let mut content_type = String::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            } else if key == "content-type" {
                content_type = val.to_owned();
            }
        }
    }

    let body_bytes = if is_chunked {
        read_chunked(&mut reader)
    } else if content_length > 0 {
        let mut buf = vec![0u8; content_length];
        let _ = reader.read_exact(&mut buf);
        buf
    } else {
        Vec::new()
    };

    let (path, query_str) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let query_params = parse_query_keys(query_str);
    let body_fields = extract_body_fields(&content_type, &body_bytes);

    let body = "{}";
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();

    Some(CapturedRequest {
        method,
        path: path.to_owned(),
        query_params,
        body_fields,
    })
}

fn read_chunked<R: BufRead>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let hex = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(hex, 16) else {
            break;
        };
        if size == 0 {
            let mut trailer = String::new();
            let _ = reader.read_line(&mut trailer);
            break;
        }
        let mut chunk = vec![0u8; size];
        if reader.read_exact(&mut chunk).is_err() {
            break;
        }
        out.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        let _ = reader.read_exact(&mut crlf);
    }
    out
}

fn parse_query_keys(query: &str) -> BTreeSet<String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').map_or(pair, |(k, _)| k).to_owned())
        .collect()
}

fn extract_body_fields(content_type: &str, bytes: &[u8]) -> BTreeSet<String> {
    let mut fields = BTreeSet::new();
    if bytes.is_empty() {
        return fields;
    }

    if content_type.starts_with("multipart/form-data") {
        let text = String::from_utf8_lossy(bytes);
        for segment in text
            .split("Content-Disposition: form-data; name=\"")
            .skip(1)
        {
            if let Some(name) = segment.split('"').next() {
                let _ = fields.insert(name.to_owned());
            }
        }
        return fields;
    }

    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        match value {
            Value::Object(map) => {
                for key in map.keys() {
                    let _ = fields.insert(key.clone());
                }
            }
            Value::Array(items) => {
                for item in items {
                    if let Value::Object(map) = item {
                        for key in map.keys() {
                            let _ = fields.insert(key.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fields
}

fn path_matches_template(actual: &str, template: &str) -> bool {
    let t_segs: Vec<&str> = template.trim_matches('/').split('/').collect();
    let a_segs: Vec<&str> = actual.trim_matches('/').split('/').collect();
    if t_segs.len() != a_segs.len() {
        return false;
    }
    for (t, a) in t_segs.iter().zip(a_segs.iter()) {
        if t.starts_with('{') && t.ends_with('}') {
            if a.is_empty() {
                return false;
            }
            continue;
        }
        if t != a {
            return false;
        }
    }
    true
}

#[cfg(not(feature = "blocking"))]
#[tokio::test]
async fn all_150_openapi_operations_match_contract() {
    use i10::{
        Config, I10,
        events::EmailEventType,
        list_opts::ListOptions,
        types::{
            AddSuppressionOptions, AutomationStatus, BatchAddSuppressionOptions,
            BatchRemoveSuppressionOptions, BroadcastRecipientEventType, Connection, ContactChanges,
            ContactIdOrEmail, ContactImportColumnMap, ContactImportOnConflict,
            ContactPropertyChanges, CreateApiKeyOptions, CreateAutomationOptions,
            CreateBroadcastOptions, CreateContactImportOptions, CreateContactOptions,
            CreateContactPropertyOptions, CreateDomainClaimOptions, CreateDomainOptions,
            CreateEmailBaseOptions, CreateEventOptions, CreateInboxDraftOptions,
            CreateInboxLabelOptions, CreateInboxOptions, CreateTemplateOptions, CreateTopicOptions,
            CreateWebhookOptions, DelayStepConfig, DomainChanges, EnableForgeOptions,
            ForwardInboxThreadEmailOptions, GetEmailMetricsOptions, GetInboundEmailOptions,
            InboundEmailHtmlFormat, InboxAgentAction, InboxAgentTone, InboxFolder,
            ListInboundEmailsOptions, ListInboxThreadsOptions, ListRecipientsOptions, Metric,
            MetricsGranularity, PropertyType, Region, ReplyInboxThreadEmailOptions,
            SearchInboxThreadsOptions, SecurityCheckId, SendBroadcastOptions, SendEventOptions,
            SendInboxDraftOptions, ShareEmailOptions, Step, StopAutomationOptions,
            SubscriptionType, Tls, TriggerStepConfig, UpdateApiKeyOptions, UpdateAutomationOptions,
            UpdateBroadcastOptions, UpdateContactTopicOptions, UpdateEmailOptions,
            UpdateEventOptions, UpdateInboxAgentOptions, UpdateInboxDraftOptions,
            UpdateInboxLabelOptions, UpdateInboxOptions, UpdateInboxThreadFolder,
            UpdateInboxThreadOptions, UpdateTemplateOptions, UpdateTopicOptions,
            UpdateWebhookOptions, VerifyDomainOptions, VerifyDomainScope, WebhookStatus,
        },
    };

    let manifest: BTreeMap<String, OperationSpec> =
        serde_json::from_str(FIXTURE_JSON).expect("valid openapi_operations.json fixture");
    assert_eq!(manifest.len(), 150, "expected 150 operations in manifest");

    let server = RecordingServer::start();
    let client = I10::with_config(
        Config::builder("i10_contract_test")
            .base_url(server.base_url.parse().unwrap())
            .rate_limit(None)
            .build(),
    );

    let id = "00000000-0000-4000-8000-000000000001";
    let id2 = "00000000-0000-4000-8000-000000000002";
    let id3 = "00000000-0000-4000-8000-000000000003";

    let mut captured: BTreeMap<String, CapturedRequest> = BTreeMap::new();

    macro_rules! probe {
        ($op:literal, $call:expr) => {{
            let _ = $call.await;
            let req = server
                .take()
                .unwrap_or_else(|| panic!("no HTTP request captured for {}", $op));
            assert!(
                captured.insert($op.to_owned(), req).is_none(),
                "duplicate probe for {}",
                $op
            );
        }};
    }

    // Emails (14, including batch, attachments, receiving, metrics)
    probe!(
        "POST /emails",
        client.emails.send(
            CreateEmailBaseOptions::new("a@example.com", ["b@example.com"], "Hi")
                .with_html("<p>Hi</p>")
                .with_text("Hi")
                .with_cc("c@example.com")
                .with_bcc("d@example.com")
                .with_reply("r@example.com")
                .with_scheduled_at("in 1 hour"),
        )
    );
    probe!(
        "GET /emails",
        client.emails.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /emails/{email_id}", client.emails.get(id));
    probe!(
        "PATCH /emails/{email_id}",
        client.emails.update(
            id,
            UpdateEmailOptions::new().with_scheduled_at("in 2 hours")
        )
    );
    probe!("POST /emails/{email_id}/cancel", client.emails.cancel(id));
    probe!(
        "POST /emails/{email_id}/share",
        client
            .emails
            .share(id, ShareEmailOptions::new().with_expires_in("24h"))
    );
    probe!(
        "POST /emails/batch",
        client.batch.send(vec![
            CreateEmailBaseOptions::new("a@example.com", ["b@example.com"], "Hi").with_text("Hi"),
        ])
    );
    probe!(
        "GET /emails/{email_id}/attachments",
        client
            .emails
            .list_attachments(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /emails/{email_id}/attachments/{attachment_id}",
        client.emails.get_attachment(id, id2)
    );
    probe!(
        "GET /emails/receiving",
        client
            .receiving
            .list(ListInboundEmailsOptions::new().with_limit(10))
    );
    probe!(
        "GET /emails/receiving/{email_id}",
        client.receiving.get(
            id,
            GetInboundEmailOptions::default().with_html_format(InboundEmailHtmlFormat::Cid),
        )
    );
    probe!(
        "GET /emails/receiving/{email_id}/attachments",
        client
            .receiving
            .list_attachments(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /emails/receiving/{email_id}/attachments/{attachment_id}",
        client.receiving.get_attachment(id2, id)
    );
    probe!(
        "GET /emails/metrics",
        client.emails.metrics(
            GetEmailMetricsOptions::default()
                .with_start_date("2026-01-01")
                .with_end_date("2026-01-02")
                .with_granularity(MetricsGranularity::Daily)
                .with_metrics([Metric::Sent])
                .with_period_dimension(),
        )
    );

    // Domains (11)
    probe!(
        "POST /domains",
        client.domains.create(
            CreateDomainOptions::new("example.com")
                .with_region(Region::EuCentral1)
                .with_custom_return_path("send"),
        )
    );
    probe!(
        "GET /domains",
        client.domains.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /domains/{domain_id}", client.domains.get(id));
    probe!(
        "PATCH /domains/{domain_id}",
        client.domains.update(
            id,
            DomainChanges::new()
                .with_open_tracking(true)
                .with_click_tracking(true)
                .with_tls(Tls::Enforced),
        )
    );
    probe!("DELETE /domains/{domain_id}", client.domains.delete(id));
    probe!(
        "POST /domains/{domain_id}/verify",
        client.domains.verify(
            id,
            VerifyDomainOptions::new().with_scope([VerifyDomainScope::Forge])
        )
    );
    probe!(
        "POST /domains/{domain_id}/forge",
        client.domains.enable_forge(
            id,
            EnableForgeOptions::new().with_custom_return_path("send")
        )
    );
    probe!(
        "GET /domains/{domain_id}/connect-link",
        client.domains.get_connect_link(id)
    );
    probe!(
        "POST /domains/claim",
        client
            .domains
            .claim(CreateDomainClaimOptions::new("example.com"))
    );
    probe!(
        "GET /domains/{domain_id}/claim",
        client.domains.get_claim(id)
    );
    probe!(
        "POST /domains/{domain_id}/claim/verify",
        client.domains.verify_claim(id)
    );

    // API Keys (4)
    probe!(
        "POST /api-keys",
        client
            .api_keys
            .create(CreateApiKeyOptions::new("Key").with_full_access())
    );
    probe!(
        "GET /api-keys",
        client.api_keys.list(ListOptions::default().with_limit(10))
    );
    probe!(
        "PATCH /api-keys/{api_key_id}",
        client
            .api_keys
            .update(id, UpdateApiKeyOptions::new("Renamed"))
    );
    probe!("DELETE /api-keys/{api_key_id}", client.api_keys.delete(id));

    // OAuth Grants (2)
    probe!(
        "GET /oauth/grants",
        client.oauth.list(ListOptions::default().with_limit(10))
    );
    probe!(
        "DELETE /oauth/grants/{oauth_grant_id}",
        client.oauth.revoke(id)
    );

    // Security Checks (4)
    probe!("GET /security-checks", client.security_checks.list());
    probe!(
        "POST /security-checks/recheck",
        client.security_checks.recheck()
    );
    probe!(
        "GET /security-checks/{security_check_id}",
        client
            .security_checks
            .get(SecurityCheckId::API_KEYS_RECENTLY_USED)
    );
    probe!(
        "GET /security-checks/{security_check_id}/findings",
        client
            .security_checks
            .list_findings(SecurityCheckId::API_KEYS_RECENTLY_USED)
    );

    // Audiences (4 deprecated aliases -> /segments)
    probe!("POST /audiences", client.audiences.create("Audience A"));
    probe!(
        "GET /audiences",
        client.audiences.list(ListOptions::default())
    );
    probe!("GET /audiences/{id}", client.audiences.get(id));
    probe!("DELETE /audiences/{id}", client.audiences.delete(id));

    // Segments (6)
    probe!("POST /segments", client.segments.create("Segment A"));
    probe!(
        "GET /segments",
        client.segments.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /segments/{id}", client.segments.get(id));
    probe!(
        "PATCH /segments/{id}",
        client.segments.update(id, "Renamed")
    );
    probe!("DELETE /segments/{id}", client.segments.delete(id));
    probe!(
        "GET /segments/{id}/contacts",
        client
            .segments
            .list_contacts(id, ListOptions::default().with_limit(10))
    );

    // Contacts (15)
    probe!(
        "POST /contacts",
        client.contacts.create(
            CreateContactOptions::new("ada@example.com")
                .with_first_name("Ada")
                .with_last_name("Lovelace")
                .with_unsubscribed(false),
        )
    );
    probe!(
        "GET /contacts",
        client.contacts.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /contacts/{id}", client.contacts.get(id));
    probe!(
        "PATCH /contacts/{id}",
        client
            .contacts
            .update(id, ContactChanges::new().with_unsubscribed(true))
    );
    probe!("DELETE /contacts/{id}", client.contacts.delete(id));
    probe!(
        "POST /contacts/{contact_id}/segments/{segment_id}",
        client.contacts.add_contact_segment(id, id2)
    );
    probe!(
        "GET /contacts/{contact_id}/segments",
        client
            .contacts
            .list_contact_segment(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "DELETE /contacts/{contact_id}/segments/{segment_id}",
        client.contacts.delete_contact_segment(id, id2)
    );
    probe!(
        "GET /contacts/{contact_id}/topics",
        client
            .contacts
            .get_contact_topics(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "PATCH /contacts/{contact_id}/topics",
        client.contacts.update_contact_topics(
            id,
            vec![UpdateContactTopicOptions::new(id2, SubscriptionType::OptIn)],
        )
    );
    probe!(
        "POST /contact-properties",
        client.contacts.create_property(
            CreateContactPropertyOptions::new("plan", PropertyType::String).with_fallback("free"),
        )
    );
    probe!(
        "GET /contact-properties",
        client
            .contacts
            .list_properties(ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /contact-properties/{id}",
        client.contacts.get_property(id)
    );
    probe!(
        "PATCH /contact-properties/{id}",
        client
            .contacts
            .update_property(id, ContactPropertyChanges::default().with_fallback("pro"))
    );
    probe!(
        "DELETE /contact-properties/{id}",
        client.contacts.delete_property(id)
    );
    {
        let tmp_csv = std::env::temp_dir().join("i10_rust_contract_import.csv");
        std::fs::write(&tmp_csv, b"email\nada@example.com\n").expect("write temp csv");
        let file = std::fs::File::open(&tmp_csv).expect("open temp csv");
        probe!(
            "POST /contacts/imports",
            client.contacts.create_import(
                file,
                CreateContactImportOptions::new()
                    .with_column_map(ContactImportColumnMap::new().with_email("email"))
                    .with_on_conflict(ContactImportOnConflict::Upsert),
            )
        );
        drop(std::fs::remove_file(&tmp_csv));
    }
    probe!(
        "GET /contacts/imports",
        client
            .contacts
            .list_imports(ListOptions::default().with_limit(10))
    );
    probe!("GET /contacts/imports/{id}", client.contacts.get_import(id));

    // Topics (5)
    probe!(
        "POST /topics",
        client
            .topics
            .create(CreateTopicOptions::new("News", SubscriptionType::OptIn))
    );
    probe!(
        "GET /topics",
        client.topics.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /topics/{id}", client.topics.get(id));
    probe!(
        "PATCH /topics/{id}",
        client
            .topics
            .update(id, UpdateTopicOptions::new().with_name("Updated"))
    );
    probe!("DELETE /topics/{id}", client.topics.delete(id));

    // Templates (7)
    probe!(
        "POST /templates",
        client
            .templates
            .create(CreateTemplateOptions::new("Welcome", "<p>Hi</p>").with_alias("welcome"))
    );
    probe!(
        "GET /templates",
        client.templates.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /templates/{id}", client.templates.get(id));
    probe!(
        "PATCH /templates/{id}",
        client
            .templates
            .update(id, UpdateTemplateOptions::new("Welcome", "<p>Updated</p>"))
    );
    probe!("POST /templates/{id}/publish", client.templates.publish(id));
    probe!(
        "POST /templates/{id}/duplicate",
        client.templates.duplicate(id)
    );
    probe!("DELETE /templates/{id}", client.templates.delete(id));

    // Broadcasts (10)
    probe!(
        "POST /broadcasts",
        client.broadcasts.create(
            CreateBroadcastOptions::new(id, "a@example.com", "News")
                .with_html("<p>Hi</p>")
                .with_name("Weekly"),
        )
    );
    probe!(
        "GET /broadcasts",
        client
            .broadcasts
            .list(ListOptions::default().with_limit(10))
    );
    probe!("GET /broadcasts/{id}", client.broadcasts.get(id));
    probe!(
        "PATCH /broadcasts/{id}",
        client.broadcasts.update(
            id,
            UpdateBroadcastOptions::new().with_subject("New Subject")
        )
    );
    probe!("DELETE /broadcasts/{id}", client.broadcasts.delete(id));
    probe!(
        "POST /broadcasts/{id}/send",
        client
            .broadcasts
            .send(SendBroadcastOptions::new(id).with_scheduled_at("in 1 hour"))
    );
    probe!("POST /broadcasts/{id}/cancel", client.broadcasts.cancel(id));
    probe!(
        "POST /broadcasts/{id}/duplicate",
        client.broadcasts.duplicate(id)
    );
    probe!(
        "GET /broadcasts/{id}/recipients",
        client.broadcasts.recipients(
            id,
            ListRecipientsOptions::new(BroadcastRecipientEventType::Sent)
        )
    );
    probe!(
        "GET /broadcasts/{id}/clicked-links",
        client
            .broadcasts
            .clicked_links(id, ListOptions::default().with_limit(10))
    );

    // Webhooks (10)
    probe!(
        "POST /webhooks",
        client.webhooks.create(CreateWebhookOptions::new(
            "https://example.com/hook",
            [EmailEventType::EmailSent],
        ))
    );
    probe!(
        "GET /webhooks",
        client.webhooks.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /webhooks/{webhook_id}", client.webhooks.get(id));
    probe!(
        "PATCH /webhooks/{webhook_id}",
        client.webhooks.update(
            id,
            UpdateWebhookOptions::default()
                .with_endpoint("https://example.com/hook2")
                .with_status(WebhookStatus::Enabled),
        )
    );
    probe!("DELETE /webhooks/{webhook_id}", client.webhooks.delete(id));
    probe!(
        "GET /webhooks/{webhook_id}/events",
        client
            .webhooks
            .list_events(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /webhooks/{webhook_id}/events/{event_id}",
        client.webhooks.get_event(id, id2)
    );
    probe!(
        "POST /webhooks/{webhook_id}/events/{event_id}/replay",
        client.webhooks.replay_event(id, id2)
    );
    probe!(
        "GET /webhooks/{webhook_id}/events/{event_id}/attempts",
        client
            .webhooks
            .list_event_attempts(id, id2, ListOptions::default().with_limit(10))
    );
    probe!(
        "POST /webhooks/{webhook_id}/signing-secret/rotate",
        client.webhooks.rotate_signing_secret(id)
    );

    // Logs (2)
    probe!(
        "GET /logs",
        client.logs.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /logs/{log_id}", client.logs.get(id));

    // Automations (11)
    probe!(
        "POST /automations",
        client.automations.create(CreateAutomationOptions {
            name: "Welcome".to_owned(),
            status: AutomationStatus::Enabled,
            steps: vec![
                Step::Trigger {
                    key: "t".to_owned(),
                    config: TriggerStepConfig {
                        event_name: "user.created".to_owned(),
                    },
                },
                Step::Delay {
                    key: "d".to_owned(),
                    config: DelayStepConfig {
                        duration: "1 minute".to_owned(),
                    },
                },
            ],
            connections: vec![Connection::new("t", "d")],
        })
    );
    probe!(
        "GET /automations",
        client
            .automations
            .list(ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /automations/{automation_id}",
        client.automations.get(id)
    );
    probe!(
        "PATCH /automations/{automation_id}",
        client
            .automations
            .update(id, UpdateAutomationOptions::new().with_name("Updated"))
    );
    probe!(
        "DELETE /automations/{automation_id}",
        client.automations.delete(id)
    );
    probe!(
        "POST /automations/{automation_id}/stop",
        client
            .automations
            .stop_with_options(id, StopAutomationOptions::new().with_drain(true))
    );
    probe!(
        "POST /automations/{automation_id}/duplicate",
        client.automations.duplicate(id)
    );
    probe!(
        "GET /automations/{automation_id}/runs",
        client.automations.list_runs(
            id,
            Some("running".to_owned()),
            ListOptions::default().with_limit(10)
        )
    );
    probe!(
        "GET /automations/{automation_id}/runs/{run_id}",
        client.automations.get_run(id, id2)
    );
    probe!(
        "POST /automations/{automation_id}/runs/{run_id}/cancel",
        client.automations.cancel_run(id, id2)
    );
    probe!(
        "POST /automations/{automation_id}/runs/{run_id}/retry",
        client.automations.retry_run(id, id2)
    );

    // Events (6)
    probe!(
        "POST /events",
        client.events.create(CreateEventOptions {
            name: "user.created".to_owned(),
            schema: serde_json::json!({"plan": "string"}),
        })
    );
    probe!(
        "POST /events/send",
        client.events.send(SendEventOptions {
            event: "user.created".to_owned(),
            contact_id_or_email: ContactIdOrEmail::Email("ada@example.com".to_owned()),
            payload: serde_json::json!({"plan": "pro"}),
        })
    );
    probe!(
        "GET /events",
        client.events.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /events/{identifier}", client.events.get(id));
    probe!(
        "PATCH /events/{identifier}",
        client.events.update(
            id,
            UpdateEventOptions {
                schema: serde_json::json!({})
            }
        )
    );
    probe!("DELETE /events/{identifier}", client.events.delete(id));

    // Suppressions (6)
    probe!(
        "POST /suppressions",
        client
            .suppressions
            .add(AddSuppressionOptions::new().with_email("ada@example.com"))
    );
    probe!(
        "GET /suppressions",
        client
            .suppressions
            .list(ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /suppressions/{suppression}",
        client.suppressions.get(id)
    );
    probe!(
        "DELETE /suppressions/{suppression}",
        client.suppressions.remove(id)
    );
    probe!(
        "POST /suppressions/batch/add",
        client
            .suppressions
            .batch_add(BatchAddSuppressionOptions::from(vec!["ada@example.com"]))
    );
    probe!(
        "POST /suppressions/batch/remove",
        client
            .suppressions
            .batch_remove(BatchRemoveSuppressionOptions::new().add_ids([id]))
    );

    // Usage (1)
    probe!("GET /usage", client.usage.get());

    // Inboxes (29)
    probe!(
        "POST /inboxes",
        client
            .inboxes
            .create(CreateInboxOptions::new("support@example.com").with_name("Support"))
    );
    probe!(
        "GET /inboxes",
        client.inboxes.list(ListOptions::default().with_limit(10))
    );
    probe!("GET /inboxes/{inbox_id}", client.inboxes.get(id));
    probe!(
        "PATCH /inboxes/{inbox_id}",
        client
            .inboxes
            .update(id, UpdateInboxOptions::new().with_name("Help"))
    );
    probe!("DELETE /inboxes/{inbox_id}", client.inboxes.delete(id));
    probe!(
        "GET /inboxes/{inbox_id}/agent",
        client.inboxes.get_agent(id)
    );
    probe!(
        "PATCH /inboxes/{inbox_id}/agent",
        client.inboxes.update_agent(
            id,
            UpdateInboxAgentOptions::new()
                .with_instructions("Be concise.")
                .with_tone(InboxAgentTone::ConciseProfessional)
                .with_actions([InboxAgentAction::DraftReply]),
        )
    );
    probe!(
        "GET /inboxes/{inbox_id}/labels",
        client.inboxes.list_labels(id)
    );
    probe!(
        "POST /inboxes/{inbox_id}/labels",
        client.inboxes.create_label(
            id,
            CreateInboxLabelOptions::new("VIP").with_color("#0000ff")
        )
    );
    probe!(
        "PATCH /inboxes/{inbox_id}/labels/{label_id}",
        client.inboxes.update_label(
            id,
            id2,
            UpdateInboxLabelOptions::new().with_name("Priority")
        )
    );
    probe!(
        "DELETE /inboxes/{inbox_id}/labels/{label_id}",
        client.inboxes.delete_label(id, id2)
    );
    probe!(
        "GET /inboxes/{inbox_id}/threads",
        client.inboxes.list_threads(
            id,
            ListInboxThreadsOptions::new().with_folders([InboxFolder::Inbox]),
            ListOptions::default().with_limit(10),
        )
    );
    probe!(
        "GET /inboxes/{inbox_id}/threads/search",
        client.inboxes.search_threads(
            id,
            SearchInboxThreadsOptions::new().with_query("invoice"),
            ListOptions::default().with_limit(10),
        )
    );
    probe!(
        "GET /inboxes/{inbox_id}/threads/{thread_id}",
        client.inboxes.get_thread(id, id2)
    );
    probe!(
        "PATCH /inboxes/{inbox_id}/threads/{thread_id}",
        client.inboxes.update_thread(
            id,
            id2,
            UpdateInboxThreadOptions::new()
                .with_folder(UpdateInboxThreadFolder::Archive)
                .with_read(true),
        )
    );
    probe!(
        "DELETE /inboxes/{inbox_id}/threads/{thread_id}",
        client.inboxes.delete_thread(id, id2)
    );
    probe!(
        "POST /inboxes/{inbox_id}/threads/{thread_id}/labels",
        client.inboxes.add_thread_labels(id, id2, &[id3])
    );
    probe!(
        "PUT /inboxes/{inbox_id}/threads/{thread_id}/labels",
        client.inboxes.set_thread_labels(id, id2, &[id3])
    );
    probe!(
        "DELETE /inboxes/{inbox_id}/threads/{thread_id}/labels/{label_id}",
        client.inboxes.remove_thread_label(id, id2, id3)
    );
    probe!(
        "GET /inboxes/{inbox_id}/threads/{thread_id}/emails",
        client
            .inboxes
            .list_thread_emails(id, id2, ListOptions::default().with_limit(10))
    );
    probe!(
        "GET /inboxes/{inbox_id}/threads/{thread_id}/emails/{email_id}",
        client.inboxes.get_thread_email(id, id2, id3)
    );
    probe!(
        "POST /inboxes/{inbox_id}/threads/{thread_id}/emails/{email_id}/reply",
        client.inboxes.reply_thread_email(
            id,
            id2,
            id3,
            ReplyInboxThreadEmailOptions::new().with_text("Thanks!"),
        )
    );
    probe!(
        "POST /inboxes/{inbox_id}/threads/{thread_id}/emails/{email_id}/forward",
        client.inboxes.forward_thread_email(
            id,
            id2,
            id3,
            ForwardInboxThreadEmailOptions::new(["b@example.com"]).with_text("FYI"),
        )
    );
    probe!(
        "GET /inboxes/{inbox_id}/drafts",
        client
            .inboxes
            .list_drafts(id, ListOptions::default().with_limit(10))
    );
    probe!(
        "POST /inboxes/{inbox_id}/drafts",
        client.inboxes.create_draft(
            id,
            CreateInboxDraftOptions::new()
                .with_to(["b@example.com"])
                .with_subject("Draft")
                .with_text("Hello"),
        )
    );
    probe!(
        "GET /inboxes/{inbox_id}/drafts/{draft_id}",
        client.inboxes.get_draft(id, id2)
    );
    probe!(
        "PATCH /inboxes/{inbox_id}/drafts/{draft_id}",
        client.inboxes.update_draft(
            id,
            id2,
            UpdateInboxDraftOptions::new().with_subject("Updated")
        )
    );
    probe!(
        "DELETE /inboxes/{inbox_id}/drafts/{draft_id}",
        client.inboxes.delete_draft(id, id2)
    );
    probe!(
        "POST /inboxes/{inbox_id}/drafts/{draft_id}/send",
        client
            .inboxes
            .send_draft(id, id2, SendInboxDraftOptions::new())
    );

    // Verify exact 150/150 coverage.
    let manifest_keys: BTreeSet<String> = manifest.keys().cloned().collect();
    let captured_keys: BTreeSet<String> = captured.keys().cloned().collect();
    let missing: Vec<&String> = manifest_keys.difference(&captured_keys).collect();
    let extra: Vec<&String> = captured_keys.difference(&manifest_keys).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "OpenAPI coverage mismatch:\n  missing: {missing:?}\n  extra: {extra:?}"
    );

    // Verify HTTP method, path template, query params, and body fields for all 150 operations.
    let mut mismatches = Vec::new();
    for (op_key, spec) in &manifest {
        let got = &captured[op_key];

        if got.method != spec.method {
            mismatches.push(format!(
                "{op_key}: expected method {}, got {}",
                spec.method, got.method
            ));
        }

        // Deprecated /audiences endpoints intentionally delegate to /segments.
        let expected_template = if spec.path.starts_with("/audiences") {
            spec.path.replacen("/audiences", "/segments", 1)
        } else {
            spec.path.clone()
        };

        if !path_matches_template(&got.path, &expected_template) {
            mismatches.push(format!(
                "{op_key}: path {:?} does not match template {:?}",
                got.path, expected_template
            ));
        }

        let unexpected_query: Vec<&String> =
            got.query_params.difference(&spec.query_params).collect();
        if !unexpected_query.is_empty() {
            mismatches.push(format!(
                "{op_key}: unexpected query params {unexpected_query:?} (allowed: {:?})",
                spec.query_params
            ));
        }

        let unexpected_body: Vec<&String> = got.body_fields.difference(&spec.body_fields).collect();
        if !unexpected_body.is_empty() {
            mismatches.push(format!(
                "{op_key}: unexpected body fields {unexpected_body:?} (allowed: {:?})",
                spec.body_fields
            ));
        }
    }

    assert!(
        mismatches.is_empty(),
        "OpenAPI contract mismatches ({}):\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );

    // Explicitly verify path ID is NOT leaked into POST /broadcasts/{id}/send body.
    assert!(
        !captured["POST /broadcasts/{id}/send"]
            .body_fields
            .contains("broadcast_id"),
        "broadcast_id must not be sent in the JSON body"
    );
}

#[cfg(feature = "blocking")]
#[test]
fn blocking_client_matches_contract_for_core_operations() {
    use i10::{
        Config, I10,
        list_opts::ListOptions,
        types::{CreateEmailBaseOptions, SecurityCheckId, SendBroadcastOptions},
    };

    let manifest: BTreeMap<String, OperationSpec> =
        serde_json::from_str(FIXTURE_JSON).expect("valid openapi_operations.json fixture");

    let server = RecordingServer::start();
    let client = I10::with_config(
        Config::builder("i10_blocking_test")
            .base_url(server.base_url.parse().unwrap())
            .build(),
    );

    let _ = client.emails.send(
        CreateEmailBaseOptions::new("a@example.com", ["b@example.com"], "Hi").with_text("Hi"),
    );
    let req = server.take().expect("captured email send");
    let spec = &manifest["POST /emails"];
    assert_eq!(req.method, spec.method);
    assert!(path_matches_template(&req.path, &spec.path));
    assert!(req.query_params.is_subset(&spec.query_params));
    assert!(req.body_fields.is_subset(&spec.body_fields));

    let _ = client.emails.list(ListOptions::default().with_limit(5));
    let req = server.take().expect("captured email list");
    let spec = &manifest["GET /emails"];
    assert_eq!(req.method, spec.method);
    assert!(path_matches_template(&req.path, &spec.path));
    assert!(req.query_params.contains("limit"));
    assert!(req.query_params.is_subset(&spec.query_params));

    let _ = client
        .broadcasts
        .send(SendBroadcastOptions::new("bc_1").with_scheduled_at("in 1 hour"));
    let req = server.take().expect("captured broadcast send");
    let spec = &manifest["POST /broadcasts/{id}/send"];
    assert_eq!(req.method, spec.method);
    assert!(path_matches_template(&req.path, &spec.path));
    assert!(!req.body_fields.contains("broadcast_id"));
    assert!(req.body_fields.contains("scheduled_at"));
    assert!(req.body_fields.is_subset(&spec.body_fields));

    let _ = client
        .security_checks
        .get(SecurityCheckId::API_KEYS_RECENTLY_USED);
    let req = server.take().expect("captured security check get");
    let spec = &manifest["GET /security-checks/{security_check_id}"];
    assert_eq!(req.method, spec.method);
    assert!(path_matches_template(&req.path, &spec.path));
}

#[test]
fn cross_checks_external_openapi_spec_when_env_set() {
    let spec_path = std::env::var("I10_OPENAPI_SPEC")
        .or_else(|_| std::env::var("OPENAPI_SPEC"))
        .or_else(|_| std::env::var("OPENAPI_SPEC_PATH"));

    let Ok(spec_path) = spec_path else {
        return;
    };
    if spec_path.is_empty() {
        return;
    }

    let raw = std::fs::read_to_string(&spec_path)
        .unwrap_or_else(|e| panic!("failed to read external OpenAPI spec {spec_path}: {e}"));

    let doc: Value = if std::path::Path::new(&spec_path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        serde_json::from_str(&raw).expect("parse OpenAPI JSON")
    } else {
        serde_yaml::from_str(&raw).expect("parse OpenAPI YAML")
    };

    let manifest: BTreeMap<String, OperationSpec> =
        serde_json::from_str(FIXTURE_JSON).expect("parse fixture");

    let external_ops = parse_openapi_operations(&doc);

    let ext_keys: BTreeSet<&String> = external_ops.keys().collect();
    let man_keys: BTreeSet<&String> = manifest.keys().collect();
    let missing: Vec<&&String> = ext_keys.difference(&man_keys).collect();
    let extra: Vec<&&String> = man_keys.difference(&ext_keys).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "External spec {spec_path} operation list differs from fixture:\n  missing in fixture: {missing:?}\n  extra in fixture: {extra:?}"
    );

    for (key, ext_spec) in &external_ops {
        let fix_spec = &manifest[key];
        assert_eq!(
            fix_spec.query_params, ext_spec.query_params,
            "query params differ from {spec_path} for {key}"
        );
        assert_eq!(
            fix_spec.body_fields, ext_spec.body_fields,
            "body fields differ from {spec_path} for {key}"
        );
    }
}

fn resolve_ref<'a>(doc: &'a Value, r: &str) -> Option<&'a Value> {
    let pointer = r.strip_prefix('#')?;
    doc.pointer(pointer)
}

fn collect_schema_props(
    doc: &Value,
    schema: &Value,
    out: &mut BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) {
    let Some(obj) = schema.as_object() else {
        return;
    };
    if let Some(ref_str) = obj.get("$ref").and_then(Value::as_str) {
        if !seen.insert(ref_str.to_owned()) {
            return;
        }
        if let Some(target) = resolve_ref(doc, ref_str) {
            collect_schema_props(doc, target, out, seen);
        }
        return;
    }
    for kw in ["allOf", "oneOf", "anyOf"] {
        if let Some(arr) = obj.get(kw).and_then(Value::as_array) {
            for sub in arr {
                collect_schema_props(doc, sub, out, seen);
            }
        }
    }
    if let Some(props) = obj.get("properties").and_then(Value::as_object) {
        for name in props.keys() {
            let _ = out.insert(name.clone());
        }
    }
    if let Some(items) = obj.get("items") {
        collect_schema_props(doc, items, out, seen);
    }
}

fn parse_openapi_operations(doc: &Value) -> BTreeMap<String, OperationSpec> {
    let mut ops = BTreeMap::new();
    let Some(paths) = doc.get("paths").and_then(Value::as_object) else {
        return ops;
    };

    for (path, methods_val) in paths {
        let Some(methods) = methods_val.as_object() else {
            continue;
        };
        let path_params = methods
            .get("parameters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        for (method, op_val) in methods {
            let m = method.to_ascii_uppercase();
            if !matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
                continue;
            }
            let Some(op) = op_val.as_object() else {
                continue;
            };

            let mut query_params = BTreeSet::new();
            let op_params = op
                .get("parameters")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for param in path_params.iter().chain(op_params.iter()) {
                let resolved = param
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|r| resolve_ref(doc, r))
                    .unwrap_or(param);
                if resolved.get("in").and_then(Value::as_str) == Some("query")
                    && let Some(name) = resolved.get("name").and_then(Value::as_str)
                {
                    let _ = query_params.insert(name.to_owned());
                }
            }

            let mut body_fields = BTreeSet::new();
            if let Some(rb) = op.get("requestBody") {
                let resolved_rb = rb
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|r| resolve_ref(doc, r))
                    .unwrap_or(rb);
                if let Some(content) = resolved_rb.get("content").and_then(Value::as_object) {
                    for media in content.values() {
                        if let Some(schema) = media.get("schema") {
                            let mut seen = BTreeSet::new();
                            collect_schema_props(doc, schema, &mut body_fields, &mut seen);
                        }
                    }
                }
            }

            let key = format!("{m} {path}");
            let _ = ops.insert(
                key,
                OperationSpec {
                    method: m,
                    path: path.clone(),
                    query_params,
                    body_fields,
                },
            );
        }
    }

    ops
}
