//! Local in-process HTTP mock server used by unit/integration tests so that no
//! test ever calls a real server.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    clippy::significant_drop_tightening,
    clippy::option_if_let_else,
    let_underscore_drop
)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

#[derive(Default)]
struct MockState {
    seq: u64,
    api_keys: Vec<Value>,
    segments: Vec<Value>,
    contacts: Vec<Value>,
    contact_topics: HashMap<String, Vec<Value>>,
    contact_segments: HashMap<String, Vec<String>>,
    contact_properties: Vec<Value>,
    contact_imports: Vec<Value>,
    domains: Vec<Value>,
    emails: Vec<Value>,
    email_attachments: HashMap<String, Vec<Value>>,
    templates: Vec<Value>,
    topics: Vec<Value>,
    broadcasts: Vec<Value>,
    webhooks: Vec<Value>,
    suppressions: Vec<Value>,
    events: Vec<Value>,
    automations: Vec<Value>,
    automation_runs: HashMap<String, Vec<Value>>,
    logs: Vec<Value>,
}

impl MockState {
    fn seeded() -> Self {
        let mut s = Self::default();
        // Pre-seed one default segment so `segments::test::all` sees `len > 1` after creating one.
        s.segments.push(json!({
            "id": "00000000-0000-4000-8000-000000000010",
            "name": "General",
            "created_at": "2026-01-01 00:00:00+00"
        }));
        // Pre-seed 4 emails so `emails::list_emails` with limit=3 sees 3 items and has_more=true.
        for i in 1..=4 {
            s.emails.push(json!({
                "object": "email",
                "id": format!("00000000-0000-4000-8000-00000000010{i}"),
                "to": ["delivered@example.com"],
                "from": "Acme <onboarding@example.com>",
                "created_at": "2026-01-01 00:00:00+00",
                "subject": format!("Seed email {i}"),
                "html": "<p>Seed</p>",
                "text": "Seed",
                "bcc": null,
                "cc": null,
                "reply_to": null,
                "last_event": "delivered",
                "scheduled_at": null
            }));
        }
        // Pre-seed one log entry so `logs::test::all` can list and fetch it.
        s.logs.push(json!({
            "object": "log",
            "id": "00000000-0000-4000-8000-000000000201",
            "created_at": "2026-01-01 00:00:00+00",
            "endpoint": "/emails",
            "method": "POST",
            "response_status": 200,
            "user_agent": "i10-rust/0.1.0",
            "request_body": null,
            "response_body": null
        }));
        s
    }

    fn next_id(&mut self) -> String {
        self.seq += 1;
        format!("00000000-0000-4000-8000-{:012}", self.seq)
    }
}

#[allow(clippy::redundant_pub_crate)]
pub(crate) fn start_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("mock server addr");
    let state = Arc::new(Mutex::new(MockState::seeded()));

    let _handle = thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let state = Arc::clone(&state);
            let _worker = thread::spawn(move || {
                handle_connection(stream, &state);
            });
        }
    });

    format!("http://{addr}")
}

fn handle_connection(mut stream: std::net::TcpStream, state: &Arc<Mutex<MockState>>) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();

    let mut headers = HashMap::new();
    let mut content_length: usize = 0;
    let mut is_chunked = false;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
            let _ = headers.insert(key, val);
        }
    }

    let body_bytes = if is_chunked {
        read_chunked_body(&mut reader)
    } else if content_length > 0 {
        let mut buf = vec![0u8; content_length];
        let _ = reader.read_exact(&mut buf);
        buf
    } else {
        Vec::new()
    };

    let (path, query_str) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let query = parse_query(query_str);
    let body_json: Value = serde_json::from_slice(&body_bytes).unwrap_or(Value::Null);

    let (status, resp_body) = {
        let mut guard = state.lock().expect("lock mock state");
        route(&mut guard, &method, path, &query, &headers, &body_json)
    };

    let resp_str = resp_body.to_string();
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        _ => "Error",
    };

    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{resp_str}",
        resp_str.len()
    );
    let _ = stream.flush();
}

fn read_chunked_body<R: BufRead>(reader: &mut R) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        if reader.read_line(&mut size_line).unwrap_or(0) == 0 {
            break;
        }
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_hex, 16) else {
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

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            let _ = map.insert(k.to_owned(), v.to_owned());
        }
    }
    map
}

fn err_resp(status: u16, name: &str, message: &str) -> (u16, Value) {
    (
        status,
        json!({
            "statusCode": status,
            "name": name,
            "message": message
        }),
    )
}

fn decode_seg(s: &str) -> String {
    urlencoding::decode(s).map_or_else(|_| s.to_owned(), std::borrow::Cow::into_owned)
}

fn route(
    s: &mut MockState,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    headers: &HashMap<String, String>,
    body: &Value,
) -> (u16, Value) {
    let segs: Vec<&str> = path
        .trim_matches('/')
        .split('/')
        .filter(|x| !x.is_empty())
        .collect();

    match (method, segs.as_slice()) {
        // ---- API Keys ----
        ("POST", ["api-keys"]) => {
            let id = s.next_id();
            let name = body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("key")
                .to_owned();
            s.api_keys.push(json!({
                "id": id,
                "name": name,
                "created_at": "2026-01-01 00:00:00+00"
            }));
            (201, json!({ "id": id, "token": "i10_live_mock_token" }))
        }
        ("GET", ["api-keys"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.api_keys }),
        ),
        ("PATCH", ["api-keys", id]) => {
            if let Some(k) = s.api_keys.iter_mut().find(|k| k["id"] == *id)
                && let Some(name) = body.get("name").and_then(Value::as_str)
            {
                k["name"] = json!(name);
            }
            (200, json!({ "object": "api_key", "id": id }))
        }
        ("DELETE", ["api-keys", id]) => {
            s.api_keys.retain(|k| k["id"] != *id);
            (
                200,
                json!({ "object": "api_key", "id": id, "deleted": true }),
            )
        }

        // ---- Emails & Batch ----
        ("POST", ["emails"]) => {
            let id = s.next_id();
            let scheduled_at = body.get("scheduled_at").cloned().unwrap_or(Value::Null);
            let last_event = if scheduled_at.is_string() {
                "scheduled"
            } else {
                "delivered"
            };
            let to = body.get("to").cloned().unwrap_or_else(|| json!([]));
            let from = body
                .get("from")
                .cloned()
                .unwrap_or_else(|| json!("onboarding@example.com"));
            let subject = body.get("subject").cloned().unwrap_or_else(|| json!(""));
            let html = body.get("html").cloned().unwrap_or(Value::Null);
            let text = body.get("text").cloned().unwrap_or(Value::Null);

            if let Some(atts) = body.get("attachments").and_then(Value::as_array) {
                let mut stored = Vec::new();
                for att in atts {
                    let att_id = s.next_id();
                    stored.push(json!({
                        "object": "attachment",
                        "id": att_id,
                        "filename": att.get("filename").and_then(Value::as_str).unwrap_or("file.bin"),
                        "size": 128,
                        "content_type": att.get("content_type").and_then(Value::as_str).unwrap_or("application/octet-stream"),
                        "content_disposition": "attachment",
                        "content_id": att.get("content_id").cloned().unwrap_or(Value::Null),
                        "download_url": "https://cdn.i10.tech/attachments/file.bin",
                        "expires_at": "2026-12-31T00:00:00Z"
                    }));
                }
                let _ = s.email_attachments.insert(id.clone(), stored);
            }

            s.emails.push(json!({
                "object": "email",
                "id": id,
                "to": to,
                "from": from,
                "created_at": "2026-01-01 00:00:00+00",
                "subject": subject,
                "html": html,
                "text": text,
                "bcc": body.get("bcc").cloned().unwrap_or(Value::Null),
                "cc": body.get("cc").cloned().unwrap_or(Value::Null),
                "reply_to": body.get("reply_to").cloned().unwrap_or(Value::Null),
                "last_event": last_event,
                "scheduled_at": scheduled_at
            }));
            (200, json!({ "id": id }))
        }
        ("GET", ["emails"]) => {
            let limit = query
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(s.emails.len());
            let has_more = s.emails.len() > limit;
            let data: Vec<Value> = s.emails.iter().take(limit).cloned().collect();
            (
                200,
                json!({ "object": "list", "has_more": has_more, "data": data }),
            )
        }
        ("GET", ["emails", id]) => match s.emails.iter().find(|e| e["id"] == *id) {
            Some(email) => (200, email.clone()),
            None => err_resp(404, "not_found", "Email not found"),
        },
        ("PATCH", ["emails", id]) => {
            if let Some(email) = s.emails.iter_mut().find(|e| e["id"] == *id) {
                if let Some(sched) = body.get("scheduled_at") {
                    email["scheduled_at"] = sched.clone();
                    email["last_event"] = json!("scheduled");
                }
                (200, json!({ "object": "email", "id": id }))
            } else {
                err_resp(404, "not_found", "Email not found")
            }
        }
        ("POST", ["emails", id, "cancel"]) => {
            if let Some(email) = s.emails.iter_mut().find(|e| e["id"] == *id) {
                email["last_event"] = json!("canceled");
                (200, json!({ "object": "email", "id": id }))
            } else {
                err_resp(404, "not_found", "Email not found")
            }
        }
        ("POST", ["emails", id, "share"]) => {
            if !s.emails.iter().any(|e| e["id"] == *id) {
                return err_resp(404, "not_found", "Email not found");
            }
            if let Some(exp) = body.get("expires_in").and_then(Value::as_str)
                && !matches!(exp, "10m" | "1h" | "24h" | "1d" | "7d")
            {
                return err_resp(422, "validation_error", "Invalid expires_in duration");
            }
            (
                200,
                json!({
                    "object": "email_share",
                    "id": id,
                    "url": format!("https://share.i10.tech/{id}")
                }),
            )
        }
        ("GET", ["emails", id, "attachments"]) => {
            let atts = s.email_attachments.get(*id).cloned().unwrap_or_default();
            (
                200,
                json!({ "object": "list", "has_more": false, "data": atts }),
            )
        }
        ("GET", ["emails", id, "attachments", att_id]) => {
            if let Some(att) = s
                .email_attachments
                .get(*id)
                .and_then(|list| list.iter().find(|a| a["id"] == *att_id))
            {
                (200, att.clone())
            } else {
                err_resp(404, "not_found", "Attachment not found")
            }
        }
        ("POST", ["emails", "batch"]) => {
            let mode = headers
                .get("x-batch-validation")
                .map_or("strict", String::as_str);
            let items = body.as_array().cloned().unwrap_or_default();
            let has_unverified_recipient = items.iter().any(|item| {
                item.get("to").and_then(Value::as_array).is_some_and(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .any(|addr| !addr.ends_with("@example.com"))
                })
            });
            if mode == "strict" && has_unverified_recipient {
                return err_resp(
                    422,
                    "validation_error",
                    "Recipient not allowed in strict mode",
                );
            }
            let mut data = Vec::new();
            for item in &items {
                let id = s.next_id();
                let failed = item.get("to").and_then(Value::as_array).is_some_and(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .any(|addr| !addr.ends_with("@example.com"))
                });
                s.emails.push(json!({
                    "object": "email",
                    "id": id,
                    "to": item.get("to").cloned().unwrap_or_else(|| json!([])),
                    "from": item.get("from").cloned().unwrap_or_else(|| json!("onboarding@example.com")),
                    "created_at": "2026-01-01 00:00:00+00",
                    "subject": item.get("subject").cloned().unwrap_or_else(|| json!("")),
                    "html": item.get("html").cloned().unwrap_or(Value::Null),
                    "text": item.get("text").cloned().unwrap_or(Value::Null),
                    "bcc": null,
                    "cc": null,
                    "reply_to": null,
                    "last_event": if failed { "failed" } else { "delivered" },
                    "scheduled_at": null
                }));
                data.push(json!({ "id": id }));
            }
            if mode == "permissive" {
                (200, json!({ "data": data, "errors": [] }))
            } else {
                (200, json!({ "data": data }))
            }
        }

        // ---- Segments ----
        ("POST", ["segments"]) => {
            let id = s.next_id();
            let name = body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("segment")
                .to_owned();
            s.segments.push(json!({
                "id": id,
                "name": name,
                "created_at": "2026-01-01 00:00:00+00"
            }));
            (201, json!({ "object": "segment", "id": id, "name": name }))
        }
        ("GET", ["segments"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.segments }),
        ),
        ("GET", ["segments", id]) => match s.segments.iter().find(|seg| seg["id"] == *id) {
            Some(seg) => (200, seg.clone()),
            None => err_resp(404, "not_found", "Segment not found"),
        },
        ("PATCH", ["segments", id]) => {
            if let Some(seg) = s.segments.iter_mut().find(|seg| seg["id"] == *id)
                && let Some(name) = body.get("name").and_then(Value::as_str)
            {
                seg["name"] = json!(name);
            }
            (200, json!({ "object": "segment", "id": id }))
        }
        ("DELETE", ["segments", id]) => {
            s.segments.retain(|seg| seg["id"] != *id);
            (
                200,
                json!({ "object": "segment", "id": id, "deleted": true }),
            )
        }
        ("GET", ["segments", id, "contacts"]) => {
            let members: Vec<Value> = s
                .contacts
                .iter()
                .filter(|c| {
                    let cid = c["id"].as_str().unwrap_or("");
                    s.contact_segments
                        .get(cid)
                        .is_some_and(|segs| segs.iter().any(|x| x == *id))
                })
                .cloned()
                .collect();
            (
                200,
                json!({ "object": "list", "has_more": false, "data": members }),
            )
        }

        // ---- Contacts, Properties, Imports, Contact Segments & Topics ----
        ("POST", ["contacts"]) => {
            let id = s.next_id();
            let email = body
                .get("email")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let mut props_map = serde_json::Map::new();
            if let Some(obj) = body.get("properties").and_then(Value::as_object) {
                for (k, v) in obj {
                    let _ = props_map.insert(k.clone(), json!({ "type": "string", "value": v }));
                }
            }
            let props_val = if props_map.is_empty() {
                Value::Null
            } else {
                Value::Object(props_map)
            };
            s.contacts.push(json!({
                "object": "contact",
                "id": id,
                "email": email,
                "first_name": body.get("first_name").cloned().unwrap_or(Value::Null),
                "last_name": body.get("last_name").cloned().unwrap_or(Value::Null),
                "created_at": "2026-01-01 00:00:00+00",
                "unsubscribed": body.get("unsubscribed").and_then(Value::as_bool).unwrap_or(false),
                "properties": props_val
            }));
            (201, json!({ "object": "contact", "id": id }))
        }
        ("GET", ["contacts"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.contacts }),
        ),
        ("POST", ["contacts", "imports"]) => {
            let id = s.next_id();
            // Simulate creating the imported contact and property expected by `contacts::contact_import`.
            let contact_id = s.next_id();
            s.contacts.push(json!({
                "object": "contact",
                "id": contact_id,
                "email": "onboarding@example.com",
                "first_name": "John",
                "last_name": "Onboarding",
                "created_at": "2026-01-01 00:00:00+00",
                "unsubscribed": false,
                "properties": { "plan": { "type": "string", "value": "El Plan" } }
            }));
            let prop_id = s.next_id();
            s.contact_properties.push(json!({
                "object": "contact_property",
                "id": prop_id,
                "key": "plan",
                "type": "string",
                "fallback_value": null,
                "created_at": "2026-01-01 00:00:00+00"
            }));
            let imp = json!({
                "object": "contact_import",
                "id": id,
                "status": "completed",
                "counts": { "total": 1, "created": 1, "updated": 0, "skipped": 0, "failed": 0 },
                "error_message": null,
                "created_at": "2026-01-01 00:00:00+00",
                "completed_at": "2026-01-01 00:00:01+00"
            });
            s.contact_imports.push(imp);
            (201, json!({ "object": "contact_import", "id": id }))
        }
        ("GET", ["contacts", "imports"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.contact_imports }),
        ),
        ("GET", ["contacts", "imports", id]) => {
            match s.contact_imports.iter().find(|i| i["id"] == *id) {
                Some(imp) => (200, imp.clone()),
                None => err_resp(404, "not_found", "Contact import not found"),
            }
        }
        ("GET", ["contacts", id_or_email]) => {
            let key = decode_seg(id_or_email);
            match s
                .contacts
                .iter()
                .find(|c| c["id"] == key || c["email"] == key)
            {
                Some(c) => (200, c.clone()),
                None => err_resp(404, "not_found", "Contact not found"),
            }
        }
        ("PATCH", ["contacts", id_or_email]) => {
            let key = decode_seg(id_or_email);
            if let Some(c) = s
                .contacts
                .iter_mut()
                .find(|c| c["id"] == key || c["email"] == key)
            {
                if let Some(u) = body.get("unsubscribed") {
                    c["unsubscribed"] = u.clone();
                }
                if let Some(fnm) = body.get("first_name") {
                    c["first_name"] = fnm.clone();
                }
                if let Some(lnm) = body.get("last_name") {
                    c["last_name"] = lnm.clone();
                }
                if let Some(props) = body.get("properties").and_then(Value::as_object) {
                    let mut map = c
                        .get("properties")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    for (k, v) in props {
                        let _ = map.insert(k.clone(), json!({ "type": "string", "value": v }));
                    }
                    c["properties"] = Value::Object(map);
                }
                (200, json!({ "object": "contact", "id": c["id"] }))
            } else {
                err_resp(404, "not_found", "Contact not found")
            }
        }
        ("DELETE", ["contacts", id_or_email]) => {
            let key = decode_seg(id_or_email);
            s.contacts.retain(|c| c["id"] != key && c["email"] != key);
            (
                200,
                json!({ "object": "contact", "contact": key, "deleted": true }),
            )
        }
        ("GET", ["contacts", cid, "topics"]) => {
            let cid = decode_seg(cid);
            let topics = s.contact_topics.get(&cid).cloned().unwrap_or_default();
            (
                200,
                json!({ "object": "list", "has_more": false, "data": topics }),
            )
        }
        ("PATCH", ["contacts", cid, "topics"]) => {
            let cid = decode_seg(cid);
            let items = body.as_array().cloned().unwrap_or_default();
            let stored: Vec<Value> = items
                .iter()
                .map(|t| {
                    json!({
                        "id": t["id"],
                        "name": "Topic",
                        "description": null,
                        "subscription": t["subscription"],
                        "created_at": "2026-01-01 00:00:00+00"
                    })
                })
                .collect();
            let _ = s.contact_topics.insert(cid.clone(), stored);
            (200, json!({ "id": cid }))
        }
        ("POST", ["contacts", cid, "segments", sid]) => {
            let cid = decode_seg(cid);
            s.contact_segments
                .entry(cid)
                .or_default()
                .push((*sid).to_owned());
            (200, json!({ "id": sid }))
        }
        ("GET", ["contacts", cid, "segments"]) => {
            let cid = decode_seg(cid);
            let ids = s.contact_segments.get(&cid).cloned().unwrap_or_default();
            let segs: Vec<Value> = s
                .segments
                .iter()
                .filter(|seg| ids.iter().any(|x| seg["id"] == *x))
                .cloned()
                .collect();
            (
                200,
                json!({ "object": "list", "has_more": false, "data": segs }),
            )
        }
        ("DELETE", ["contacts", cid, "segments", sid]) => {
            let cid = decode_seg(cid);
            if let Some(list) = s.contact_segments.get_mut(&cid) {
                list.retain(|x| x != *sid);
            }
            (200, json!({ "id": sid, "deleted": true }))
        }

        // ---- Contact Properties ----
        ("POST", ["contact-properties"]) => {
            let id = s.next_id();
            s.contact_properties.push(json!({
                "object": "contact_property",
                "id": id,
                "key": body.get("key").cloned().unwrap_or_else(|| json!("key")),
                "type": body.get("type").cloned().unwrap_or_else(|| json!("string")),
                "fallback_value": body.get("fallback_value").cloned().unwrap_or(Value::Null),
                "created_at": "2026-01-01 00:00:00+00"
            }));
            (201, json!({ "object": "contact_property", "id": id }))
        }
        ("GET", ["contact-properties"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.contact_properties }),
        ),
        ("GET", ["contact-properties", id]) => {
            match s.contact_properties.iter().find(|p| p["id"] == *id) {
                Some(p) => (200, p.clone()),
                None => err_resp(404, "not_found", "Contact property not found"),
            }
        }
        ("PATCH", ["contact-properties", id]) => {
            if let Some(p) = s.contact_properties.iter_mut().find(|p| p["id"] == *id)
                && let Some(fb) = body.get("fallback_value")
            {
                p["fallback_value"] = fb.clone();
            }
            (200, json!({ "object": "contact_property", "id": id }))
        }
        ("DELETE", ["contact-properties", id]) => {
            s.contact_properties.retain(|p| p["id"] != *id);
            (
                200,
                json!({ "object": "contact_property", "id": id, "deleted": true }),
            )
        }

        // ---- Domains ----
        ("POST", ["domains"]) => {
            let id = s.next_id();
            let name = body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("example.com");
            let region = body
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or("eu-central-1");
            let domain = json!({
                "object": "domain",
                "id": id,
                "name": name,
                "status": "not_started",
                "created_at": "2026-01-01 00:00:00+00",
                "region": region,
                "records": [],
                "capabilities": { "sending": "enabled", "receiving": "disabled" }
            });
            s.domains.push(domain.clone());
            (201, domain)
        }
        ("GET", ["domains"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.domains }),
        ),
        ("GET", ["domains", id]) => match s.domains.iter().find(|d| d["id"] == *id) {
            Some(d) => (200, d.clone()),
            None => err_resp(404, "not_found", "Domain not found"),
        },
        ("GET", ["domains", _id, "connect-link"]) => (
            200,
            json!({
                "object": "domain_connect_link",
                "supported": false,
                "provider_name": null,
                "links": []
            }),
        ),
        ("PATCH", ["domains", id]) => (200, json!({ "object": "domain", "id": id })),
        ("DELETE", ["domains", id]) => {
            s.domains.retain(|d| d["id"] != *id);
            (
                200,
                json!({ "object": "domain", "id": id, "deleted": true }),
            )
        }

        // ---- Templates ----
        ("POST", ["templates"]) => {
            let id = s.next_id();
            let tpl = json!({
                "object": "template",
                "id": id,
                "alias": body.get("alias").cloned().unwrap_or(Value::Null),
                "name": body.get("name").cloned().unwrap_or_else(|| json!("tpl")),
                "created_at": "2026-01-01 00:00:00+00",
                "updated_at": "2026-01-01 00:00:00+00",
                "status": "draft",
                "published_at": null,
                "from": body.get("from").cloned().unwrap_or(Value::Null),
                "subject": body.get("subject").cloned().unwrap_or(Value::Null),
                "reply_to": body.get("reply_to").cloned().unwrap_or(Value::Null),
                "html": body.get("html").cloned().unwrap_or(Value::Null),
                "text": body.get("text").cloned().unwrap_or(Value::Null),
                "variables": body.get("variables").cloned().unwrap_or_else(|| json!([]))
            });
            s.templates.push(tpl);
            (
                201,
                json!({ "object": "template", "id": id, "alias": body.get("alias").cloned().unwrap_or(Value::Null) }),
            )
        }
        ("GET", ["templates"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.templates }),
        ),
        ("GET", ["templates", key]) => {
            let key = decode_seg(key);
            match s
                .templates
                .iter()
                .find(|t| t["id"] == key || t["alias"] == key)
            {
                Some(t) => (200, t.clone()),
                None => err_resp(404, "not_found", "Template not found"),
            }
        }
        ("PATCH", ["templates", key]) => {
            let key = decode_seg(key);
            if let Some(t) = s
                .templates
                .iter_mut()
                .find(|t| t["id"] == key || t["alias"] == key)
            {
                for f in ["name", "alias", "html", "text", "subject", "from"] {
                    if let Some(v) = body.get(f) {
                        t[f] = v.clone();
                    }
                }
                (200, json!({ "object": "template", "id": t["id"] }))
            } else {
                err_resp(404, "not_found", "Template not found")
            }
        }
        ("POST", ["templates", key, "publish"]) => {
            let key = decode_seg(key);
            if let Some(t) = s
                .templates
                .iter_mut()
                .find(|t| t["id"] == key || t["alias"] == key)
            {
                t["status"] = json!("published");
                t["published_at"] = json!("2026-01-01 00:00:01+00");
                (200, json!({ "object": "template", "id": t["id"] }))
            } else {
                err_resp(404, "not_found", "Template not found")
            }
        }
        ("POST", ["templates", key, "duplicate"]) => {
            let key = decode_seg(key);
            if let Some(orig) = s
                .templates
                .iter()
                .find(|t| t["id"] == key || t["alias"] == key)
                .cloned()
            {
                let new_id = s.next_id();
                let mut copy = orig;
                copy["id"] = json!(new_id);
                copy["alias"] = Value::Null;
                s.templates.push(copy);
                (201, json!({ "object": "template", "id": new_id }))
            } else {
                err_resp(404, "not_found", "Template not found")
            }
        }
        ("DELETE", ["templates", key]) => {
            let key = decode_seg(key);
            let before = s.templates.len();
            let removed_id = s
                .templates
                .iter()
                .find(|t| t["id"] == key || t["alias"] == key)
                .and_then(|t| t["id"].as_str())
                .map(ToOwned::to_owned);
            s.templates.retain(|t| t["id"] != key && t["alias"] != key);
            if s.templates.len() == before {
                err_resp(404, "not_found", "Template not found")
            } else {
                (
                    200,
                    json!({ "object": "template", "id": removed_id.unwrap_or(key), "deleted": true }),
                )
            }
        }

        // ---- Topics ----
        ("POST", ["topics"]) => {
            let id = s.next_id();
            s.topics.push(json!({
                "id": id,
                "name": body.get("name").cloned().unwrap_or_else(|| json!("Topic")),
                "description": body.get("description").cloned().unwrap_or(Value::Null),
                "default_subscription": body.get("default_subscription").cloned().unwrap_or_else(|| json!("opt_in")),
                "visibility": body.get("visibility").cloned().unwrap_or_else(|| json!("private")),
                "created_at": "2026-01-01 00:00:00+00"
            }));
            (201, json!({ "id": id }))
        }
        ("GET", ["topics"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.topics }),
        ),
        ("GET", ["topics", id]) => match s.topics.iter().find(|t| t["id"] == *id) {
            Some(t) => (200, t.clone()),
            None => err_resp(404, "not_found", "Topic not found"),
        },
        ("PATCH", ["topics", id]) => {
            if let Some(t) = s.topics.iter_mut().find(|t| t["id"] == *id) {
                for f in ["name", "description", "visibility"] {
                    if let Some(v) = body.get(f) {
                        t[f] = v.clone();
                    }
                }
            }
            (200, json!({ "id": id }))
        }
        ("DELETE", ["topics", id]) => {
            s.topics.retain(|t| t["id"] != *id);
            (200, json!({ "object": "topic", "id": id, "deleted": true }))
        }

        // ---- Broadcasts ----
        ("POST", ["broadcasts"]) => {
            let id = s.next_id();
            s.broadcasts.push(json!({
                "object": "broadcast",
                "id": id,
                "name": body.get("name").and_then(Value::as_str).unwrap_or("Broadcast"),
                "audience_id": body.get("audience_id").cloned().unwrap_or(Value::Null),
                "segment_id": body.get("audience_id").cloned().unwrap_or(Value::Null),
                "status": "draft",
                "created_at": "2026-01-01 00:00:00+00",
                "scheduled_at": body.get("scheduled_at").cloned().unwrap_or(Value::Null),
                "sent_at": null,
                "from": body.get("from").cloned().unwrap_or(Value::Null),
                "subject": body.get("subject").cloned().unwrap_or(Value::Null),
                "reply_to": body.get("reply_to").cloned().unwrap_or(Value::Null),
                "preview_text": null,
                "html": body.get("html").cloned().unwrap_or(Value::Null),
                "text": body.get("text").cloned().unwrap_or(Value::Null)
            }));
            (201, json!({ "id": id }))
        }
        ("GET", ["broadcasts"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.broadcasts }),
        ),
        ("GET", ["broadcasts", id]) => match s.broadcasts.iter().find(|b| b["id"] == *id) {
            Some(b) => (200, b.clone()),
            None => err_resp(404, "not_found", "Broadcast not found"),
        },
        ("PATCH", ["broadcasts", id]) => {
            if let Some(b) = s.broadcasts.iter_mut().find(|b| b["id"] == *id)
                && let Some(sub) = body.get("subject")
            {
                b["subject"] = sub.clone();
            }
            (200, json!({ "id": id }))
        }
        ("POST", ["broadcasts", id, "send"]) => (200, json!({ "id": id })),
        ("POST", ["broadcasts", id, "duplicate"]) => {
            let new_id = s.next_id();
            if let Some(orig) = s.broadcasts.iter().find(|b| b["id"] == *id).cloned() {
                let mut copy = orig;
                copy["id"] = json!(new_id);
                s.broadcasts.push(copy);
            }
            (201, json!({ "object": "broadcast", "id": new_id }))
        }
        ("GET", ["broadcasts", id, "recipients"]) => {
            if s.broadcasts.iter().any(|b| b["id"] == *id) {
                (
                    200,
                    json!({ "object": "list", "has_more": false, "data": [] }),
                )
            } else {
                err_resp(404, "not_found", "Broadcast not found")
            }
        }
        ("DELETE", ["broadcasts", id]) => {
            s.broadcasts.retain(|b| b["id"] != *id);
            (
                200,
                json!({ "object": "broadcast", "id": id, "deleted": true }),
            )
        }

        // ---- Webhooks ----
        ("POST", ["webhooks"]) => {
            let id = s.next_id();
            s.webhooks.push(json!({
                "object": "webhook",
                "id": id,
                "created_at": "2026-01-01 00:00:00+00",
                "status": "enabled",
                "endpoint": body.get("endpoint").cloned().unwrap_or_else(|| json!("")),
                "events": body.get("events").cloned().unwrap_or_else(|| json!([]))
            }));
            (
                201,
                json!({ "object": "webhook", "id": id, "signing_secret": "i10_whsec_dGVzdHNlY3JldA==" }),
            )
        }
        ("GET", ["webhooks"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.webhooks }),
        ),
        ("GET", ["webhooks", id]) => match s.webhooks.iter().find(|w| w["id"] == *id) {
            Some(w) => (200, w.clone()),
            None => err_resp(404, "not_found", "Webhook not found"),
        },
        ("PATCH", ["webhooks", id]) => {
            if let Some(w) = s.webhooks.iter_mut().find(|w| w["id"] == *id) {
                for f in ["endpoint", "events", "status"] {
                    if let Some(v) = body.get(f) {
                        w[f] = v.clone();
                    }
                }
            }
            (200, json!({ "object": "webhook", "id": id }))
        }
        ("DELETE", ["webhooks", id]) => {
            s.webhooks.retain(|w| w["id"] != *id);
            (
                200,
                json!({ "object": "webhook", "id": id, "deleted": true }),
            )
        }

        // ---- Suppressions ----
        ("POST", ["suppressions"]) => {
            let id = s.next_id();
            let sup = json!({
                "object": "suppression",
                "id": id,
                "email": body.get("email").cloned().unwrap_or_else(|| json!("")),
                "origin": "manual",
                "email_id": null,
                "created_at": "2026-01-01 00:00:00+00"
            });
            s.suppressions.push(sup);
            (201, json!({ "object": "suppression", "id": id }))
        }
        ("GET", ["suppressions"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.suppressions }),
        ),
        ("GET", ["suppressions", id]) => match s.suppressions.iter().find(|x| x["id"] == *id) {
            Some(sup) => (200, sup.clone()),
            None => err_resp(404, "not_found", "Suppression not found"),
        },
        ("DELETE", ["suppressions", id]) => {
            s.suppressions.retain(|x| x["id"] != *id);
            (
                200,
                json!({ "object": "suppression", "id": id, "deleted": true }),
            )
        }
        ("POST", ["suppressions", "batch", "add"]) => {
            let emails = body
                .get("emails")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut added = Vec::new();
            for email in emails {
                let id = s.next_id();
                s.suppressions.push(json!({
                    "object": "suppression",
                    "id": id,
                    "email": email,
                    "origin": "manual",
                    "email_id": null,
                    "created_at": "2026-01-01 00:00:00+00"
                }));
                added.push(json!({ "id": id, "email": email }));
            }
            (200, json!({ "object": "list", "data": added }))
        }
        ("POST", ["suppressions", "batch", "remove"]) => {
            let ids = body
                .get("ids")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut removed = Vec::new();
            for id_val in ids {
                if let Some(id_str) = id_val.as_str() {
                    let email = s
                        .suppressions
                        .iter()
                        .find(|x| x["id"] == id_str)
                        .and_then(|x| x["email"].as_str())
                        .unwrap_or("unknown@example.com")
                        .to_owned();
                    s.suppressions.retain(|x| x["id"] != id_str);
                    removed.push(json!({ "object": "suppression", "id": id_str, "deleted": true, "email": email }));
                }
            }
            (200, json!({ "object": "list", "data": removed }))
        }

        // ---- Events ----
        ("POST", ["events"]) => {
            let id = s.next_id();
            let name = body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("event")
                .to_owned();
            s.events.push(json!({
                "object": "event",
                "id": id,
                "name": name,
                "schema": body.get("schema").cloned().unwrap_or(Value::Null),
                "created_at": "2026-01-01 00:00:00+00",
                "updated_at": null
            }));
            (201, json!({ "object": "event", "id": id }))
        }
        ("POST", ["events", "send"]) => {
            let event_name = body
                .get("event")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            // Trigger a run for any enabled automation matching this event name.
            let matching_auto_ids: Vec<String> = s
                .automations
                .iter()
                .filter(|a| {
                    a.get("steps")
                        .and_then(Value::as_array)
                        .is_some_and(|steps| {
                            steps.iter().any(|st| {
                                st.get("config")
                                    .and_then(|c| c.get("event_name"))
                                    .and_then(Value::as_str)
                                    == Some(event_name.as_str())
                            })
                        })
                })
                .filter_map(|a| a["id"].as_str().map(ToOwned::to_owned))
                .collect();
            for aid in matching_auto_ids {
                let run_id = s.next_id();
                s.automation_runs.entry(aid).or_default().push(json!({
                    "object": "automation_run",
                    "id": run_id,
                    "status": "running",
                    "started_at": "2026-01-01 00:00:00+00",
                    "completed_at": null,
                    "created_at": "2026-01-01 00:00:00+00",
                    "steps": [
                        {
                            "key": "trigger",
                            "type": "trigger",
                            "status": "completed",
                            "started_at": "2026-01-01 00:00:00+00",
                            "completed_at": "2026-01-01 00:00:00+00",
                            "output": null,
                            "error": null,
                            "created_at": "2026-01-01 00:00:00+00"
                        }
                    ]
                }));
            }
            (200, json!({ "object": "event", "event": event_name }))
        }
        ("GET", ["events"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.events }),
        ),
        ("GET", ["events", id_or_name]) => {
            let key = decode_seg(id_or_name);
            match s.events.iter().find(|e| e["id"] == key || e["name"] == key) {
                Some(ev) => (200, ev.clone()),
                None => err_resp(404, "not_found", "Event not found"),
            }
        }
        ("PATCH", ["events", id_or_name]) => {
            let key = decode_seg(id_or_name);
            if let Some(ev) = s
                .events
                .iter_mut()
                .find(|e| e["id"] == key || e["name"] == key)
            {
                if let Some(schema) = body.get("schema") {
                    ev["schema"] = schema.clone();
                }
                (200, json!({ "object": "event", "id": ev["id"] }))
            } else {
                err_resp(404, "not_found", "Event not found")
            }
        }
        ("DELETE", ["events", id_or_name]) => {
            let key = decode_seg(id_or_name);
            s.events.retain(|e| e["id"] != key && e["name"] != key);
            (
                200,
                json!({ "object": "event", "id": key, "deleted": true }),
            )
        }

        // ---- Automations ----
        ("POST", ["automations"]) => {
            let id = s.next_id();
            s.automations.push(json!({
                "object": "automation",
                "id": id,
                "name": body.get("name").cloned().unwrap_or_else(|| json!("Automation")),
                "status": body.get("status").cloned().unwrap_or_else(|| json!("enabled")),
                "created_at": "2026-01-01 00:00:00+00",
                "updated_at": null,
                "steps": body.get("steps").cloned().unwrap_or_else(|| json!([])),
                "connections": body.get("connections").cloned().unwrap_or_else(|| json!([]))
            }));
            (201, json!({ "object": "automation", "id": id }))
        }
        ("GET", ["automations"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.automations }),
        ),
        ("GET", ["automations", id]) => match s.automations.iter().find(|a| a["id"] == *id) {
            Some(a) => (200, a.clone()),
            None => err_resp(404, "not_found", "Automation not found"),
        },
        ("PATCH", ["automations", id]) => {
            if let Some(a) = s.automations.iter_mut().find(|a| a["id"] == *id) {
                for f in ["name", "status", "steps", "connections"] {
                    if let Some(v) = body.get(f) {
                        a[f] = v.clone();
                    }
                }
            }
            (200, json!({ "object": "automation", "id": id }))
        }
        ("POST", ["automations", id, "stop"]) => {
            let drain = body.get("drain").and_then(Value::as_bool).unwrap_or(false);
            let status_str = if drain { "draining" } else { "disabled" };
            (
                200,
                json!({ "object": "automation", "id": id, "status": status_str }),
            )
        }
        ("POST", ["automations", id, "duplicate"]) => {
            let new_id = s.next_id();
            if let Some(orig) = s.automations.iter().find(|a| a["id"] == *id).cloned() {
                let mut copy = orig;
                copy["id"] = json!(new_id);
                s.automations.push(copy);
            }
            (201, json!({ "object": "automation", "id": new_id }))
        }
        ("DELETE", ["automations", id]) => {
            s.automations.retain(|a| a["id"] != *id);
            (
                200,
                json!({ "object": "automation", "id": id, "deleted": true }),
            )
        }
        ("GET", ["automations", id, "runs"]) => {
            let runs = s.automation_runs.get(*id).cloned().unwrap_or_default();
            (
                200,
                json!({ "object": "list", "has_more": false, "data": runs }),
            )
        }
        ("GET", ["automations", id, "runs", run_id]) => {
            if let Some(run) = s
                .automation_runs
                .get(*id)
                .and_then(|list| list.iter().find(|r| r["id"] == *run_id))
            {
                (200, run.clone())
            } else {
                err_resp(404, "not_found", "Automation run not found")
            }
        }
        ("POST", ["automations", id, "runs", run_id, "cancel"]) => {
            if let Some(run) = s
                .automation_runs
                .get_mut(*id)
                .and_then(|list| list.iter_mut().find(|r| r["id"] == *run_id))
            {
                run["status"] = json!("cancelled");
                (
                    200,
                    json!({ "object": "automation_run", "id": run_id, "status": "cancelled" }),
                )
            } else {
                err_resp(404, "not_found", "Automation run not found")
            }
        }
        ("POST", ["automations", id, "runs", run_id, "retry"]) => {
            if let Some(run) = s
                .automation_runs
                .get_mut(*id)
                .and_then(|list| list.iter_mut().find(|r| r["id"] == *run_id))
            {
                if run["status"] == "cancelled" {
                    return err_resp(422, "validation_error", "Cancelled runs cannot be retried");
                }
                run["status"] = json!("running");
                (
                    200,
                    json!({ "object": "automation_run", "id": run_id, "status": "running" }),
                )
            } else {
                err_resp(404, "not_found", "Automation run not found")
            }
        }

        // ---- Logs ----
        ("GET", ["logs"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": s.logs }),
        ),
        ("GET", ["logs", id]) => match s.logs.iter().find(|l| l["id"] == *id) {
            Some(l) => (200, l.clone()),
            None => err_resp(404, "not_found", "Log not found"),
        },

        // ---- OAuth Grants ----
        ("GET", ["oauth", "grants"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": [] }),
        ),

        // ---- Usage ----
        ("GET", ["usage"]) => (
            200,
            json!({
                "object": "usage",
                "emails": {
                    "daily": { "used": 10, "limit": 100, "sent": 10, "received": 0, "resets_at": "2026-12-27T00:00:00.000Z" },
                    "monthly": { "used": 100, "limit": 3000, "sent": 100, "received": 0, "resets_at": "2027-01-01T00:00:00.000Z" }
                },
                "contacts": { "used": 5, "limit": 1000 },
                "segments": { "used": 1, "limit": 10 },
                "domains": { "used": 1, "limit": 1 },
                "broadcasts": { "used": 0, "limit": null },
                "automation_runs": { "used": 0, "limit": 1000, "resets_at": "2027-01-01T00:00:00.000Z" },
                "ai_credits": { "used": 0, "limit": 100, "next_increase_at": "2027-01-01T00:00:00.000Z" },
                "rate_limit": { "limit": 10, "duration": "1000ms" }
            }),
        ),

        // ---- Security Checks ----
        ("GET", ["security-checks"]) => (
            200,
            json!({
                "object": "list",
                "has_more": false,
                "data": [{
                    "object": "security_check",
                    "id": "api_keys.recently_used",
                    "severity": "medium",
                    "status": "passed",
                    "name": "API keys recently used",
                    "description": "Checks for stale API keys.",
                    "criteria": "All API keys were used within 90 days.",
                    "dashboard_url": "https://dash.i10.tech/api-keys",
                    "updated_at": "2026-12-24 03:00:00+00",
                    "status_changed_at": "2026-12-01 03:00:00+00",
                    "finding_count": 0
                }]
            }),
        ),
        ("GET", ["security-checks", id]) => {
            let id = decode_seg(id);
            (
                200,
                json!({
                    "object": "security_check",
                    "id": id,
                    "severity": "medium",
                    "status": "passed",
                    "name": "API keys recently used",
                    "description": "Checks for stale API keys.",
                    "criteria": "All API keys were used within 90 days.",
                    "dashboard_url": "https://dash.i10.tech/api-keys",
                    "updated_at": "2026-12-24 03:00:00+00",
                    "status_changed_at": "2026-12-01 03:00:00+00",
                    "finding_count": 0
                }),
            )
        }
        ("GET", ["security-checks", _id, "findings"]) => (
            200,
            json!({ "object": "list", "has_more": false, "data": [] }),
        ),
        ("POST", ["security-checks", "recheck"]) => {
            (202, json!({ "object": "security_check_recheck" }))
        }

        _ => err_resp(
            404,
            "not_found",
            &format!("Unhandled mock route: {method} {path}"),
        ),
    }
}
