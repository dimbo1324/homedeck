//! Telegram is read-only (I11), held by an allowlist: every request the crate's sources name
//! must be on a short list of reads, and the scanner is shown to refuse a writing one.

use std::path::{Path, PathBuf};

/// The raw requests the crate may build. All are reads, except the pair that copies the
/// login to another data centre (needed to download a file stored there; it changes no chat).
const ALLOWED_REQUESTS: &[&str] = &[
    "messages::GetHistory",
    "messages::GetMessages",
    "channels::GetMessages",
    "messages::CheckChatInvite",
    "upload::GetFile",
    "auth::ExportAuthorization",
    "auth::ImportAuthorization",
];

/// The client methods the crate may call: reads, the sign-in steps, and the person's own
/// logout. Anything else on a client, a send or an edit above all, is refused.
const ALLOWED_CLIENT_METHODS: &[&str] = &[
    "invoke",
    "invoke_in_dc",
    "is_authorized",
    "request_login_code",
    "sign_in",
    "check_password",
    "sign_out",
    "iter_dialogs",
    "resolve_username",
    "stream_updates",
    "get_messages_by_id",
    "clone",
];

/// Names that must not appear anywhere in the sources, whatever the context: a second net
/// under the allowlist, with the writing methods of the library spelled out.
const FORBIDDEN_NAMES: &[&str] = &[
    "send_message",
    "edit_message",
    "delete_messages",
    "forward_messages",
    "join_chat",
    "accept_invite_link",
    "mark_as_read",
    "send_reaction",
    "pin_message",
    "SendMessage",
    "EditMessage",
    "DeleteMessages",
    "ForwardMessages",
    "JoinChannel",
    "ImportChatInvite",
    "ReadHistory",
    "SendReaction",
    "UpdatePinnedMessage",
];

fn is_ident(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// What a source file does that the allowlist does not cover.
fn violations(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let compact: String = source
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    for (at, _) in compact.match_indices("functions::") {
        let rest = &compact[at + "functions::".len()..];
        let request: String = rest
            .chars()
            .take_while(|c| is_ident(*c) || *c == ':')
            .collect();
        if !ALLOWED_REQUESTS.contains(&request.as_str()) {
            found.push(format!("request {request}"));
        }
    }
    for (at, _) in compact.match_indices("client.") {
        let before_ok = compact[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !is_ident(c) || c == 'x');
        let rest = &compact[at + "client.".len()..];
        let method: String = rest.chars().take_while(|c| is_ident(*c)).collect();
        if before_ok
            && rest[method.len()..].starts_with('(')
            && !ALLOWED_CLIENT_METHODS.contains(&method.as_str())
        {
            found.push(format!("client method {method}"));
        }
    }
    for name in FORBIDDEN_NAMES {
        if source.contains(name) {
            found.push(format!("the name {name}"));
        }
    }
    found
}

fn sources() -> Vec<(PathBuf, String)> {
    fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder)
            .expect("a readable folder")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "tests") {
                    continue;
                }
                walk(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    assert!(
        files.len() > 20,
        "the sources were not found under {}",
        root.display()
    );
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("a source file");
            (
                path.strip_prefix(&root).expect("under src").to_path_buf(),
                text,
            )
        })
        .collect()
}

#[test]
fn the_crate_never_calls_a_writing_telegram_method() {
    let mut problems = Vec::new();
    for (path, text) in sources() {
        for violation in violations(&text) {
            problems.push(format!("{}: {violation}", path.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "Telegram is read-only (I11):\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_scanner_refuses_what_it_is_there_to_refuse() {
    let writes = [
        "client.invoke(&tl::functions::messages::SendMessage { peer, message })",
        "let request = tl::functions::channels::JoinChannel { channel };",
        "tl::functions::messages::DeleteMessages { revoke: true, id }",
        "tl::functions::messages::ReadHistory { peer, max_id }",
        "client\n    .send_message(peer, \"hello\")\n    .await",
        "self.live()?.client.delete_messages(peer, &ids)",
        "client.mark_as_read(peer)",
        "client.forward_messages(to, &ids, from)",
        "client.accept_invite_link(&hash)",
        "let _ = tl::functions::messages::ImportChatInvite { hash };",
    ];
    for source in writes {
        assert!(
            !violations(source).is_empty(),
            "this was not refused: {source}"
        );
    }
    let reads = [
        "client.invoke(&tl::functions::messages::GetHistory { peer, offset_id })",
        "tl::functions::upload::GetFile { precise: false }",
        "let dialogs = client\n    .iter_dialogs();",
        "client.get_messages_by_id(peer, &ids)",
        "mclient.send_all(1)",
    ];
    for source in reads {
        assert!(
            violations(source).is_empty(),
            "this was refused: {source}: {:?}",
            violations(source)
        );
    }
}

#[test]
fn grammers_is_used_only_in_the_gateway_files() {
    let allowed = [
        "gateway/grammers.rs",
        "gateway/errors.rs",
        "gateway/download.rs",
        "gateway/raw_view.rs",
        "session.rs",
    ];
    for (path, text) in sources() {
        let uses_library = text
            .lines()
            .map(str::trim_start)
            .filter(|line| !line.starts_with("//"))
            .any(|line| line.contains("grammers_"));
        let name = path.to_string_lossy().replace('\\', "/");
        assert!(
            !uses_library || allowed.contains(&name.as_str()),
            "{name} touches the client library"
        );
    }
}

#[test]
fn only_grammers_client_is_declared_and_without_its_default_features() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let own: toml::Table = std::fs::read_to_string(manifest)
        .expect("a manifest")
        .parse()
        .expect("toml");
    let declared: Vec<&String> = own["dependencies"]
        .as_table()
        .expect("a table")
        .keys()
        .filter(|name| name.contains("grammers"))
        .collect();
    assert_eq!(
        declared,
        ["grammers-client"],
        "the library's other crates are re-exported, never declared"
    );

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Cargo.toml");
    let workspace: toml::Table = std::fs::read_to_string(root)
        .expect("the workspace manifest")
        .parse()
        .expect("toml");
    let entry = &workspace["workspace"]["dependencies"]["grammers-client"];
    assert_eq!(entry["version"].as_str(), Some("=0.12.0"));
    assert_eq!(
        entry["default-features"].as_bool(),
        Some(false),
        "its session crate would bring libsql"
    );
}
