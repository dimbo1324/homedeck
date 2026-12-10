use homedeck_core::CancellationToken;
use homedeck_transcribe::{ToolsLayout, catalog};

use crate::{UpdateContext, check};

/// Metadata only, against the real services, with an empty temporary tools folder: no
/// file is downloaded. Run with `cargo test -p homedeck-transcribe-updates -- --ignored
/// --nocapture`.
#[test]
#[ignore = "reaches the real GitHub and Hugging Face services"]
#[allow(clippy::print_stdout)]
fn the_real_services_answer_a_check() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = UpdateContext {
        layout: ToolsLayout::new(dir.path()),
        platform: catalog::current_platform().expect("a platform the catalog describes"),
        installed_engine_version: Box::new(|_| None),
        smoke_test: Box::new(|_, _| Err("not used".to_string())),
    };
    let result = check(&ctx, &CancellationToken::new()).expect("the check");
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
    assert!(!result.engines.is_empty());
    assert!(
        result
            .engines
            .iter()
            .any(|engine| engine.latest_version.is_some())
    );
    assert!(result.files.iter().any(|file| file.latest_sha256.is_some()));
}
