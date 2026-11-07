use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;

#[async_trait]
pub trait LLMProvider: Send + Sync {
    async fn generate(
        &self,
        model: &str,
        prompt: &str,
        options: &Value,
    ) -> Result<String, Box<dyn std::error::Error>>;
    async fn list_models(&self) -> Result<Vec<String>, Box<dyn std::error::Error>>;
}

pub struct OpenAICompatibleClient {
    pub base_url: String,
    pub api_key: String,
    client: Client,
}

impl OpenAICompatibleClient {
    pub fn new(base_url: String, api_key: String) -> Self {
        Self {
            base_url,
            api_key,
            client: Client::new(),
        }
    }
}

#[async_trait]
impl LLMProvider for OpenAICompatibleClient {
    async fn generate(
        &self,
        model: &str,
        prompt: &str,
        _options: &Value,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = serde_json::json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt}]
        });

        let resp: serde_json::Value = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?
            .json()
            .await?;

        if let Some(err) = resp.get("error") {
            return Err(format!("API Error: {}", err).into());
        }

        if let Some(content) = resp["choices"][0]["message"]["content"].as_str() {
            Ok(content.to_string())
        } else {
            Err("Failed to parse response".into())
        }
    }

    async fn list_models(&self) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let url = format!("{}/models", self.base_url);
        let resp: serde_json::Value = self
            .client
            .get(&url)
            .bearer_auth(&self.api_key)
            .send()
            .await?
            .json()
            .await?;

        let mut models = Vec::new();
        if let Some(data) = resp["data"].as_array() {
            for item in data {
                if let Some(id) = item["id"].as_str() {
                    models.push(id.to_string());
                }
            }
        }
        Ok(models)
    }
}
