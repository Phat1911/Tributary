use std::collections::{BTreeMap, HashMap};
use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The supplier completion-count mismatch tolerance defaults to two percent.
pub const DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT: i64 = 2;

pub trait Tokenizer: Send + Sync {
    fn try_count(&self, text: &str) -> Result<u64, TokenizerError>;
}

pub struct HuggingFaceTokenizer {
    inner: tokenizers::Tokenizer,
}

impl HuggingFaceTokenizer {
    fn from_bytes(bytes: &[u8]) -> Result<Self, TokenizerError> {
        let inner = tokenizers::Tokenizer::from_bytes(bytes)
            .map_err(|err| TokenizerError(format!("invalid tokenizer JSON: {err}")))?;
        Ok(Self { inner })
    }
}

impl Tokenizer for HuggingFaceTokenizer {
    fn try_count(&self, text: &str) -> Result<u64, TokenizerError> {
        let encoding = self
            .inner
            .encode(text, false)
            .map_err(|err| TokenizerError(format!("tokenizer encode failed: {err}")))?;
        Ok(u64::try_from(encoding.get_ids().len()).unwrap_or(u64::MAX))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenizerError(String);

impl Display for TokenizerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TokenizerError {}

#[derive(Deserialize)]
struct RegistryDocument {
    models: Vec<RegistryEntry>,
}

#[derive(Deserialize)]
struct RegistryEntry {
    model_id: String,
    tokenizer_id: String,
    asset_path: PathBuf,
    asset_sha256: String,
    #[serde(default)]
    reasoning: bool,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default, rename = "fixture")]
    _fixture: bool,
}

struct RegisteredModel {
    model_id: String,
    tokenizer_id: String,
    asset_path: PathBuf,
    asset_sha256: String,
    reasoning: bool,
    aliases: Vec<String>,
    loaded: OnceLock<Result<Arc<HuggingFaceTokenizer>, TokenizerError>>,
}

struct RegistryInner {
    models: HashMap<String, RegisteredModel>,
    sha256: String,
}

#[derive(Clone)]
pub struct TokenizerRegistry {
    inner: Arc<RegistryInner>,
}

impl TokenizerRegistry {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, TokenizerError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|err| {
            TokenizerError(format!("tokenizer registry {}: {err}", path.display()))
        })?;
        let registry = Self::parse(&text, path.parent().unwrap_or_else(|| Path::new(".")))?;
        if registry.inner.models.is_empty() {
            return Err(TokenizerError(format!(
                "tokenizer registry {} has no models",
                path.display()
            )));
        }
        Ok(registry)
    }

    fn parse(text: &str, root: &Path) -> Result<Self, TokenizerError> {
        let document: RegistryDocument = toml::from_str(text)
            .map_err(|err| TokenizerError(format!("invalid tokenizer registry: {err}")))?;
        let mut models = HashMap::new();
        let mut names = HashMap::new();
        for entry in document.models {
            for name in std::iter::once(&entry.model_id).chain(entry.aliases.iter()) {
                if names
                    .insert(name.to_lowercase(), entry.model_id.clone())
                    .is_some()
                {
                    return Err(TokenizerError(format!(
                        "duplicate tokenizer model name or alias for {name}"
                    )));
                }
            }
            let registered = RegisteredModel {
                model_id: entry.model_id.clone(),
                tokenizer_id: entry.tokenizer_id,
                asset_path: root.join(entry.asset_path),
                asset_sha256: entry.asset_sha256,
                reasoning: entry.reasoning,
                aliases: entry.aliases,
                loaded: OnceLock::new(),
            };
            if models.insert(entry.model_id.clone(), registered).is_some() {
                return Err(TokenizerError(format!(
                    "duplicate tokenizer registration for {}",
                    entry.model_id
                )));
            }
        }
        Ok(Self {
            inner: Arc::new(RegistryInner {
                models,
                sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
            }),
        })
    }

    pub fn open_default() -> Result<Self, TokenizerError> {
        if let Some(path) = std::env::var_os("TRIBUTARY_TOKENIZER_REGISTRY") {
            return Self::open(PathBuf::from(path));
        }
        Self::parse(
            include_str!("../tokenizers.toml"),
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )
    }

    pub fn sha256(&self) -> &str {
        &self.inner.sha256
    }

    pub fn verify_all(&self) -> Result<(), TokenizerError> {
        if self.inner.models.is_empty() {
            return Err(TokenizerError(
                "tokenizer registry has no models".to_string(),
            ));
        }
        let mut model_ids: Vec<_> = self.inner.models.keys().collect();
        model_ids.sort();
        for model_id in model_ids {
            self.prepare(model_id)?;
        }
        Ok(())
    }

    pub fn prepare(&self, model_id: &str) -> Result<Option<PreparedTokenizer>, TokenizerError> {
        let Some(model) = self.inner.models.get(model_id).or_else(|| {
            self.inner.models.iter().find_map(|(canonical, model)| {
                (canonical.eq_ignore_ascii_case(model_id)
                    || model
                        .aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(model_id)))
                .then_some(model)
            })
        }) else {
            return Ok(None);
        };
        let tokenizer = model
            .loaded
            .get_or_init(|| load_verified(&model.asset_path, &model.asset_sha256))
            .clone()?;
        Ok(Some(PreparedTokenizer {
            model_id: model.model_id.clone(),
            aliases: model.aliases.clone(),
            tokenizer_id: model.tokenizer_id.clone(),
            tokenizer,
            reasoning: model.reasoning,
        }))
    }
}

pub fn verify_registry(path: impl AsRef<Path>) -> Result<(), TokenizerError> {
    TokenizerRegistry::open(path)?.verify_all()
}

pub fn derive_image_registry(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
) -> Result<(), TokenizerError> {
    let source = source.as_ref();
    let output = output.as_ref();
    TokenizerRegistry::open(source)?;
    let text = std::fs::read_to_string(source)
        .map_err(|err| TokenizerError(format!("tokenizer registry {}: {err}", source.display())))?;
    let mut document: toml::Value = toml::from_str(&text)
        .map_err(|err| TokenizerError(format!("invalid tokenizer registry: {err}")))?;
    let models = document
        .get_mut("models")
        .and_then(toml::Value::as_array_mut)
        .ok_or_else(|| TokenizerError("tokenizer registry has no models".to_string()))?;
    models.retain(|entry| {
        !entry
            .get("fixture")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    });
    let rendered = toml::to_string(&document)
        .map_err(|err| TokenizerError(format!("image registry serialization: {err}")))?;
    let derived = format!("# GENERATED FROM tokenizers.toml\n{rendered}");
    TokenizerRegistry::parse(&derived, source.parent().unwrap_or_else(|| Path::new(".")))?
        .verify_all()?;
    let name = output.file_name().ok_or_else(|| {
        TokenizerError(format!("invalid image registry path {}", output.display()))
    })?;
    let temporary = output.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    if let Err(err) = std::fs::write(&temporary, &derived) {
        let _ = std::fs::remove_file(&temporary);
        return Err(TokenizerError(format!(
            "write image registry {}: {err}",
            output.display()
        )));
    }
    if let Err(err) = std::fs::rename(&temporary, output) {
        let _ = std::fs::remove_file(&temporary);
        return Err(TokenizerError(format!(
            "install image registry {}: {err}",
            output.display()
        )));
    }
    Ok(())
}

fn load_verified(
    path: &Path,
    expected_sha256: &str,
) -> Result<Arc<HuggingFaceTokenizer>, TokenizerError> {
    let bytes = std::fs::read(path)
        .map_err(|err| TokenizerError(format!("tokenizer asset {}: {err}", path.display())))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected_sha256 {
        return Err(TokenizerError(format!(
            "tokenizer asset {} failed sha256 verification",
            path.display()
        )));
    }
    HuggingFaceTokenizer::from_bytes(&bytes).map(Arc::new)
}

#[derive(Clone)]
pub struct PreparedTokenizer {
    model_id: String,
    aliases: Vec<String>,
    tokenizer_id: String,
    tokenizer: Arc<HuggingFaceTokenizer>,
    reasoning: bool,
}

impl PreparedTokenizer {
    pub fn tokenizer_id(&self) -> &str {
        &self.tokenizer_id
    }

    pub fn reasoning(&self) -> bool {
        self.reasoning
    }

    pub fn matches_model(&self, model_id: &str) -> bool {
        self.model_id.eq_ignore_ascii_case(model_id)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(model_id))
    }

    pub fn try_count(&self, text: &str) -> Result<u64, TokenizerError> {
        self.tokenizer.try_count(text)
    }

    pub fn count(&self, text: &str) -> u64 {
        self.try_count(text)
            .expect("verified tokenizer failed to encode text")
    }
}

pub fn try_count_prompt(
    tokenizer: &PreparedTokenizer,
    body: &Value,
) -> Result<u64, TokenizerError> {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .try_fold(0_u64, |total, message| {
            let count = match message.get("content") {
                Some(Value::String(text)) => tokenizer.try_count(text)?,
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .try_fold(0_u64, |sum, text| {
                        Ok(sum.saturating_add(tokenizer.try_count(text)?))
                    })?,
                _ => 0,
            };
            Ok(total.saturating_add(count))
        })
}

pub fn try_count_forwarded_prompt(
    tokenizer: &PreparedTokenizer,
    body: &Value,
) -> Result<u64, TokenizerError> {
    let mut total = try_count_prompt(tokenizer, body)?;
    for message in body
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(name) = message.get("name").and_then(Value::as_str) {
            total = total.saturating_add(tokenizer.try_count(name)?);
        }
    }
    for field in ["tools", "functions", "response_schema"] {
        if let Some(value) = body.get(field) {
            total = total.saturating_add(tokenizer.try_count(&value.to_string())?);
        }
    }
    if let Some(format) = body
        .get("response_format")
        .filter(|format| format.get("json_schema").is_some() || format.get("schema").is_some())
    {
        total = total.saturating_add(tokenizer.try_count(&format.to_string())?);
    }
    Ok(total)
}

pub fn prompt_media_parts(body: &Value) -> i64 {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|message| message.get("content").and_then(Value::as_array))
        .flatten()
        .filter(|part| {
            part.get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| {
                    kind == "file" || kind.contains("image") || kind.contains("audio")
                })
        })
        .count()
        .try_into()
        .unwrap_or(i64::MAX)
}

pub fn character_count(text: &str) -> i64 {
    let (single, other) = text.chars().fold((0_i64, 0_i64), |(single, other), ch| {
        if is_single_character_script(ch) {
            (single.saturating_add(1), other)
        } else {
            (single, other.saturating_add(1))
        }
    });
    single.saturating_add(other.saturating_add(3) / 4)
}

fn is_single_character_script(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x11ff | 0x2e80..=0x303e | 0x3040..=0x30ff |
        0x3130..=0x318f | 0x31f0..=0x31ff | 0x3400..=0x4dbf |
        0x4e00..=0x9fff | 0xa960..=0xa97f | 0xac00..=0xd7af |
        0xd7b0..=0xd7ff | 0xf900..=0xfaff | 0xff00..=0xffef |
        0x20000..=0x3134f)
}

pub fn character_count_prompt(body: &Value) -> i64 {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .fold(0_i64, |total, message| {
            let count = match message.get("content") {
                Some(Value::String(text)) => character_count(text),
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .fold(0_i64, |sum, text| sum.saturating_add(character_count(text))),
                _ => 0,
            };
            total.saturating_add(count)
        })
}

pub fn character_count_forwarded_prompt(body: &Value) -> i64 {
    let mut total = character_count_prompt(body);
    for message in body
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(name) = message.get("name").and_then(Value::as_str) {
            total = total.saturating_add(character_count(name));
        }
    }
    for field in ["tools", "functions", "response_schema"] {
        if let Some(value) = body.get(field) {
            total = total.saturating_add(character_count(&value.to_string()));
        }
    }
    if let Some(format) = body
        .get("response_format")
        .filter(|format| format.get("json_schema").is_some() || format.get("schema").is_some())
    {
        total = total.saturating_add(character_count(&format.to_string()));
    }
    total
}

#[derive(Default)]
struct ChoiceText {
    text: String,
    open_field: Option<&'static str>,
}

#[derive(Default)]
struct CallText {
    name: String,
    arguments: String,
}

// A-097 A-098 A-100 A-101 A-111
#[derive(Default)]
pub struct CompletionExtractor {
    choices: BTreeMap<i64, ChoiceText>,
    calls: BTreeMap<(i64, i64), CallText>,
    answer_uncounted: bool,
}

impl CompletionExtractor {
    pub fn ingest(&mut self, choice_index: i64, message: &Value) {
        if let Some(content) = message.get("content") {
            match content {
                Value::String(text) => self.append(choice_index, "content", text),
                Value::Array(parts) => {
                    for part in parts {
                        let text = part.get("text").and_then(|text| match text {
                            Value::String(text) => Some(text.as_str()),
                            Value::Object(object) => object.get("value").and_then(Value::as_str),
                            _ => None,
                        });
                        if let Some(text) = text {
                            let choice = self.choices.entry(choice_index).or_default();
                            append_counted_text(&mut choice.text, text);
                            choice.open_field = None;
                        }
                    }
                }
                _ => {}
            }
        }
        for (field, value) in [
            ("reasoning_content", message.get("reasoning_content")),
            ("reasoning", message.get("reasoning")),
            ("refusal", message.get("refusal")),
            ("audio_transcript", message.pointer("/audio/transcript")),
        ] {
            if let Some(text) = value.and_then(Value::as_str) {
                self.append(choice_index, field, text);
            }
        }
        if message
            .pointer("/audio/data")
            .is_some_and(|data| !data.is_null())
            && message
                .pointer("/audio/transcript")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        {
            self.answer_uncounted = true;
        }
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for (position, call) in calls.iter().enumerate() {
                let index = crate::choice_index(call.get("index")).unwrap_or(position as i64);
                self.ingest_call(choice_index, index, call);
            }
        }
        if let Some(call) = message.get("function_call") {
            self.ingest_call(choice_index, -1, call);
        }
    }

    pub fn text(&self) -> String {
        let mut text = String::new();
        for choice in self.choices.values() {
            append_counted_text(&mut text, &choice.text);
        }
        for call in self.calls.values() {
            append_tool_call_text(&mut text, &call.name, &call.arguments);
        }
        text
    }

    pub fn answer_uncounted(&self) -> bool {
        self.answer_uncounted
    }

    fn append(&mut self, choice_index: i64, field: &'static str, fragment: &str) {
        let fragment = fragment.replace('\u{fffd}', "");
        let choice = self.choices.entry(choice_index).or_default();
        if choice.open_field == Some(field) {
            choice.text.push_str(&fragment);
        } else {
            append_counted_text(&mut choice.text, &fragment);
        }
        choice.open_field = Some(field);
    }

    fn ingest_call(&mut self, choice_index: i64, index: i64, call: &Value) {
        let accumulated = self.calls.entry((choice_index, index)).or_default();
        if let Some(name) = call
            .pointer("/function/name")
            .or_else(|| call.get("name"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            accumulated.name = name.to_string();
        }
        if let Some(arguments) = call
            .pointer("/function/arguments")
            .or_else(|| call.get("arguments"))
            .filter(|arguments| !arguments.is_null())
        {
            match arguments {
                Value::String(arguments) => accumulated.arguments.push_str(arguments),
                arguments => accumulated.arguments.push_str(&arguments.to_string()),
            }
        }
    }
}

pub fn choice_index(index: Option<&Value>) -> Option<i64> {
    match index {
        Some(Value::Number(number)) => number.as_i64().or_else(|| {
            number.as_f64().and_then(|index| {
                (index.is_finite()
                    && index.fract() == 0.0
                    && index >= i64::MIN as f64
                    && index <= i64::MAX as f64)
                    .then_some(index as i64)
            })
        }),
        _ => None,
    }
}

pub fn parse_response_json(text: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&replace_lone_surrogate_escapes(text))
}

fn replace_lone_surrogate_escapes(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    let mut in_string = false;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            in_string = !in_string;
            output.push(bytes[index]);
            index += 1;
        } else if in_string && bytes[index] == b'\\' && index + 1 < bytes.len() {
            if bytes[index + 1] == b'u'
                && index + 6 <= bytes.len()
                && let Some(code) = hex_surrogate(&bytes[index + 2..index + 6])
            {
                if (0xd800..0xdc00).contains(&code) {
                    if index + 12 <= bytes.len()
                        && bytes[index + 6] == b'\\'
                        && bytes[index + 7] == b'u'
                        && hex_surrogate(&bytes[index + 8..index + 12])
                            .is_some_and(|low| (0xdc00..0xe000).contains(&low))
                    {
                        output.extend_from_slice(&bytes[index..index + 12]);
                        index += 12;
                    } else {
                        output.extend_from_slice(b"\\ufffd");
                        index += 6;
                    }
                } else if (0xdc00..0xe000).contains(&code) {
                    output.extend_from_slice(b"\\ufffd");
                    index += 6;
                } else {
                    output.extend_from_slice(&bytes[index..index + 6]);
                    index += 6;
                }
                continue;
            }
            output.extend_from_slice(&bytes[index..index + 2]);
            index += 2;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).expect("JSON sanitization preserves UTF-8")
}

fn hex_surrogate(bytes: &[u8]) -> Option<u16> {
    u16::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()
}

pub fn completion_is_outside_tolerance(gateway: i64, supplier: i64) -> bool {
    let gateway = i128::from(gateway);
    let supplier = i128::from(supplier);
    (gateway - supplier).abs() * 100
        > gateway * i128::from(DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT)
}

pub fn append_counted_text(text: &mut String, fragment: &str) {
    if !text.is_empty() && !fragment.is_empty() {
        text.push(' ');
    }
    text.push_str(fragment);
}

pub fn append_tool_call_text(text: &mut String, name: &str, arguments: &str) {
    append_counted_text(text, &format!("{name} {arguments}"));
}

pub fn declared_reasoning_tokens(usage: &Value) -> Option<i64> {
    usage
        .pointer("/completion_tokens_details/reasoning_tokens")
        .and_then(Value::as_i64)
}

pub fn effective_completion_tokens(
    supplier: i64,
    gateway: Option<i64>,
    reasoning: Option<i64>,
) -> i64 {
    let Some(visible) = gateway else {
        return supplier;
    };
    let trusted = reasoning.filter(|reasoning| *reasoning > 0);
    let expected = visible.saturating_add(trusted.unwrap_or(0));
    let billed = if trusted.is_some() && !completion_is_outside_tolerance(expected, supplier) {
        supplier
    } else {
        expected
    };
    billed.min(expected)
}

pub fn legacy_billed_prompt_tokens(supplier: i64, gateway: Option<i64>, count_source: &str) -> i64 {
    if count_source == "gateway" {
        gateway.unwrap_or(0).max(0)
    } else {
        supplier.max(0)
    }
}

pub fn legacy_billed_completion_tokens(
    supplier: i64,
    gateway: Option<i64>,
    reasoning: Option<i64>,
    count_source: &str,
) -> i64 {
    if count_source != "gateway" {
        return supplier.max(0);
    }
    let supplier = supplier.max(0);
    let visible = gateway.unwrap_or(0).max(0);
    let declared = reasoning.filter(|reasoning| *reasoning >= 0).unwrap_or(0);
    let expected = visible.saturating_add(declared);
    if reasoning.is_some_and(|reasoning| reasoning >= 0)
        && !completion_is_outside_tolerance(expected, supplier)
    {
        supplier
    } else {
        expected
    }
}

pub struct ReconciledCounts {
    pub supplier_prompt_tokens: i64,
    pub supplier_completion_tokens: i64,
    pub trusted_reasoning_tokens: Option<i64>,
    pub billed_prompt_tokens: i64,
    pub billed_completion_tokens: i64,
    pub flags: Vec<String>,
    pub used_character_estimate: bool,
}

pub struct RecountInput {
    pub supplier_prompt: i64,
    pub supplier_completion: i64,
    pub gateway_prompt: Option<i64>,
    pub gateway_completion: Option<i64>,
    pub declared_reasoning: Option<i64>,
    pub completion_limit: Option<i64>,
    pub estimate_tokens: i64,
    pub success: bool,
}

#[derive(Clone, Copy, Default)]
pub struct RecountBounds {
    pub forwarded_prompt: Option<i64>,
    pub prompt_media_parts: i64,
    pub character_prompt: Option<i64>,
    pub character_completion: Option<i64>,
    pub answer_uncounted: bool,
}

// R18 R19 R23 A-102 A-106 A-107 A-109 A-116 A-119 A-126 A-127 A-128
pub fn reconcile_counts(input: RecountInput) -> ReconciledCounts {
    reconcile_counts_with_policy(input, true)
}

pub fn reconcile_counts_with_policy(
    input: RecountInput,
    trust_declared_reasoning: bool,
) -> ReconciledCounts {
    reconcile_counts_with_bounds(input, trust_declared_reasoning, RecountBounds::default())
}

// R22 A-115
pub fn reconcile_counts_with_bounds(
    input: RecountInput,
    trust_declared_reasoning: bool,
    bounds: RecountBounds,
) -> ReconciledCounts {
    let RecountInput {
        supplier_prompt,
        supplier_completion,
        gateway_prompt,
        gateway_completion,
        declared_reasoning,
        completion_limit,
        estimate_tokens,
        success,
    } = input;
    const MAX_SUPPLIER_COUNT: i64 = 1_000_000_000;
    let prompt_valid = (0..=MAX_SUPPLIER_COUNT).contains(&supplier_prompt);
    let completion_valid = (0..=MAX_SUPPLIER_COUNT).contains(&supplier_completion);
    let missing_usage = success
        && gateway_prompt.is_none()
        && gateway_completion.is_none()
        && prompt_valid
        && completion_valid
        && supplier_prompt == 0
        && supplier_completion == 0;
    let supplier_prompt = if prompt_valid { supplier_prompt } else { 0 };
    let supplier_completion = if completion_valid {
        supplier_completion
    } else {
        0
    };
    let visible = gateway_completion.unwrap_or(0).max(0);
    let reasoning_bound = match completion_limit {
        Some(limit) => limit
            .max(0)
            .saturating_sub(visible)
            .clamp(0, MAX_SUPPLIER_COUNT),
        None => 4_096,
    };
    let reasoning_valid =
        declared_reasoning.is_none_or(|declared| (0..=MAX_SUPPLIER_COUNT).contains(&declared));
    let trusted_reasoning = declared_reasoning
        .filter(|declared| {
            trust_declared_reasoning && *declared > 0 && *declared <= MAX_SUPPLIER_COUNT
        })
        .map(|declared| declared.min(reasoning_bound));
    let prompt_ceiling = bounds.forwarded_prompt.map(|forwarded| {
        forwarded
            .max(0)
            .saturating_add(64)
            .saturating_add(4_096_i64.saturating_mul(bounds.prompt_media_parts.max(0)))
    });
    let mut billed_prompt =
        gateway_prompt.map_or(supplier_prompt, |gateway| supplier_prompt.max(gateway));
    if let Some(ceiling) = prompt_ceiling {
        billed_prompt = billed_prompt.min(ceiling);
    }
    let mut billed_completion = match gateway_completion {
        Some(gateway) => {
            effective_completion_tokens(supplier_completion, Some(gateway), trusted_reasoning)
        }
        None => supplier_completion,
    };
    if gateway_prompt.is_none() && gateway_completion.is_none() {
        if bounds.character_prompt.is_some() {
            if missing_usage || !prompt_valid || !completion_valid {
                billed_prompt = billed_prompt.max(bounds.character_prompt.unwrap_or(0));
                if missing_usage || !completion_valid {
                    billed_completion = bounds.character_completion.unwrap_or(0).max(0);
                }
                let reserve = estimate_tokens.max(0);
                billed_prompt = billed_prompt.clamp(0, reserve);
                billed_completion = billed_completion.clamp(0, reserve - billed_prompt);
            }
        } else {
            match (prompt_valid, completion_valid) {
                (false, false) => {
                    billed_prompt = 0;
                    billed_completion = estimate_tokens.max(0);
                }
                (false, true) => {
                    billed_prompt = estimate_tokens
                        .max(0)
                        .saturating_sub(billed_completion)
                        .max(0);
                }
                (true, false) => {
                    billed_completion = estimate_tokens.max(0).saturating_sub(billed_prompt).max(0);
                }
                (true, true) => {}
            }
        }
    }
    let mut flags = Vec::new();
    if !prompt_valid {
        flags.push("supplier_prompt_invalid".to_string());
    }
    if !completion_valid {
        flags.push("supplier_completion_invalid".to_string());
    }
    if gateway_prompt.is_some_and(|gateway| supplier_prompt < gateway) {
        flags.push("supplier_prompt_undercount".to_string());
    }
    if prompt_valid && prompt_ceiling.is_some_and(|ceiling| supplier_prompt > ceiling) {
        flags.push("supplier_prompt_overcount".to_string());
    }
    if missing_usage && bounds.character_prompt.is_some() {
        flags.push("supplier_usage_missing".to_string());
    }
    if bounds.answer_uncounted {
        flags.push("answer_uncounted".to_string());
    }
    let expected =
        gateway_completion.map(|gateway| gateway.saturating_add(trusted_reasoning.unwrap_or(0)));
    if expected
        .is_some_and(|expected| completion_is_outside_tolerance(expected, supplier_completion))
    {
        flags.push("supplier_completion_mismatch".to_string());
    }
    if !reasoning_valid {
        flags.push("reasoning_declared_invalid".to_string());
    } else if declared_reasoning.is_some_and(|declared| declared > 0 && !trust_declared_reasoning) {
        flags.push("reasoning_declared_untrusted".to_string());
    } else if trusted_reasoning.is_some() {
        flags.push("reasoning_declared".to_string());
    }
    if declared_reasoning
        .zip(trusted_reasoning)
        .is_some_and(|(declared, trusted)| declared > trusted)
    {
        flags.push("reasoning_declared_over_limit".to_string());
    }
    if success
        && gateway_prompt.is_none()
        && gateway_completion.is_none()
        && bounds.character_prompt.is_none()
        && billed_prompt.saturating_add(billed_completion) == 0
    {
        billed_completion = estimate_tokens.max(0);
    }
    if !success {
        billed_prompt = 0;
        billed_completion = 0;
        flags.clear();
    }
    ReconciledCounts {
        supplier_prompt_tokens: supplier_prompt,
        supplier_completion_tokens: supplier_completion,
        trusted_reasoning_tokens: trusted_reasoning,
        billed_prompt_tokens: billed_prompt.max(0),
        billed_completion_tokens: billed_completion.max(0),
        flags,
        used_character_estimate: success
            && gateway_prompt.is_none()
            && gateway_completion.is_none()
            && bounds.character_prompt.is_some()
            && (missing_usage || !prompt_valid || !completion_valid),
    }
}

pub fn recount_flags(
    supplier_prompt: i64,
    supplier_completion: i64,
    gateway_prompt: Option<i64>,
    gateway_completion: Option<i64>,
) -> Vec<String> {
    recount_flags_with_reasoning(
        supplier_prompt,
        supplier_completion,
        gateway_prompt,
        gateway_completion,
        None,
    )
}

pub fn recount_flags_with_reasoning(
    supplier_prompt: i64,
    supplier_completion: i64,
    gateway_prompt: Option<i64>,
    gateway_completion: Option<i64>,
    reasoning: Option<i64>,
) -> Vec<String> {
    let mut flags = Vec::new();
    if gateway_prompt.is_some_and(|gateway| supplier_prompt < gateway) {
        flags.push("supplier_prompt_undercount".to_string());
    }
    let expected = gateway_completion.map(|visible| visible.saturating_add(reasoning.unwrap_or(0)));
    if expected
        .is_some_and(|expected| completion_is_outside_tolerance(expected, supplier_completion))
    {
        flags.push("supplier_completion_mismatch".to_string());
    }
    if reasoning.is_some() {
        flags.push("reasoning_declared".to_string());
    }
    flags
}
