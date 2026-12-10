use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The supplier completion-count mismatch tolerance defaults to two percent.
pub const DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT: i64 = 2;

pub trait Tokenizer: Send + Sync {
    fn count(&self, text: &str) -> u64;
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
    fn count(&self, text: &str) -> u64 {
        let encoding = self
            .inner
            .encode(text, false)
            .expect("verified tokenizer failed to encode text");
        u64::try_from(encoding.get_ids().len()).unwrap_or(u64::MAX)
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
}

struct RegisteredModel {
    tokenizer_id: String,
    asset_path: PathBuf,
    asset_sha256: String,
    loaded: OnceLock<Result<Arc<HuggingFaceTokenizer>, TokenizerError>>,
}

struct RegistryInner {
    models: HashMap<String, RegisteredModel>,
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
        Self::parse(&text, path.parent().unwrap_or_else(|| Path::new(".")))
    }

    fn parse(text: &str, root: &Path) -> Result<Self, TokenizerError> {
        let document: RegistryDocument = toml::from_str(text)
            .map_err(|err| TokenizerError(format!("invalid tokenizer registry: {err}")))?;
        let mut models = HashMap::new();
        for entry in document.models {
            let registered = RegisteredModel {
                tokenizer_id: entry.tokenizer_id,
                asset_path: root.join(entry.asset_path),
                asset_sha256: entry.asset_sha256,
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
            inner: Arc::new(RegistryInner { models }),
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

    pub fn prepare(&self, model_id: &str) -> Result<Option<PreparedTokenizer>, TokenizerError> {
        let Some(model) = self.inner.models.get(model_id) else {
            return Ok(None);
        };
        let tokenizer = model
            .loaded
            .get_or_init(|| load_verified(&model.asset_path, &model.asset_sha256))
            .clone()?;
        Ok(Some(PreparedTokenizer {
            tokenizer_id: model.tokenizer_id.clone(),
            tokenizer,
        }))
    }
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
    tokenizer_id: String,
    tokenizer: Arc<HuggingFaceTokenizer>,
}

impl PreparedTokenizer {
    pub fn tokenizer_id(&self) -> &str {
        &self.tokenizer_id
    }

    pub fn count(&self, text: &str) -> u64 {
        self.tokenizer.count(text)
    }
}

pub fn count_prompt(tokenizer: &PreparedTokenizer, body: &Value) -> u64 {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|message| match message.get("content") {
            Some(Value::String(text)) => tokenizer.count(text),
            Some(Value::Array(parts)) => parts
                .iter()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .fold(0_u64, |sum, text| sum.saturating_add(tokenizer.count(text))),
            _ => 0,
        })
        .fold(0_u64, |sum, count| sum.saturating_add(count))
}

pub fn completion_is_outside_tolerance(gateway: i64, supplier: i64) -> bool {
    let gateway = i128::from(gateway);
    let supplier = i128::from(supplier);
    (gateway - supplier).abs() * 100
        > gateway * i128::from(DEFAULT_COMPLETION_MISMATCH_TOLERANCE_PERCENT)
}

pub fn recount_flags(
    supplier_prompt: i64,
    supplier_completion: i64,
    gateway_prompt: Option<i64>,
    gateway_completion: Option<i64>,
) -> Vec<String> {
    let mut flags = Vec::new();
    if gateway_prompt.is_some_and(|gateway| supplier_prompt < gateway) {
        flags.push("supplier_prompt_undercount".to_string());
    }
    if gateway_completion
        .is_some_and(|gateway| completion_is_outside_tolerance(gateway, supplier_completion))
    {
        flags.push("supplier_completion_mismatch".to_string());
    }
    flags
}
