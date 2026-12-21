use server_common::config::SECRET_NAMES;

#[test]
fn every_secret_the_check_reports_is_one_the_settings_accept() {
    for name in [
        "bot_token",
        "telegram_session",
        "gemini_api_key",
        "groq_api_key",
        "openrouter_api_key",
        "mistral_api_key",
    ] {
        assert!(SECRET_NAMES.contains(&name), "{name}");
    }
}
