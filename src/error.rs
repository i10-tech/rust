#[allow(unreachable_pub)]
pub mod types {
    use serde::{Deserialize, Serialize};

    fn default_error_name() -> String {
        "application_error".to_owned()
    }

    /// Error returned as a response.
    ///
    /// <https://docs.i10.tech/api-reference/errors>
    #[derive(Debug, Clone, Serialize, Deserialize, thiserror::Error)]
    #[error("{name}: {message}")]
    pub struct ErrorResponse {
        #[serde(rename = "statusCode")]
        pub status_code: u16,
        pub message: String,
        #[serde(default = "default_error_name")]
        pub name: String,
    }

    impl ErrorResponse {
        /// Returns the [`ErrorKind`].
        #[must_use]
        pub fn kind(&self) -> ErrorKind {
            ErrorKind::from(self.name.as_str())
        }
    }

    /// Error type for operations of a [`I10`] client.
    ///
    /// <https://docs.i10.tech/api-reference/errors>
    ///
    /// [`I10`]: crate::I10
    #[non_exhaustive]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    #[cfg_attr(
        test,
        derive(strum::EnumCount, strum::VariantNames),
        strum(serialize_all = "snake_case")
    )]
    pub enum ErrorKind {
        /// Error name is not in the API spec.
        Unrecognized,

        /// 400 Bad Request.
        ///
        /// - `invalid_idempotency_key`
        ///
        /// The key must be between 1-256 chars.
        ///
        /// Retry with a valid idempotency key.
        InvalidIdempotencyKey,

        ValidationError,

        /// 401 Unauthorized.
        ///
        /// - `missing_api_key`
        ///
        /// Missing API key in the authorization header.
        ///
        /// Include the following header `Authorization: Bearer YOUR_API_KEY` in the request.
        MissingApiKey,

        /// 403 Forbidden.
        ///
        /// - `invalid_api_key`
        ///
        /// The API key is not valid.
        InvalidApiKey,

        RestrictedApiKey,

        /// 403 Forbidden.
        ///
        /// - `email_above_quota`
        ///
        /// You can’t retrieve this email’s content because it was above quota when received.
        ///
        /// [Upgrade your plan] to increase your quota.
        ///
        /// [Upgrade your plan]: https://dash.i10.tech/settings/billing
        EmailAboveQuota,

        /// 403 Forbidden.
        ///
        /// - `invalid_permission`
        ///
        /// Access token is missing required scopes.
        ///
        /// Request an access token that includes the scopes required by this endpoint.
        InvalidPermission,

        /// 403 Forbidden.
        ///
        /// - `suspended_api_key`
        ///
        /// This API key is suspended
        ///
        /// [Contact support] if you believe this is a mistake.
        ///
        /// [Contact support]: https://docs.i10.tech
        SuspendedApiKey,

        /// 404 Not Found.
        ///
        /// - `not_found`
        ///
        /// The requested endpoint does not exist.
        ///
        /// Change your request URL to match a valid API endpoint.
        NotFound,

        /// 405 Method Not Allowed.
        ///
        /// - `method_not_allowed`
        ///
        /// Method is not allowed for the requested path.
        ///
        /// Change your API endpoint to use a valid method.
        MethodNotAllowed,

        /// 409 Conflict
        ///
        /// - `concurrent_idempotent_requests`
        ///
        /// Same idempotency key used while original request is still in progress.
        ///
        /// Try the request again later.
        ConcurrentIdempotentRequests,

        /// 409 Conflict
        ///
        /// - `forge_not_enabled`
        ///
        /// Forge is not enabled on this domain.
        ///
        /// Call `POST /domains/{id}/forge` first.
        ForgeNotEnabled,

        /// 409 Conflict
        ///
        /// - `invalid_idempotent_request`
        ///
        /// Same idempotency key used with a different request payload.
        ///
        /// Change your idempotency key or payload.
        InvalidIdempotentRequest,

        /// 409 Conflict
        ///
        /// - `resource_in_use`
        ///
        /// This resource is used by other resources and can’t be deleted.
        ///
        /// Remove it from the resources that use it, then try again. The message names them.
        ResourceInUse,

        /// 409 Conflict
        ///
        /// - `resource_locked`
        ///
        /// Another request is already updating this resource.
        ///
        /// Retry the request after a short delay.
        ResourceLocked,

        /// 422 Unprocessable Content
        ///
        /// - `forge_unavailable`
        ///
        /// Forge is not available for this domain.
        ///
        /// The message names the reason: a dedicated IP, a legacy DKIM setup, a receive-only domain
        /// or a pending claim. Contact `support@i10.tech` if you need Forge on it.
        ForgeUnavailable,

        /// 422 Unprocessable Content.
        ///
        /// - `invalid_attachment`
        ///
        /// Attachment must have either a `content` or `path`.
        ///
        /// Attachments must either have a `content` (strings, Buffer, or Stream contents) or
        /// `path` to a remote resource (better for larger attachments).
        InvalidAttachment,

        /// 422 Unprocessable Content
        ///
        /// - `invalid_parameter`
        ///
        /// The parameter must be a valid UUID.
        ///
        /// Check the value and make sure it’s valid.
        InvalidParameter,

        /// 422 Unprocessable Content.
        ///
        /// - `missing_required_field`
        ///
        /// The request body is missing one or more required fields.
        ///
        /// Check the error message to see the list of missing fields.
        MissingRequiredField,

        /// 422 Unprocessable Content.
        ///
        /// - `missing_required_parameter`
        ///
        /// The request is missing one or more required parameters.
        ///
        /// Check the error message to see the list of missing parameters.
        MissingRequiredParameter,

        /// 422 Unprocessable Content.
        ///
        /// - `return_path_unavailable`
        ///
        /// The requested return path cannot be used for Forge.
        ///
        /// Choose a `custom_return_path` label that has no DNS records yet and differs from the
        /// current SES return path.
        ReturnPathUnavailable,

        /// 429 Too Many Requests.
        ///
        /// - `daily_quota_exceeded`
        ///
        /// You have reached your daily email sending quota.
        ///
        /// Upgrade your plan to remove the daily quota limit or wait
        /// until 24 hours have passed to continue sending.
        DailyQuotaExceeded,

        /// 429 Too Many Requests.
        ///
        /// - `daily_quota_exceeded`
        ///
        /// You have reached your daily quota of search requests.
        ///
        /// Wait for the quota to reset at midnight UTC. To get every email as it changes, use
        /// webhooks instead of searching.
        DailySearchQuotaExceeded,

        /// 429 Too Many Requests.
        ///
        /// - `monthly_quota_exceeded`
        ///
        /// You have reached your monthly email sending quota.
        ///
        ///  Upgrade your plan to remove the increase the monthly sending limit.
        MonthlyQuotaExceeded,

        /// 429 Too Many Requests.
        ///
        /// - `rate_limit_exceeded`
        ///
        /// Too many requests. Please limit the number of requests per second.
        /// Or contact support to increase rate limit.
        ///
        /// You should read the response headers and reduce the rate at which you request the API.
        /// This can be done by introducing a queue mechanism or reducing the number of concurrent
        /// requests per second. If you have specific requirements, contact support to request a
        /// rate increase.
        ///
        /// ## Note
        ///
        /// This should *never* be returned anymore as it's been replaced by the more detailed
        /// [`Error::RateLimit`](crate::Error::RateLimit).
        RateLimitExceeded,

        /// 500 Internal Server Error
        ///
        /// - `application_error`
        ///
        /// An unexpected error occurred.
        ///
        /// Try the request again later. If the error does not resolve, check our [documentation]
        /// for service updates.
        ///
        /// [documentation]: https://docs.i10.tech
        ApplicationError,

        /// 503 Service Unavailable
        ///
        /// - `dns_lookup_failed`
        ///
        /// An unexpected error occurred.
        ///
        /// Try the request again later. If the error does not resolve, check our [documentation]
        /// for service updates.
        ///
        /// [documentation]: https://docs.i10.tech
        DnsLookupFailed,

        /// 500 Service Unavailable
        ///
        /// - `service_unavailable`
        ///
        /// API is temporarily unavailable
        ///
        /// Try the request again later. Check our [documentation] for service updates.
        ///
        /// [documentation]: https://docs.i10.tech
        ServiceUnavailable,

        /// 422 Unprocessable Content.
        ///
        /// - `invalid_from_address`
        ///
        /// The `from` address is not valid.
        InvalidFromAddress,

        /// 422 Unprocessable Content.
        ///
        /// - `invalid_access`
        ///
        /// Access must be `full_access` or `sending_access`.
        InvalidAccess,

        /// 422 Unprocessable Content.
        ///
        /// - `invalid_region`
        ///
        /// The region must be a supported region.
        InvalidRegion,

        /// 451 Unavailable For Legal Reasons.
        ///
        /// - `security_error`
        ///
        /// A security check failed for the request.
        SecurityError,

        /// 500 Internal Server Error.
        ///
        /// - `internal_server_error`
        ///
        /// An unexpected server error occurred.
        InternalServerError,

        /// 429 Too Many Requests.
        ///
        /// - `run_quota_exceeded`
        ///
        /// You have reached your plan’s automation run limit.
        ///
        /// [Upgrade your plan] to increase the automation run limit, or on a paid plan turn on [pay-as-you-go] for automation runs. Then retry the run.
        ///
        /// [Upgrade your plan]: https://dash.i10.tech/settings/billing
        /// [pay-as-you-go]: https://dash.i10.tech/settings/usage
        RunQuotaExceeded,
    }

    impl From<ErrorResponse> for ErrorKind {
        fn from(value: ErrorResponse) -> Self {
            Self::from(value.name)
        }
    }

    impl<T: AsRef<str>> From<T> for ErrorKind {
        fn from(value: T) -> Self {
            match value.as_ref() {
                "invalid_idempotency_key" => Self::InvalidIdempotencyKey,
                "validation_error" => Self::ValidationError,
                "missing_api_key" => Self::MissingApiKey,
                "invalid_api_key" => Self::InvalidApiKey,
                "restricted_api_key" => Self::RestrictedApiKey,
                "email_above_quota" => Self::EmailAboveQuota,
                "invalid_permission" => Self::InvalidPermission,
                "suspended_api_key" => Self::SuspendedApiKey,
                "not_found" => Self::NotFound,
                "method_not_allowed" => Self::MethodNotAllowed,
                "concurrent_idempotent_requests" => Self::ConcurrentIdempotentRequests,
                "forge_not_enabled" => Self::ForgeNotEnabled,
                "invalid_idempotent_request" => Self::InvalidIdempotentRequest,
                "resource_in_use" => Self::ResourceInUse,
                "resource_locked" => Self::ResourceLocked,
                "forge_unavailable" => Self::ForgeUnavailable,
                "invalid_attachment" => Self::InvalidAttachment,
                "invalid_from_address" => Self::InvalidFromAddress,
                "invalid_access" => Self::InvalidAccess,
                "invalid_parameter" => Self::InvalidParameter,
                "invalid_region" => Self::InvalidRegion,
                "missing_required_field" => Self::MissingRequiredField,
                "missing_required_parameter" => Self::MissingRequiredParameter,
                "return_path_unavailable" => Self::ReturnPathUnavailable,
                "daily_quota_exceeded" => Self::DailyQuotaExceeded,
                "daily_search_quota_exceeded" => Self::DailySearchQuotaExceeded,
                "monthly_quota_exceeded" => Self::MonthlyQuotaExceeded,
                "rate_limit_exceeded" => Self::RateLimitExceeded,
                "run_quota_exceeded" => Self::RunQuotaExceeded,
                "security_error" => Self::SecurityError,
                "application_error" => Self::ApplicationError,
                "dns_lookup_failed" => Self::DnsLookupFailed,
                "service_unavailable" => Self::ServiceUnavailable,
                "internal_server_error" => Self::InternalServerError,
                _ => Self::Unrecognized,
            }
        }
    }
}

#[cfg(test)]
mod test {
    /// Verifies that every documented API error name parses to a recognized
    /// [`crate::types::ErrorKind`] and matches the enum's variant list.
    #[test]
    fn errors_up_to_date() {
        use std::collections::HashSet;

        use strum::VariantNames;

        use crate::types::{ErrorKind, ErrorResponse};

        const DOCUMENTED_ERRORS: &[&str] = &[
            "invalid_idempotency_key",
            "validation_error",
            "missing_api_key",
            "invalid_api_key",
            "restricted_api_key",
            "email_above_quota",
            "invalid_permission",
            "suspended_api_key",
            "not_found",
            "method_not_allowed",
            "concurrent_idempotent_requests",
            "forge_not_enabled",
            "invalid_idempotent_request",
            "resource_in_use",
            "resource_locked",
            "forge_unavailable",
            "invalid_attachment",
            "invalid_from_address",
            "invalid_access",
            "invalid_parameter",
            "invalid_region",
            "missing_required_field",
            "missing_required_parameter",
            "return_path_unavailable",
            "daily_quota_exceeded",
            "daily_search_quota_exceeded",
            "monthly_quota_exceeded",
            "rate_limit_exceeded",
            "run_quota_exceeded",
            "security_error",
            "application_error",
            "dns_lookup_failed",
            "service_unavailable",
            "internal_server_error",
        ];

        let expected: HashSet<&str> = DOCUMENTED_ERRORS.iter().copied().collect();
        let enum_names: HashSet<&str> = ErrorKind::VARIANTS
            .iter()
            .copied()
            .filter(|&name| name != "unrecognized")
            .collect();

        for &error_name in &expected {
            let error_response = ErrorResponse {
                status_code: 400,
                message: String::new(),
                name: error_name.to_owned(),
            };

            let error_kind = ErrorKind::from(error_response);
            assert!(
                !matches!(error_kind, ErrorKind::Unrecognized),
                "Unrecognized: {error_name}"
            );
        }

        assert_eq!(expected, enum_names);
    }

    #[test]
    fn error_body_without_name_defaults_to_application_error() {
        use crate::types::{ErrorKind, ErrorResponse};

        let parsed: ErrorResponse =
            serde_json::from_str(r#"{"statusCode":500,"message":"Something went wrong."}"#)
                .expect("error body without name should deserialize");

        assert_eq!(parsed.status_code, 500);
        assert_eq!(parsed.name, "application_error");
        assert_eq!(parsed.kind(), ErrorKind::ApplicationError);
        assert_eq!(parsed.message, "Something went wrong.");
    }
}
