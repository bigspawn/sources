use aidoku::{
	AidokuError, Chapter, HashMap, Page, PageContent,
	alloc::{String, Vec, string::ToString, vec},
	prelude::*,
};
use chrono::DateTime;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{
	cdn::get_selected_image_server_url,
	context::Context,
	converters::{convert_html_to_markdown, convert_model_to_markdown},
	endpoints::Url,
	models::common::LibGroupModerated,
};

use super::common::{LibGroupRestrictedView, LibGroupTeam};

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct LibGroupChapterBranch {
	pub id: i32,
	pub branch_id: Option<i32>,
	pub created_at: String,
	pub teams: Vec<LibGroupTeam>,
	pub user: LibGroupChapterBranchUser,
	pub restricted_view: Option<LibGroupRestrictedView>,
	pub moderation: Option<LibGroupModerated>,
}

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct LibGroupChapterBranchUser {
	pub username: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LibGroupBranchesFormat {
	Array(Vec<LibGroupChapterBranch>),
	Object(HashMap<String, LibGroupChapterBranch>),
}

impl LibGroupBranchesFormat {
	fn into_vec(self) -> Vec<LibGroupChapterBranch> {
		match self {
			LibGroupBranchesFormat::Array(vec) => vec,
			LibGroupBranchesFormat::Object(map) => map.into_values().collect(),
		}
	}
}

fn deserialize_branches<'de, D>(deserializer: D) -> Result<Vec<LibGroupChapterBranch>, D::Error>
where
	D: Deserializer<'de>,
{
	LibGroupBranchesFormat::deserialize(deserializer).map(|format| format.into_vec())
}

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct LibGroupChapterListItem {
	pub volume: String,
	pub number: String,
	pub name: Option<String>,
	#[serde(deserialize_with = "deserialize_branches")]
	pub branches: Vec<LibGroupChapterBranch>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupPage {
	pub url: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupChapterData {
	pub pages: Option<Vec<LibGroupPage>>,
	pub content: Option<LibGroupContentType>,
	pub attachments: Vec<LibGroupAttachment>,
	pub restricted_view: Option<LibGroupRestrictedView>,
}

pub enum LibGroupContentType {
	Html(String),
	Model(LibGroupContentModel),
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupContentModel {
	pub content: Option<Vec<LibGroupContentNode>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupContentNode {
	#[serde(rename = "type")]
	pub node_type: String,
	pub content: Option<Vec<LibGroupTextNode>>,
	pub attrs: Option<LibGroupNodeAttrs>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupTextNode {
	pub text: Option<String>,
	pub marks: Option<Vec<LibGroupMark>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupMark {
	#[serde(rename = "type")]
	pub mark_type: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupNodeAttrs {
	pub images: Option<Vec<LibGroupImageAttr>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupImageAttr {
	pub image: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupAttachment {
	pub url: String,
	pub name: Option<String>,
	pub filename: Option<String>,
}

impl Default for LibGroupContentType {
	fn default() -> Self {
		LibGroupContentType::Html(String::new())
	}
}

impl<'de> Deserialize<'de> for LibGroupContentType {
	fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
	where
		D: Deserializer<'de>,
	{
		let value = Value::deserialize(deserializer)?;
		match value {
			Value::String(s) => Ok(LibGroupContentType::Html(s)),
			Value::Object(_) => {
				let model: LibGroupContentModel =
					serde_json::from_value(value).map_err(serde::de::Error::custom)?;
				Ok(LibGroupContentType::Model(model))
			}
			_ => Err(serde::de::Error::custom("Invalid content type")),
		}
	}
}

impl LibGroupChapterListItem {
	pub fn into_chapters(
		self,
		base_url: &str,
		slug_url: &str,
		user_id: &Option<i32>,
	) -> Vec<Chapter> {
		self.branches
			.into_iter()
			.map(|branch| {
				let chapter_number = self.number.parse::<f32>().ok();
				let volume_number = self.volume.parse::<f32>().ok();

				let scanlators: Vec<String> = if branch.teams.is_empty() {
					vec![branch.user.username.clone()]
				} else {
					branch.teams.iter().map(|team| team.name.clone()).collect()
				};

				let locked = branch
					.restricted_view
					.as_ref()
					.map(|rv| !rv.is_open)
					.unwrap_or(false)
					|| branch
						.moderation
						.as_ref()
						.map(|m| m.label == "На модерации")
						.unwrap_or(false);

				Chapter {
					key: branch.id.to_string(),
					title: self.name.clone(),
					chapter_number,
					volume_number,
					date_uploaded: DateTime::parse_from_rfc3339(&branch.created_at)
						.ok()
						.map(|d| d.timestamp()),
					scanlators: Some(scanlators),
					url: Some(Url::chapter_page(
						base_url,
						slug_url,
						volume_number,
						chapter_number,
						branch.branch_id,
						user_id,
					)),
					locked,
					..Default::default()
				}
			})
			.collect()
	}

	pub fn flatten_chapters(
		items: Vec<Self>,
		base_url: &str,
		slug_url: &str,
		user_id: &Option<i32>,
	) -> Vec<Chapter> {
		items
			.into_iter()
			.rev()
			.flat_map(|item| item.into_chapters(base_url, slug_url, user_id))
			.collect()
	}
}

impl LibGroupChapterData {
	pub fn into_pages(self, ctx: &Context) -> aidoku::Result<Vec<Page>> {
		if let Some(restricted) = &self.restricted_view
			&& !restricted.is_open
		{
			return Err(AidokuError::message(restricted.locked_message()));
		}

		if let Some(pages) = self.pages {
			return Ok(pages
				.into_iter()
				.map(|page| Page {
					content: PageContent::url(format!(
						"{}{}",
						get_selected_image_server_url(ctx),
						page.url
					)),
					..Default::default()
				})
				.collect());
		}

		if let Some(content) = self.content {
			let markdown = match content {
				LibGroupContentType::Html(html) => convert_html_to_markdown(&html),
				LibGroupContentType::Model(model) => {
					convert_model_to_markdown(&model, &self.attachments, ctx)
				}
			};

			return Ok(vec![Page {
				content: PageContent::text(markdown),
				..Default::default()
			}]);
		}

		Err(AidokuError::message("В ответе API нет страниц главы"))
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::models::responses::ChapterResponse;
	use aidoku_test::aidoku_test;
	use serde_json::json;

	fn test_context() -> Context {
		Context {
			api_url: "http://fake.api".to_string(),
			base_url: "http://fake.base".to_string(),
			site_id: 1,
			cover_quality: "high".to_string(),
		}
	}

	fn error_message(result: aidoku::Result<Vec<Page>>) -> String {
		match result {
			Err(AidokuError::Message(message)) => message,
			_ => String::new(),
		}
	}

	#[aidoku_test]
	fn restricted_chapter_parses_and_reports_lock() {
		let json = r#"{
			"data": {
				"id": 123,
				"volume": "1",
				"number": "1",
				"restricted_view": {
					"is_open": false,
					"price": 15,
					"expired_at": "2026-12-30T21:00:00.000000Z",
					"can_open_with_content_key": false
				}
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");
		let restricted = data.restricted_view.as_ref().expect("restricted view");

		assert!(!restricted.is_open);
		assert_eq!(restricted.price, Some(json!(15)));
		assert_eq!(
			restricted.expired_at.as_deref(),
			Some("2026-12-30T21:00:00.000000Z")
		);
		assert_eq!(restricted.can_open_with_content_key, Some(false));

		let message = error_message(data.into_pages(&test_context()));
		assert!(message.contains("Глава платная/ранняя"));
		assert!(message.contains("откроется"));
		assert!(message.contains("2026-12-30T21:00:00.000000Z"));
		assert!(message.contains("цена: 15"));
	}

	#[aidoku_test]
	fn restricted_chapter_parses_with_null_price_and_no_expiry() {
		let json = r#"{
			"data": {
				"restricted_view": {
					"is_open": false,
					"price": null
				}
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");
		let restricted = data.restricted_view.as_ref().expect("restricted view");

		assert_eq!(restricted.price, None);
		assert_eq!(restricted.expired_at, None);
		assert_eq!(restricted.can_open_with_content_key, None);

		let message = error_message(data.into_pages(&test_context()));
		assert_eq!(message, "Глава платная/ранняя: недоступна без покупки");
	}

	#[aidoku_test]
	fn restricted_chapter_string_price_has_no_quotes() {
		let json = r#"{
			"data": {
				"restricted_view": {
					"is_open": false,
					"price": "15"
				}
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");

		let message = error_message(data.into_pages(&test_context()));
		assert_eq!(
			message,
			"Глава платная/ранняя: недоступна без покупки (цена: 15)"
		);
	}

	#[aidoku_test]
	fn image_chapter_parses_pages() {
		let json = r#"{
			"data": {
				"pages": [
					{"url": "/1.jpg"},
					{"url": "/2.jpg"}
				]
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");
		let pages = data.pages.as_ref().expect("pages should parse");

		assert_eq!(pages.len(), 2);
		assert_eq!(pages[0].url, "/1.jpg");
		assert_eq!(pages[1].url, "/2.jpg");
		assert!(data.restricted_view.is_none());
	}

	#[aidoku_test]
	fn html_text_chapter_converts_to_page() {
		let json = r#"{
			"data": {
				"content": "<p>Hello</p>",
				"attachments": []
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");
		assert!(data.content.is_some());

		let pages = data.into_pages(&test_context()).unwrap();
		assert_eq!(pages.len(), 1);
	}

	#[aidoku_test]
	fn open_restricted_view_with_pages_parses() {
		let json = r#"{
			"data": {
				"pages": [
					{"url": "/1.jpg"}
				],
				"restricted_view": {
					"is_open": true,
					"price": 15
				}
			}
		}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");
		let restricted = data.restricted_view.as_ref().expect("restricted view");

		assert!(restricted.is_open);
		assert_eq!(restricted.price, Some(json!(15)));
		assert_eq!(data.pages.as_ref().map(Vec::len), Some(1));
	}

	#[aidoku_test]
	fn chapter_without_pages_or_content_errors() {
		let json = r#"{"data": {}}"#;

		let response: ChapterResponse = serde_json::from_str(json).unwrap();
		let data = response.data.expect("data should parse");

		let message = error_message(data.into_pages(&test_context()));
		assert_eq!(message, "В ответе API нет страниц главы");
	}
}
