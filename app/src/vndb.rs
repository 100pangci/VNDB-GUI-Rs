//! VNDB API v2 (kana) client — fetch visual novel info & releases.

use serde_json::{json, Value};

pub const API_BASE: &str = "https://api.vndb.org/kana";

const VN_FIELDS: &str = "id, title, alttitle, titles{lang, title}";
const RELEASE_FIELDS: &str = "id, title, alttitle, released, platforms, \
languages{lang}, producers{name, original, developer}";

// ── Models ─────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct ProducerDto {
    pub name: String,
    pub original: String,
    pub developer: bool,
}

#[derive(Clone, Debug)]
pub struct VNReleaseDto {
    pub id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub released: String,
    pub platforms: Vec<String>,
    pub languages: Vec<String>,
    pub producers: Vec<ProducerDto>,
}

#[derive(Clone, Debug)]
pub struct VNInfoDto {
    pub id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub titles: Vec<Value>,
    pub releases: Vec<VNReleaseDto>,
}

#[derive(Clone, Debug)]
pub struct VNCandidateDto {
    pub id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub titles: Vec<Value>,
}

pub enum SearchOutcome {
    Vn(VNInfoDto),
    Multiple(Vec<VNCandidateDto>),
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

fn array_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

impl ProducerDto {
    fn from_value(v: &Value) -> Self {
        Self {
            name: str_of(v, "name"),
            original: str_of(v, "original"),
            developer: v.get("developer").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

impl VNReleaseDto {
    fn from_value(v: &Value) -> Self {
        let languages = v
            .get("languages")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|l| l.get("lang").and_then(|x| x.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let producers = array_of(v, "producers")
            .iter()
            .map(ProducerDto::from_value)
            .collect();
        Self {
            id: str_of(v, "id"),
            title: str_of(v, "title"),
            alttitle: opt_str(v, "alttitle"),
            released: str_of(v, "released"),
            platforms: v
                .get("platforms")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| p.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            languages,
            producers,
        }
    }
}

impl VNInfoDto {
    fn from_value(v: &Value, releases: Vec<VNReleaseDto>) -> Self {
        Self {
            id: str_of(v, "id"),
            title: str_of(v, "title"),
            alttitle: opt_str(v, "alttitle"),
            titles: array_of(v, "titles").to_vec(),
            releases,
        }
    }
}

impl VNCandidateDto {
    fn from_value(v: &Value) -> Self {
        Self {
            id: str_of(v, "id"),
            title: str_of(v, "title"),
            alttitle: opt_str(v, "alttitle"),
            titles: array_of(v, "titles").to_vec(),
        }
    }
}

// ── Client ────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct VndbClient {
    http: reqwest::blocking::Client,
}

impl VndbClient {
    pub fn new() -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            "application/json".parse().unwrap(),
        );
        headers.insert(reqwest::header::ACCEPT, "application/json".parse().unwrap());
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .default_headers(headers)
            .build()
            .expect("failed to build http client");
        Self { http }
    }

    fn post(&self, endpoint: &str, payload: Value) -> Result<Value, String> {
        let url = format!("{}/{}", API_BASE, endpoint);
        let resp = self.http.post(&url).json(&payload).send().map_err(|e| {
            if e.is_timeout() {
                "请求超时，请检查网络连接。".to_string()
            } else if e.is_connect() {
                "无法连接到 VNDB API，请检查网络连接。".to_string()
            } else {
                format!("网络请求失败：{e}")
            }
        })?;
        let status = resp.status().as_u16();
        match status {
            200 => resp
                .json::<Value>()
                .map_err(|e| format!("解析响应失败：{e}")),
            404 => Err("未找到该视觉小说。".to_string()),
            429 => Err("请求过于频繁，请稍后再试。".to_string()),
            code if code >= 400 => {
                let body = resp.text().unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| {
                        v.get("errors")
                            .and_then(|e| e.get(0))
                            .and_then(|e| e.get("msg"))
                            .and_then(|m| m.as_str())
                            .map(str::to_string)
                    })
                    .unwrap_or(body);
                Err(format!("API 错误 ({code}): {msg}"))
            }
            _ => Err(format!("API 错误 ({status}): 未知状态码")),
        }
    }

    fn normalize_id(raw: &str) -> String {
        let trimmed = raw.trim().to_lowercase();
        if trimmed.starts_with('v') {
            trimmed
        } else {
            format!("v{trimmed}")
        }
    }

    fn fetch_releases(&self, vn_id: &str) -> Result<Vec<VNReleaseDto>, String> {
        let mut releases = Vec::new();
        for page in 1..=5 {
            let data = self.post(
                "release",
                json!({
                    "filters": ["vn", "=", ["id", "=", vn_id]],
                    "fields": RELEASE_FIELDS,
                    "results": 100,
                    "page": page,
                }),
            )?;
            releases.extend(
                array_of(&data, "results")
                    .iter()
                    .map(VNReleaseDto::from_value),
            );
            if !data["more"].as_bool().unwrap_or(false) {
                break;
            }
        }
        Ok(releases)
    }

    pub fn search_vn_by_id(&self, vn_id: &str) -> Result<VNInfoDto, String> {
        let normalized = Self::normalize_id(vn_id);
        let data = self.post(
            "vn",
            json!({
                "filters": ["id", "=", normalized],
                "fields": VN_FIELDS,
            }),
        )?;
        let raw_vn = array_of(&data, "results")
            .first()
            .ok_or_else(|| format!("未找到 ID 为 {normalized} 的视觉小说。"))?;
        Ok(VNInfoDto::from_value(
            raw_vn,
            self.fetch_releases(&normalized)?,
        ))
    }

    pub fn search_vn_candidates(&self, title: &str) -> Result<Vec<VNCandidateDto>, String> {
        let data = self.post(
            "vn",
            json!({
                "filters": ["search", "=", title],
                "fields": VN_FIELDS,
                "results": 10,
            }),
        )?;
        let results = array_of(&data, "results");
        if results.is_empty() {
            return Err(format!("未找到标题包含「{title}」的视觉小说。"));
        }
        Ok(results.iter().map(VNCandidateDto::from_value).collect())
    }

    pub fn search_vn(&self, query: &str) -> Result<SearchOutcome, String> {
        let q = query.trim();
        let lower = q.to_lowercase();
        let rest_digits = lower
            .strip_prefix('v')
            .map(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false);
        let all_digits = !q.is_empty() && q.chars().all(|c| c.is_ascii_digit());
        if rest_digits || all_digits {
            return self.search_vn_by_id(q).map(SearchOutcome::Vn);
        }
        let candidates = self.search_vn_candidates(q)?;
        if candidates.len() > 1 {
            return Ok(SearchOutcome::Multiple(candidates));
        }
        self.fetch_vn_by_id(&candidates[0].id)
            .map(SearchOutcome::Vn)
    }

    pub fn fetch_vn_by_id(&self, vn_id: &str) -> Result<VNInfoDto, String> {
        self.search_vn_by_id(vn_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_decodes_languages_and_producers() {
        let release = VNReleaseDto::from_value(&json!({
            "id": "r1",
            "released": "2025-01",
            "platforms": ["win"],
            "languages": [{"lang": "ja"}, {"lang": "zh-Hans"}],
            "producers": [{"name": "Studio", "developer": true}],
        }));
        assert_eq!(release.id, "r1");
        assert_eq!(release.released, "2025-01");
        assert_eq!(release.platforms, ["win"]);
        assert_eq!(release.languages, ["ja", "zh-Hans"]);
        assert_eq!(release.producers[0].name, "Studio");
        assert!(release.producers[0].developer);
    }
}
