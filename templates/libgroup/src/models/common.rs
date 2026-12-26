use aidoku::{
	alloc::{String, string::ToString},
	prelude::*,
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupCover {
	pub thumbnail: Option<String>,
	pub default: String,
	pub md: Option<String>,
	pub orig: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupAgeRestriction {
	pub label: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupMediaType {
	pub label: String,
}

#[derive(Default, Deserialize)]
pub struct LibGroupRating {
	pub average: String,
	pub votes: i32,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupStatus {
	pub label: String,
}

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct LibGroupModerated {
	pub label: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupTag {
	pub name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LibGroupMeta {
	pub has_next_page: Option<bool>,
}

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct LibGroupTeam {
	pub name: String,
}

#[derive(Debug, Default, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct LibGroupRestrictedView {
	pub is_open: bool,
	pub price: Option<serde_json::Value>,
	pub expired_at: Option<String>,
	pub can_open_with_content_key: Option<bool>,
}

impl LibGroupRestrictedView {
	pub fn locked_message(&self) -> String {
		let price = self.price.as_ref().and_then(format_price);
		let expired_at = self.expired_at.as_deref().filter(|s| !s.is_empty());

		match (expired_at, price) {
			(Some(expired_at), Some(price)) => {
				format!("Глава платная/ранняя: откроется {expired_at} (цена: {price})")
			}
			(Some(expired_at), None) => {
				format!("Глава платная/ранняя: откроется {expired_at}")
			}
			(None, Some(price)) => {
				format!("Глава платная/ранняя: недоступна без покупки (цена: {price})")
			}
			(None, None) => String::from("Глава платная/ранняя: недоступна без покупки"),
		}
	}
}

fn format_price(price: &serde_json::Value) -> Option<String> {
	match price {
		serde_json::Value::Null => None,
		serde_json::Value::String(s) if s.is_empty() => None,
		serde_json::Value::String(s) => Some(s.clone()),
		other => Some(other.to_string()),
	}
}

impl LibGroupCover {
	/// Get cover URL based on user preference with fallback logic
	pub fn get_cover_url(&self, quality: &str) -> String {
		match quality {
			"thumbnail" => {
				// thumbnail > default
				self.thumbnail.as_ref().unwrap_or(&self.default).clone()
			}
			"md" => {
				// md > default
				self.md.as_ref().unwrap_or(&self.default).clone()
			}
			"orig" => {
				// orig > md > default
				self.orig
					.as_ref()
					.or(self.md.as_ref())
					.unwrap_or(&self.default)
					.clone()
			}
			_ => {
				// default or unknown quality
				self.default.clone()
			}
		}
	}
}
