#[derive(Debug, Clone)]
pub struct OpenAiProvider;

impl OpenAiProvider {

    pub fn api_key_present() -> bool {
        std::env::var_os("OPENAI_API_KEY").is_some_and(|v| !v.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_check_does_not_panic() {
        let _ = OpenAiProvider::api_key_present();
    }
}
