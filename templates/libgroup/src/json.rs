use aidoku::{AidokuError, Result, alloc::String, imports::net::Response, prelude::*};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub trait ResponseJsonExt {
	fn parse_json<T: DeserializeOwned>(self) -> Result<T>;
}

impl ResponseJsonExt for Response {
	fn parse_json<T: DeserializeOwned>(self) -> Result<T> {
		let status = self.status_code();
		let content_type = self.get_header("Content-Type");
		let bytes = self.get_data()?;
		let authorized = crate::auth::is_authorized();

		if let Some(message) =
			response_error_message(status, content_type.as_deref(), &bytes, authorized)
		{
			return Err(AidokuError::message(message));
		}

		serde_json::from_slice::<T>(&bytes).map_err(|e| {
			let col = e.column();
			let start = col.saturating_sub(150);
			let context: String = core::str::from_utf8(&bytes)
				.unwrap_or("<non-utf8>")
				.chars()
				.skip(start)
				.take(300)
				.collect();
			AidokuError::message(format!(
				"JSON error at col {col} (body {} bytes): {e} | context: ...{context}...",
				bytes.len()
			))
		})
	}
}

pub fn looks_like_html(content_type: Option<&str>, bytes: &[u8]) -> bool {
	if content_type
		.map(|ct| ct.to_ascii_lowercase().contains("html"))
		.unwrap_or(false)
	{
		return true;
	}

	let trimmed = bytes
		.iter()
		.position(|b| !b.is_ascii_whitespace())
		.map(|i| &bytes[i..])
		.unwrap_or(&[]);

	starts_with_ignore_ascii_case(trimmed, b"<!doctype html")
		|| starts_with_ignore_ascii_case(trimmed, b"<html")
}

fn starts_with_ignore_ascii_case(bytes: &[u8], prefix: &[u8]) -> bool {
	bytes.len() >= prefix.len()
		&& bytes
			.iter()
			.zip(prefix.iter())
			.all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn login_message(status: i32) -> String {
	format!("Нужен логин SocialLib: войдите в настройках источника (HTTP {status})")
}

fn response_error_message(
	status: i32,
	content_type: Option<&str>,
	body: &[u8],
	authorized: bool,
) -> Option<String> {
	let html = looks_like_html(content_type, body);

	if html && (200..300).contains(&status) {
		return Some(format!(
			"Нужен логин SocialLib: API вернул HTML вместо JSON (HTTP {status})"
		));
	}

	if (200..300).contains(&status) {
		return None;
	}

	if status == 401 || status == 403 {
		return Some(login_message(status));
	}

	let detail = extract_json_error_message(body);

	if !authorized && status == 404 && (html || detail.as_deref() == Some("Not Found")) {
		return Some(login_message(status));
	}

	if html {
		return Some(format!("API error HTTP {status}: HTML вместо JSON"));
	}

	Some(match detail {
		Some(detail) => format!("API error HTTP {status}: {detail}"),
		None => format!("API error HTTP {status}"),
	})
}

fn extract_json_error_message(body: &[u8]) -> Option<String> {
	let value: Value = serde_json::from_slice(body).ok()?;

	let candidates = [
		"/data/toast/message",
		"/data/message",
		"/data/error/message",
		"/message",
		"/error/message",
		"/error",
	];

	for pointer in candidates {
		if let Some(message) = value.pointer(pointer).and_then(Value::as_str) {
			let message = message.trim();
			if !message.is_empty() {
				return Some(message.chars().take(300).collect());
			}
		}
	}

	None
}

#[cfg(test)]
mod test {
	use super::*;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn detects_html_by_content_type_and_body() {
		assert!(looks_like_html(Some("text/html; charset=utf-8"), b"{}"));
		assert!(looks_like_html(None, b"  \n<!DOCTYPE html><html>..."));
		assert!(looks_like_html(None, b"<html><body>login</body></html>"));
		assert!(!looks_like_html(Some("application/json"), b"{\"data\":{}}"));
		assert!(!looks_like_html(None, b"  [1,2,3]"));
	}

	#[aidoku_test]
	fn html_without_auth_asks_for_login() {
		let message = response_error_message(
			404,
			Some("text/html; charset=utf-8"),
			b"<html>login</html>",
			false,
		)
		.expect("should be error");
		assert!(message.contains("Нужен логин SocialLib"));
		assert!(message.contains("войдите в настройках источника"));
		assert!(message.contains("404"));
	}

	#[aidoku_test]
	fn html_with_auth_asks_for_login() {
		let message =
			response_error_message(200, None, b"<html>login</html>", true).expect("error");
		assert!(message.contains("Нужен логин SocialLib"));
		assert!(message.contains("HTML"));
	}

	#[aidoku_test]
	fn gateway_html_reports_api_error_not_login() {
		let html = b"<html>502 Bad Gateway</html>";
		for authorized in [false, true] {
			let message = response_error_message(502, Some("text/html"), html, authorized)
				.expect("should be error");
			assert_eq!(message, "API error HTTP 502: HTML вместо JSON");
			assert!(!message.contains("Нужен логин"));
		}
	}

	#[aidoku_test]
	fn not_found_html_with_auth_reports_api_error() {
		let message = response_error_message(404, Some("text/html"), b"<html>404</html>", true)
			.expect("should be error");
		assert_eq!(message, "API error HTTP 404: HTML вместо JSON");
	}

	#[aidoku_test]
	fn long_error_message_is_truncated() {
		let long = "ж".repeat(400);
		let body = format!("{{\"message\":\"{long}\"}}");
		let message = response_error_message(500, Some("application/json"), body.as_bytes(), true)
			.expect("should be error");
		let prefix = "API error HTTP 500: ";
		let detail = message.strip_prefix(prefix).expect("prefix");
		assert_eq!(detail.chars().count(), 300);
		assert_eq!(detail, "ж".repeat(300));
	}

	#[aidoku_test]
	fn not_found_toast_without_auth_asks_for_login() {
		let body = br#"{"data":{"toast":{"type":"silent","message":"Not Found"}}}"#;
		let message = response_error_message(404, Some("application/json"), body, false)
			.expect("should be error");
		assert!(message.contains("Нужен логин SocialLib"));
		assert!(message.contains("войдите в настройках источника"));
		assert!(message.contains("404"));
	}

	#[aidoku_test]
	fn not_found_toast_with_auth_reports_api_error() {
		let body = br#"{"data":{"toast":{"type":"silent","message":"Not Found"}}}"#;
		let message = response_error_message(404, Some("application/json"), body, true)
			.expect("should be error");
		assert_eq!(message, "API error HTTP 404: Not Found");
	}

	#[aidoku_test]
	fn server_error_reports_json_detail() {
		let body = br#"{"message":"Upstream timeout"}"#;
		let message = response_error_message(502, Some("application/json"), body, false)
			.expect("should be error");
		assert_eq!(message, "API error HTTP 502: Upstream timeout");
	}

	#[aidoku_test]
	fn unauthorized_status_asks_for_login() {
		let message = response_error_message(401, Some("application/json"), b"{}", false)
			.expect("should be error");
		assert!(message.contains("Нужен логин SocialLib"));
		assert!(message.contains("401"));
	}

	#[aidoku_test]
	fn error_without_detail_uses_status_only() {
		let message = response_error_message(500, Some("application/json"), b"{}", true)
			.expect("should be error");
		assert_eq!(message, "API error HTTP 500");
	}

	#[aidoku_test]
	fn successful_json_has_no_error_message() {
		assert_eq!(
			response_error_message(200, Some("application/json"), b"{\"data\":{}}", false),
			None
		);
	}
}
