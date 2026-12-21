use pretty_assertions::assert_eq;

use super::*;

#[test]
fn a_password_is_percent_encoded_in_the_url() {
    assert_eq!(urlencode("plain-Pass_1.~"), "plain-Pass_1.~");
    assert_eq!(urlencode("p@ss:w/rd#?"), "p%40ss%3Aw%2Frd%23%3F");
    assert_eq!(urlencode("пароль"), "%D0%BF%D0%B0%D1%80%D0%BE%D0%BB%D1%8C");
}

#[test]
fn the_postgres_url_has_every_part_and_the_encoded_password() {
    let env = PostgresEnv {
        host: "postgres".to_string(),
        port: 5432,
        user: "homedeck".to_string(),
        database: "homedeck".to_string(),
        password: SecretString::new("p@ss/word"),
        max_connections: 8,
    };
    assert_eq!(
        env.url().expose(),
        "postgres://homedeck:p%40ss%2Fword@postgres:5432/homedeck"
    );
}

#[test]
fn the_postgres_url_does_not_print_through_debug() {
    let env = PostgresEnv {
        host: "h".to_string(),
        port: 1,
        user: "u".to_string(),
        database: "d".to_string(),
        password: SecretString::new("topsecret"),
        max_connections: 1,
    };
    assert!(!format!("{env:?}").contains("topsecret"));
    assert!(!format!("{:?}", env.url()).contains("topsecret"));
}

#[test]
fn the_data_folders_are_named_under_the_config_directory() {
    let paths = DataPaths {
        archive: "/a".into(),
        config: "/c".into(),
        exports: "/e".into(),
        backups: "/b".into(),
        models: "/m".into(),
        session: "/s".into(),
    };
    assert_eq!(
        paths.server_toml(),
        std::path::PathBuf::from("/c/server.toml")
    );
    assert_eq!(
        paths.chats_toml(),
        std::path::PathBuf::from("/c/chats.toml")
    );
    assert_eq!(
        paths.interests_toml(),
        std::path::PathBuf::from("/c/interests.toml")
    );
    assert_eq!(
        paths.telegram_json(),
        std::path::PathBuf::from("/c/telegram.json")
    );
    assert_eq!(paths.digests_dir(), std::path::PathBuf::from("/e/digests"));
    assert_eq!(
        paths.obsidian_dir(),
        std::path::PathBuf::from("/e/obsidian")
    );
}

#[test]
fn a_blank_variable_counts_as_unset() {
    assert_eq!(
        string_var("HDTEST_SURELY_UNSET_VARIABLE", "fallback"),
        "fallback"
    );
}

#[test]
fn the_secret_names_match_the_compose_file() {
    assert_eq!(secret_names::INTERNAL_TOKEN, "internal_token");
    assert_eq!(secret_names::MCP_TOKEN, "mcp_token");
    assert_eq!(secret_names::LITELLM_KEY, "litellm_key");
}
