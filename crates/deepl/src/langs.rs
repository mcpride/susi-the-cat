//! Project languages to DeepL language codes.
//!
//! The codes come from DeepL (`/v3/languages`), so new languages work without an update of Susi.
//! A target language is looked up by its IETF tag (`pt-BR`, `zh-Hant`), then by the variant DeepL
//! offers for it (`en` → `en-US`, `en-GB` for other English regions, `pt` → `pt-PT`, `zh`/`zh-CN`
//! → `zh-Hans`, `zh-TW` → `zh-Hant`, Latin American Spanish → `es-419`), then by the primary
//! language (`de-CH` → `de`). Source languages are primary languages (`en-US` → `en`).

use serde::Serialize;
use serde_json::Value;
use susi_core::lang;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LangInfo {
    /// DeepL's code (`de`, `en-US`, `zh-Hant`; `/v2/languages`: `DE`, `EN-US`).
    pub code: String,
    /// English name.
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Languages {
    pub source: Vec<LangInfo>,
    pub target: Vec<LangInfo>,
}

/// Lower-case subtags of the IETF tag of a project language (`zh.tra` → `zh`, `hant`).
fn subtags(id: &str) -> Vec<String> {
    lang::tag(id).split(['-', '_']).filter(|s| !s.is_empty()).map(str::to_ascii_lowercase).collect()
}

/// Candidates for the target code of a project language, best first.
fn target_candidates(id: &str) -> Vec<String> {
    let tags = subtags(id);
    let Some(primary) = tags.first().cloned() else {
        return Vec::new();
    };
    let rest: Vec<&str> = tags[1..].iter().map(String::as_str).collect();
    let region = rest.iter().find(|s| s.len() == 2 || (s.len() == 3 && s.chars().all(|c| c.is_ascii_digit()))).copied();
    let mut out = vec![tags.join("-")];
    let variant = match primary.as_str() {
        "en" => Some(if region.is_none_or(|r| r == "us") { "en-us" } else { "en-gb" }),
        "pt" => Some(if region == Some("br") { "pt-br" } else { "pt-pt" }),
        "zh" if rest.contains(&"hant") || region.is_some_and(|r| ["tw", "hk", "mo"].contains(&r)) => Some("zh-hant"),
        "zh" => Some("zh-hans"),
        "es" if region.is_some_and(|r| r != "es") => Some("es-419"),
        "no" => Some("nb"),
        _ => None,
    };
    out.extend(variant.map(str::to_string));
    out.push(primary);
    out
}

fn find(list: &[LangInfo], code: &str) -> Option<String> {
    list.iter().find(|l| l.code.eq_ignore_ascii_case(code)).map(|l| l.code.clone())
}

impl Languages {
    /// Parses the answer of `/v3/languages`; `None` if it is not such a list.
    pub fn from_v3(v: &Value) -> Option<Self> {
        let mut out = Languages::default();
        for l in v.as_array()? {
            let info = LangInfo { code: l.get("lang")?.as_str()?.to_string(), name: l.get("name").and_then(Value::as_str).unwrap_or("").to_string() };
            let flag = |k: &str| l.get(k).and_then(Value::as_bool).unwrap_or(false);
            if flag("usable_as_source") {
                out.source.push(info.clone());
            }
            if flag("usable_as_target") {
                out.target.push(info);
            }
        }
        (!out.target.is_empty()).then_some(out)
    }

    /// DeepL's target code for a project language, `None` if DeepL does not translate into it.
    pub fn target_code(&self, id: &str) -> Option<String> {
        target_candidates(id).iter().find_map(|c| find(&self.target, c))
    }

    /// DeepL's source code for a project language.
    pub fn source_code(&self, id: &str) -> Option<String> {
        let primary = subtags(id).into_iter().next()?;
        let primary = if primary == "no" { "nb".to_string() } else { primary };
        find(&self.source, &primary)
    }
}

/// Spelling rules DeepL does not know: Swiss and Liechtenstein German write `ss` for `ß`.
pub fn adapt(id: &str, text: String) -> String {
    let tags = subtags(id);
    match tags.as_slice() {
        [de, region, ..] if de == "de" && (region == "ch" || region == "li") => text.replace('ß', "ss").replace('ẞ', "SS"),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs() -> Languages {
        let v = serde_json::json!([
            {"lang": "de", "name": "German", "usable_as_source": true, "usable_as_target": true},
            {"lang": "en", "name": "English", "usable_as_source": true, "usable_as_target": false},
            {"lang": "en-GB", "name": "English (British)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "en-US", "name": "English (American)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "es", "name": "Spanish", "usable_as_source": true, "usable_as_target": true},
            {"lang": "es-419", "name": "Spanish (Latin American)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "fr", "name": "French", "usable_as_source": true, "usable_as_target": true},
            {"lang": "nb", "name": "Norwegian", "usable_as_source": true, "usable_as_target": true},
            {"lang": "pt-BR", "name": "Portuguese (Brazilian)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "pt-PT", "name": "Portuguese (European)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "pt", "name": "Portuguese", "usable_as_source": true, "usable_as_target": false},
            {"lang": "zh", "name": "Chinese", "usable_as_source": true, "usable_as_target": false},
            {"lang": "zh-Hans", "name": "Chinese (simplified)", "usable_as_source": false, "usable_as_target": true},
            {"lang": "zh-Hant", "name": "Chinese (traditional)", "usable_as_source": false, "usable_as_target": true}
        ]);
        Languages::from_v3(&v).unwrap()
    }

    #[test]
    fn target_codes() {
        let l = langs();
        let code = |id: &str| l.target_code(id);
        assert_eq!(code("de").as_deref(), Some("de"));
        assert_eq!(code("de-CH").as_deref(), Some("de"));
        assert_eq!(code("en").as_deref(), Some("en-US"));
        assert_eq!(code("en-US").as_deref(), Some("en-US"));
        assert_eq!(code("en-GB").as_deref(), Some("en-GB"));
        assert_eq!(code("en-AU").as_deref(), Some("en-GB"));
        assert_eq!(code("pt").as_deref(), Some("pt-PT"));
        assert_eq!(code("pt-BR").as_deref(), Some("pt-BR"));
        assert_eq!(code("zh").as_deref(), Some("zh-Hans"));
        assert_eq!(code("zh-CN").as_deref(), Some("zh-Hans"));
        assert_eq!(code("zh-TW").as_deref(), Some("zh-Hant"));
        assert_eq!(code("zh.tra").as_deref(), Some("zh-Hant"));
        assert_eq!(code("es-MX").as_deref(), Some("es-419"));
        assert_eq!(code("es").as_deref(), Some("es"));
        assert_eq!(code("no").as_deref(), Some("nb"));
        assert_eq!(code("fr-CA").as_deref(), Some("fr"));
        assert_eq!(code("qps"), None);
        assert_eq!(code("ga"), None);
    }

    #[test]
    fn source_codes() {
        let l = langs();
        assert_eq!(l.source_code("en-US").as_deref(), Some("en"));
        assert_eq!(l.source_code("zh.tra").as_deref(), Some("zh"));
        assert_eq!(l.source_code("pt-BR").as_deref(), Some("pt"));
        assert_eq!(l.source_code("ga"), None);
        assert_eq!(Languages::from_v3(&serde_json::json!({"message": "x"})), None);
    }

    #[test]
    fn swiss_spelling() {
        assert_eq!(adapt("de-CH", "Grüße, Straße".into()), "Grüsse, Strasse");
        assert_eq!(adapt("de", "Straße".into()), "Straße");
        assert_eq!(adapt("de-AT", "Straße".into()), "Straße");
    }
}
