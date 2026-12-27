#[derive(Debug, Clone)]
pub struct Config {
    pub model: String,
    pub api_key_present: bool,
}

impl Config {
    pub fn from_env() -> Self {
        let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());
        let api_key_present = std::env::var_os("OPENAI_API_KEY").is_some_and(|v| !v.is_empty());
        Self {
            model,
            api_key_present,
        }
    }
}
