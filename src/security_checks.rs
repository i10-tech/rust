use std::sync::Arc;

use reqwest::Method;

use crate::{
    Config, Result,
    types::{
        ListSecurityCheckFindingsResponse, ListSecurityChecksResponse,
        RecheckSecurityChecksResponse, SecurityCheck,
    },
};

/// `I10` APIs for `/security-checks` endpoints.
#[derive(Clone, Debug)]
pub struct SecurityChecksSvc(pub(crate) Arc<Config>);

impl SecurityChecksSvc {
    /// Retrieve a list of all security checks for your team.
    ///
    /// <https://docs.i10.tech/api-reference/security-checks/list-security-checks>
    #[maybe_async::maybe_async]
    pub async fn list(&self) -> Result<ListSecurityChecksResponse> {
        let request = self.0.build(Method::GET, "/security-checks");
        let response = self.0.send(request).await?;
        let content = response.json::<ListSecurityChecksResponse>().await?;

        Ok(content)
    }

    /// Retrieve a single security check by ID (for example, `api_keys.recently_used`).
    ///
    /// <https://docs.i10.tech/api-reference/security-checks/get-security-check>
    #[maybe_async::maybe_async]
    pub async fn get(&self, security_check_id: &str) -> Result<SecurityCheck> {
        let encoded_id = urlencoding::encode(security_check_id);
        let path = format!("/security-checks/{encoded_id}");

        let request = self.0.build(Method::GET, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<SecurityCheck>().await?;

        Ok(content)
    }

    /// Retrieve the findings flagged by a security check.
    ///
    /// <https://docs.i10.tech/api-reference/security-checks/list-security-check-findings>
    #[maybe_async::maybe_async]
    pub async fn list_findings(
        &self,
        security_check_id: &str,
    ) -> Result<ListSecurityCheckFindingsResponse> {
        let encoded_id = urlencoding::encode(security_check_id);
        let path = format!("/security-checks/{encoded_id}/findings");

        let request = self.0.build(Method::GET, &path);
        let response = self.0.send(request).await?;
        let content = response.json::<ListSecurityCheckFindingsResponse>().await?;

        Ok(content)
    }

    /// Run every security check again in the background.
    ///
    /// <https://docs.i10.tech/api-reference/security-checks/recheck-security-checks>
    #[maybe_async::maybe_async]
    pub async fn recheck(&self) -> Result<RecheckSecurityChecksResponse> {
        let request = self.0.build(Method::POST, "/security-checks/recheck");
        let response = self.0.send(request).await?;
        let content = response.json::<RecheckSecurityChecksResponse>().await?;

        Ok(content)
    }
}

#[allow(unreachable_pub)]
pub mod types {
    use serde::{Deserialize, Serialize};

    crate::define_id_type!(SecurityCheckId);

    impl SecurityCheckId {
        /// Check ID for team MFA requirement.
        pub const TEAM_MFA_REQUIRED: &'static str = "team.mfa_required";
        /// Check ID for team owner ratio.
        pub const TEAM_OWNER_RATIO: &'static str = "team.owner_ratio";
        /// Check ID for members with MFA enabled.
        pub const MEMBERS_MFA_ENABLED: &'static str = "members.mfa_enabled";
        /// Check ID for members recently signed in.
        pub const MEMBERS_RECENTLY_SIGNED_IN: &'static str = "members.recently_signed_in";
        /// Check ID for recently used API keys.
        pub const API_KEYS_RECENTLY_USED: &'static str = "api_keys.recently_used";
        /// Check ID for least-privilege API keys.
        pub const API_KEYS_LEAST_PRIVILEGE: &'static str = "api_keys.least_privilege";
        /// Check ID for recently used OAuth grants.
        pub const OAUTH_GRANTS_RECENTLY_USED: &'static str = "oauth_grants.recently_used";
        /// Check ID for up-to-date SDK versions.
        pub const SDKS_UP_TO_DATE: &'static str = "sdks.up_to_date";
    }

    /// Severity of a security check.
    #[non_exhaustive]
    #[must_use]
    #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "lowercase")]
    pub enum SecurityCheckSeverity {
        High,
        Medium,
        Low,
        /// A value this version of the SDK does not recognize.
        #[serde(other)]
        Unknown,
    }

    /// Current status of a security check.
    #[non_exhaustive]
    #[must_use]
    #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "lowercase")]
    pub enum SecurityCheckStatus {
        Passed,
        Failed,
        /// Status is unknown or not recognized by this version of the SDK.
        #[serde(other)]
        Unknown,
    }

    /// A single security check for the team.
    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    pub struct SecurityCheck {
        pub object: String,
        pub id: SecurityCheckId,
        pub severity: SecurityCheckSeverity,
        pub status: SecurityCheckStatus,
        pub name: String,
        pub description: String,
        pub criteria: String,
        pub dashboard_url: Option<String>,
        pub updated_at: Option<String>,
        pub status_changed_at: Option<String>,
        pub finding_count: u64,
    }

    /// Response returned by `GET /security-checks`.
    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    pub struct ListSecurityChecksResponse {
        pub object: String,
        pub has_more: bool,
        pub data: Vec<SecurityCheck>,
    }

    /// A finding flagged by a security check.
    #[non_exhaustive]
    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(tag = "object")]
    pub enum SecurityCheckFinding {
        #[serde(rename = "api_key")]
        ApiKey { id: String, name: String },
        #[serde(rename = "oauth_grant")]
        OAuthGrant { id: String, name: String },
        #[serde(rename = "sdk_version")]
        SdkVersion {
            id: String,
            name: String,
            latest_version: Option<String>,
            api_key_names: Option<Vec<String>>,
            caller_count: Option<u64>,
        },
        /// A finding object type this version of the SDK does not recognize.
        #[serde(other)]
        Unknown,
    }

    /// Response returned by `GET /security-checks/{security_check_id}/findings`.
    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    pub struct ListSecurityCheckFindingsResponse {
        pub object: String,
        pub has_more: bool,
        pub data: Vec<SecurityCheckFinding>,
    }

    /// Response returned by `POST /security-checks/recheck`.
    #[must_use]
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    pub struct RecheckSecurityChecksResponse {
        pub object: String,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test {
    use crate::types::{
        ListSecurityCheckFindingsResponse, ListSecurityChecksResponse,
        RecheckSecurityChecksResponse, SecurityCheckFinding, SecurityCheckId,
        SecurityCheckSeverity, SecurityCheckStatus,
    };

    #[test]
    fn deserialize_list_security_checks() {
        let json = r#"{
            "object": "list",
            "has_more": false,
            "data": [
                {
                    "object": "security_check",
                    "id": "api_keys.recently_used",
                    "severity": "medium",
                    "status": "failed",
                    "name": "API keys recently used",
                    "description": "Checks for stale API keys.",
                    "criteria": "Keys unused for 90 days.",
                    "dashboard_url": "https://dash.i10.tech/api-keys",
                    "updated_at": "2026-12-10 03:00:00+00",
                    "status_changed_at": "2026-12-03 03:00:00+00",
                    "finding_count": 2
                },
                {
                    "object": "security_check",
                    "id": "team.mfa_required",
                    "severity": "high",
                    "status": "unknown",
                    "name": "MFA required",
                    "description": "Require MFA for all members.",
                    "criteria": "Team MFA setting is enabled.",
                    "dashboard_url": null,
                    "updated_at": null,
                    "status_changed_at": null,
                    "finding_count": 0
                }
            ]
        }"#;

        let parsed: ListSecurityChecksResponse = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.object, "list");
        assert!(!parsed.has_more);
        assert_eq!(parsed.data.len(), 2);

        let first = parsed.data.first().unwrap();
        assert_eq!(first.id.as_ref(), SecurityCheckId::API_KEYS_RECENTLY_USED);
        assert_eq!(first.severity, SecurityCheckSeverity::Medium);
        assert_eq!(first.status, SecurityCheckStatus::Failed);
        assert_eq!(first.finding_count, 2);

        let second = parsed.data.get(1).unwrap();
        assert_eq!(second.id.as_ref(), SecurityCheckId::TEAM_MFA_REQUIRED);
        assert_eq!(second.severity, SecurityCheckSeverity::High);
        assert_eq!(second.status, SecurityCheckStatus::Unknown);
        assert!(second.dashboard_url.is_none());
        assert!(second.updated_at.is_none());
    }

    #[test]
    fn deserialize_security_check_findings() {
        let json = r#"{
            "object": "list",
            "has_more": false,
            "data": [
                { "object": "api_key", "id": "key_1", "name": "Deploy" },
                { "object": "oauth_grant", "id": "grant_1", "name": "CLI" },
                {
                    "object": "sdk_version",
                    "id": "i10-rust@0.1.0",
                    "name": "i10-rust 0.1.0",
                    "latest_version": "0.2.0",
                    "api_key_names": ["Deploy"],
                    "caller_count": 3
                },
                { "object": "future_type", "id": "x" }
            ]
        }"#;

        let parsed: ListSecurityCheckFindingsResponse = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.data.len(), 4);
        assert!(matches!(
            parsed.data.first(),
            Some(SecurityCheckFinding::ApiKey { id, name }) if id == "key_1" && name == "Deploy"
        ));
        assert!(matches!(
            parsed.data.get(1),
            Some(SecurityCheckFinding::OAuthGrant { id, name }) if id == "grant_1" && name == "CLI"
        ));
        assert!(matches!(
            parsed.data.get(2),
            Some(SecurityCheckFinding::SdkVersion {
                id,
                latest_version: Some(latest),
                caller_count: Some(3),
                ..
            }) if id == "i10-rust@0.1.0" && latest == "0.2.0"
        ));
        assert!(matches!(
            parsed.data.get(3),
            Some(SecurityCheckFinding::Unknown)
        ));
    }

    #[test]
    fn deserialize_recheck_response() {
        let parsed: RecheckSecurityChecksResponse =
            serde_json::from_str(r#"{"object":"security_check_recheck"}"#).unwrap();
        assert_eq!(parsed.object, "security_check_recheck");
    }

    #[cfg(not(feature = "blocking"))]
    #[tokio::test]
    async fn security_checks_endpoints() {
        use crate::test::CLIENT;
        use crate::types::SecurityCheck;

        let list = CLIENT.security_checks.list().await.unwrap();
        assert_eq!(list.object, "list");

        let check: SecurityCheck = CLIENT
            .security_checks
            .get(SecurityCheckId::API_KEYS_RECENTLY_USED)
            .await
            .unwrap();
        assert_eq!(check.id.as_ref(), SecurityCheckId::API_KEYS_RECENTLY_USED);

        let findings = CLIENT
            .security_checks
            .list_findings(SecurityCheckId::API_KEYS_RECENTLY_USED)
            .await
            .unwrap();
        assert_eq!(findings.object, "list");

        let recheck = CLIENT.security_checks.recheck().await.unwrap();
        assert_eq!(recheck.object, "security_check_recheck");
    }
}
