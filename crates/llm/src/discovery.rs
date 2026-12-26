//! athena: automatic model discovery for OpenAI-compatible providers.
//!
//! `GET {base_url}/models` lists every model a provider serves. OpenRouter (and some others)
//! include context length, pricing and capabilities per model; when a field is missing, the
//! bundled canonical catalog fills it in by matching the model id.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api_client::ApiClient;
use crate::canonical::{map_to_canonical_model, CanonicalModelRegistry, Modality};
use crate::errors::ProviderError;
use crate::openai_compatible::handle_response_openai_compat;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub name: Option<String>,
    /// The readable name the endpoint itself gave (`name` may be the catalog's).
    #[serde(default)]
    pub given_name: Option<String>,
    pub context_length: Option<usize>,
    pub max_output_tokens: Option<usize>,
    /// USD per million input tokens.
    pub input_price: Option<f64>,
    /// USD per million output tokens.
    pub output_price: Option<f64>,
    pub supports_tools: Option<bool>,
    pub supports_reasoning: Option<bool>,
    pub supports_vision: Option<bool>,
}

/// The provider name used to look models up in the canonical catalog, from the base URL.
pub fn catalog_provider_for(base_url: &str) -> &'static str {
    let host = url::Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_lowercase))
        .unwrap_or_default();
    [
        ("openrouter.ai", "openrouter"),
        ("api.openai.com", "openai"),
        ("api.deepseek.com", "deepseek"),
        ("api.x.ai", "xai"),
        ("api.mistral.ai", "mistral"),
        ("api.groq.com", "groq"),
        ("api.together.xyz", "togetherai"),
        ("api.fireworks.ai", "fireworks-ai"),
        ("generativelanguage.googleapis.com", "google"),
        ("api.moonshot.ai", "moonshotai"),
    ]
    .iter()
    .find(|(domain, _)| host == *domain || host.ends_with(&format!(".{domain}")))
    .map(|(_, provider)| *provider)
    .unwrap_or("openai")
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn usize_field(entry: &Value, paths: &[&[&str]]) -> Option<usize> {
    paths.iter().find_map(|path| {
        let value = path.iter().try_fold(entry, |value, key| value.get(key))?;
        number(value).filter(|n| *n > 0.0).map(|n| n as usize)
    })
}

/// Reads the fields different servers put in their `/models` entries.
fn parse_entry(entry: &Value) -> Option<DiscoveredModel> {
    let id = entry.get("id")?.as_str()?.to_string();
    let per_token_to_per_million =
        |value: &Value| number(value).filter(|n| *n >= 0.0).map(|n| n * 1_000_000.0);
    let supported: Option<Vec<&str>> = entry
        .get("supported_parameters")
        .and_then(Value::as_array)
        .map(|params| params.iter().filter_map(Value::as_str).collect());
    let input_modalities: Option<Vec<&str>> = entry
        .pointer("/architecture/input_modalities")
        .and_then(Value::as_array)
        .map(|modalities| modalities.iter().filter_map(Value::as_str).collect());
    let name = entry
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(DiscoveredModel {
        given_name: name.clone(),
        name,
        context_length: usize_field(
            entry,
            &[
                &["context_length"],
                &["max_model_len"],
                &["context_window"],
                &["top_provider", "context_length"],
            ],
        ),
        max_output_tokens: usize_field(
            entry,
            &[
                &["top_provider", "max_completion_tokens"],
                &["max_output_tokens"],
            ],
        ),
        input_price: entry
            .pointer("/pricing/prompt")
            .and_then(per_token_to_per_million),
        output_price: entry
            .pointer("/pricing/completion")
            .and_then(per_token_to_per_million),
        supports_tools: supported.as_ref().map(|params| params.contains(&"tools")),
        supports_reasoning: supported
            .as_ref()
            .map(|params| params.contains(&"reasoning")),
        supports_vision: input_modalities.map(|modalities| modalities.contains(&"image")),
        id,
    })
}

/// Fills fields the endpoint didn't report from the bundled canonical catalog.
fn enrich(model: &mut DiscoveredModel, provider: &str, registry: &CanonicalModelRegistry) {
    let Some(canonical) =
        map_to_canonical_model(provider, &model.id, registry).and_then(|canonical_id| {
            let (provider, name) = canonical_id.split_once('/')?;
            registry.get(provider, name)
        })
    else {
        return;
    };
    model.name.get_or_insert_with(|| canonical.name.clone());
    if model.context_length.is_none() && canonical.limit.context > 0 {
        model.context_length = Some(canonical.limit.context);
    }
    model.max_output_tokens = model.max_output_tokens.or(canonical.limit.output);
    model.input_price = model.input_price.or(canonical.cost.input);
    model.output_price = model.output_price.or(canonical.cost.output);
    model.supports_tools.get_or_insert(canonical.tool_call);
    if let Some(reasoning) = canonical.reasoning {
        model.supports_reasoning.get_or_insert(reasoning);
    }
    model
        .supports_vision
        .get_or_insert(canonical.modalities.input.contains(&Modality::Image));
}

pub fn parse_models_response(
    json: &Value,
    provider: &str,
) -> Result<Vec<DiscoveredModel>, ProviderError> {
    if let Some(error) = json.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(ProviderError::Authentication(message.to_string()));
    }
    let entries = json.get("data").and_then(Value::as_array).ok_or_else(|| {
        ProviderError::RequestFailed("Missing 'data' array in models response".into())
    })?;
    let mut models: Vec<DiscoveredModel> = entries.iter().filter_map(parse_entry).collect();
    if let Ok(registry) = CanonicalModelRegistry::bundled() {
        for model in &mut models {
            enrich(model, provider, &registry);
        }
    }
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

/// Lists every model the provider serves, with whatever metadata is known.
pub async fn list_models(
    client: &ApiClient,
    base_url: &str,
) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let response = client
        .response_get("models")
        .await
        .map_err(|error| ProviderError::RequestFailed(error.to_string()))?;
    let json = handle_response_openai_compat(response).await?;
    parse_models_response(&json, catalog_provider_for(base_url))
}

/// Ollama's OpenAI-compatible `/v1/models` lists bare ids. Its native API (`root` is the server
/// without `/v1`) knows the rest: `/api/show` gives a model's trained context window, the
/// `num_ctx` it was configured with, and its capabilities; `/api/ps` the context a loaded model
/// actually runs with. Does nothing when the server isn't Ollama; says whether it was.
pub async fn enrich_from_ollama(root: &ApiClient, models: &mut [DiscoveredModel]) -> bool {
    let is_ollama = match root.api_get("api/version").await {
        Ok(response) => {
            response.status.is_success()
                && response
                    .payload
                    .as_ref()
                    .is_some_and(|payload| payload.get("version").is_some())
        }
        Err(_) => false,
    };
    if !is_ollama {
        return false;
    }
    let running: std::collections::HashMap<String, usize> = match root.api_get("api/ps").await {
        Ok(response) => response
            .payload
            .as_ref()
            .and_then(|payload| payload.get("models"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|model| {
                Some((
                    model.get("name")?.as_str()?.to_string(),
                    model.get("context_length")?.as_u64()? as usize,
                ))
            })
            .collect(),
        Err(_) => Default::default(),
    };
    for model in models.iter_mut() {
        let payload = serde_json::json!({ "model": model.id });
        if let Ok(response) = root.api_post("api/show", &payload).await {
            if let Some(show) = response.payload.filter(|_| response.status.is_success()) {
                apply_ollama_show(model, &show, running.get(&model.id).copied());
            }
        }
    }
    true
}

/// A successful JSON answer of a server's native API, or nothing.
async fn native_json(root: &ApiClient, path: &str) -> Option<Value> {
    let response = root.api_get(path).await.ok()?;
    response.payload.filter(|_| response.status.is_success())
}

/// LM Studio's OpenAI-compatible `/v1/models` lists bare ids too. Its native `/api/v0/models`
/// says what each model is (`type`: `vlm` takes images, `llm` doesn't) and its context window.
/// Does nothing when the server doesn't answer that; says whether it did.
pub async fn enrich_from_lmstudio(root: &ApiClient, models: &mut [DiscoveredModel]) -> bool {
    let Some(listed) = native_json(root, "api/v0/models").await else {
        return false;
    };
    let Some(entries) = listed.get("data").and_then(Value::as_array) else {
        return false;
    };
    if !entries.iter().any(|entry| entry.get("type").is_some()) {
        return false;
    }
    for model in models.iter_mut() {
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(model.id.as_str()))
        {
            apply_lmstudio(model, entry);
        }
    }
    true
}

fn apply_lmstudio(model: &mut DiscoveredModel, entry: &Value) {
    match entry.get("type").and_then(Value::as_str) {
        Some("vlm") => model.supports_vision = Some(true),
        Some("llm") => model.supports_vision = Some(false),
        _ => {}
    }
    // What a loaded model runs with beats what it could be loaded with, and the catalog's guess.
    let paths: [&[&str]; 2] = [&["loaded_context_length"], &["max_context_length"]];
    if let Some(context) = usize_field(entry, &paths) {
        model.context_length = Some(context);
    }
    if entry
        .get("capabilities")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|c| c.as_str() == Some("tool_use")))
    {
        model.supports_tools = Some(true);
    }
    model.input_price.get_or_insert(0.);
    model.output_price.get_or_insert(0.);
}

/// llama.cpp's `llama-server` says in `/props` whether the model it serves takes images
/// (`modalities.vision`, true with a projector loaded) and its context window. `/props` speaks of
/// one model: nothing is changed when the endpoint lists several. Says whether it answered.
pub async fn enrich_from_llamacpp(root: &ApiClient, models: &mut [DiscoveredModel]) -> bool {
    let Some(props) = native_json(root, "props").await else {
        return false;
    };
    if props.get("default_generation_settings").is_none() {
        return false;
    }
    if let [model] = models {
        apply_llamacpp(model, &props);
    }
    true
}

fn apply_llamacpp(model: &mut DiscoveredModel, props: &Value) {
    if let Some(vision) = props.pointer("/modalities/vision").and_then(Value::as_bool) {
        model.supports_vision = Some(vision);
    }
    if let Some(context) = usize_field(props, &[&["default_generation_settings", "n_ctx"]]) {
        model.context_length = Some(context);
    }
    model.input_price.get_or_insert(0.);
    model.output_price.get_or_insert(0.);
}

/// Whether an endpoint is a server of one's own: this machine, a private network, or a bare
/// host name on the LAN. Only those are asked for the native APIs of LM Studio and llama.cpp.
pub fn is_local_network(base_url: &str) -> bool {
    let Some(url) = url::Url::parse(base_url).ok() else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            !name.contains('.')
                || name.ends_with(".local")
                || name.ends_with(".localhost")
                || name.ends_with(".lan")
        }
        Some(url::Host::Ipv4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                // Carrier-grade NAT space, which Tailscale uses.
                || (a == 100 && (64..128).contains(&b))
        }
        Some(url::Host::Ipv6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        None => false,
    }
}

fn apply_ollama_show(model: &mut DiscoveredModel, show: &Value, running: Option<usize>) {
    let trained = show
        .get("model_info")
        .and_then(Value::as_object)
        .and_then(|info| {
            info.iter()
                .find(|(key, _)| key.ends_with(".context_length"))
                .and_then(|(_, value)| value.as_u64())
        })
        .map(|tokens| tokens as usize);
    let configured = show
        .get("parameters")
        .and_then(Value::as_str)
        .and_then(|parameters| {
            parameters.lines().find_map(|line| {
                let mut parts = line.split_whitespace();
                (parts.next() == Some("num_ctx"))
                    .then(|| parts.next()?.parse::<usize>().ok())
                    .flatten()
            })
        });
    // What the server runs the model with beats what the catalog guessed from its name.
    if let Some(context) = running.or(configured).or(trained) {
        model.context_length = Some(context);
    }
    if let Some(capabilities) = show.get("capabilities").and_then(Value::as_array) {
        let has = |name: &str| capabilities.iter().any(|c| c.as_str() == Some(name));
        model.supports_tools = Some(has("tools"));
        model.supports_reasoning = Some(has("thinking"));
        model.supports_vision = Some(has("vision"));
    }
    // A local server costs nothing per token.
    model.input_price.get_or_insert(0.);
    model.output_price.get_or_insert(0.);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ollama_show_fills_context_and_capabilities() {
        let show = json!({
            "parameters": "temperature 0.7\nnum_ctx 16384",
            "model_info": {"qwen3.context_length": 40960},
            "capabilities": ["completion", "tools", "thinking"],
        });
        let mut model = DiscoveredModel {
            id: "qwen3:8b".into(),
            ..Default::default()
        };
        apply_ollama_show(&mut model, &show, None);
        assert_eq!(model.context_length, Some(16384));
        assert_eq!(model.supports_tools, Some(true));
        assert_eq!(model.supports_reasoning, Some(true));
        assert_eq!(model.supports_vision, Some(false));
        assert_eq!(model.input_price, Some(0.));
        // A loaded model's real context wins.
        apply_ollama_show(&mut model, &show, Some(32768));
        assert_eq!(model.context_length, Some(32768));
        // Without num_ctx, the trained window.
        let show = json!({"model_info": {"llama.context_length": 131072}});
        apply_ollama_show(&mut model, &show, None);
        assert_eq!(model.context_length, Some(131072));
    }

    #[test]
    fn lm_studio_and_llama_cpp_say_whether_a_model_takes_images() {
        let mut model = DiscoveredModel {
            id: "qwen2.5-vl-7b".into(),
            ..Default::default()
        };
        apply_lmstudio(
            &mut model,
            &json!({"type": "vlm", "max_context_length": 128000, "loaded_context_length": 8192}),
        );
        assert_eq!(model.supports_vision, Some(true));
        assert_eq!(model.context_length, Some(8192));
        apply_lmstudio(&mut model, &json!({"type": "llm"}));
        assert_eq!(model.supports_vision, Some(false));
        apply_llamacpp(
            &mut model,
            &json!({"default_generation_settings": {"n_ctx": 4096}, "modalities": {"vision": true}}),
        );
        assert_eq!(model.supports_vision, Some(true));
        assert_eq!(model.context_length, Some(4096));
        // An older server says nothing about images: what was known stays.
        apply_llamacpp(&mut model, &json!({"default_generation_settings": {}}));
        assert_eq!(model.supports_vision, Some(true));
    }

    #[test]
    fn only_ones_own_servers_count_as_local() {
        for url in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234/v1",
            "http://[::1]:8080/v1",
            "http://192.168.1.20:8080/v1",
            "http://10.0.0.5/v1",
            "http://172.20.1.1/v1",
            "http://100.101.5.9:1234/v1",
            "http://gpubox:8000/v1",
            "http://gpubox.local:8000/v1",
        ] {
            assert!(is_local_network(url), "{url}");
        }
        for url in [
            "https://openrouter.ai/api/v1",
            "https://api.openai.com/v1",
            "http://8.8.8.8/v1",
            "http://172.32.0.1/v1",
            "not a url",
        ] {
            assert!(!is_local_network(url), "{url}");
        }
    }

    #[test]
    fn parses_openrouter_rich_fields() {
        let response = json!({"data": [{
            "id": "anthropic/claude-sonnet-4.5",
            "name": "Anthropic: Claude Sonnet 4.5",
            "context_length": 1000000,
            "pricing": {"prompt": "0.000003", "completion": "0.000015"},
            "architecture": {"input_modalities": ["text", "image"]},
            "top_provider": {"max_completion_tokens": 64000},
            "supported_parameters": ["tools", "reasoning", "temperature"],
        }]});
        let models = parse_models_response(&response, "openrouter").unwrap();
        let model = &models[0];
        assert_eq!(model.context_length, Some(1_000_000));
        assert_eq!(model.max_output_tokens, Some(64_000));
        assert!((model.input_price.unwrap() - 3.0).abs() < 1e-9);
        assert!((model.output_price.unwrap() - 15.0).abs() < 1e-9);
        assert_eq!(model.supports_tools, Some(true));
        assert_eq!(model.supports_reasoning, Some(true));
        assert_eq!(model.supports_vision, Some(true));
    }

    #[test]
    fn bare_ids_are_listed_and_enriched_from_the_catalog() {
        let response =
            json!({"data": [{"id": "gpt-4o"}, {"id": "my-local-finetune"}, {"id": "gpt-4o"}]});
        let models = parse_models_response(&response, "openai").unwrap();
        assert_eq!(models.len(), 2);
        let known = models.iter().find(|m| m.id == "gpt-4o").unwrap();
        assert!(
            known.context_length.is_some(),
            "catalog should know gpt-4o: {known:?}"
        );
        assert_eq!(known.supports_tools, Some(true));
        let unknown = models.iter().find(|m| m.id == "my-local-finetune").unwrap();
        assert_eq!(unknown.context_length, None);
    }

    #[test]
    fn provider_is_inferred_from_the_base_url() {
        assert_eq!(
            catalog_provider_for("https://openrouter.ai/api/v1"),
            "openrouter"
        );
        assert_eq!(catalog_provider_for("http://localhost:1234/v1"), "openai");
    }

    #[test]
    fn error_payloads_surface_as_errors() {
        let response = json!({"error": {"message": "invalid key"}});
        assert!(parse_models_response(&response, "openai").is_err());
    }
}
