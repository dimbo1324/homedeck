use clap::Parser;
use clap::error::ErrorKind;

use super::{
    BackupCommand, ChatsCommand, Cli, Command, DigestCommand, JobsCommand, RatingChoice,
    TelegramCommand,
};

fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
    let mut all = vec!["hdctl"];
    all.extend_from_slice(args);
    Cli::try_parse_from(all)
}

fn ok(args: &[&str]) -> Command {
    parse(args).expect("parses").command
}

#[test]
fn a_command_is_required_and_unknown_ones_are_usage_errors() {
    let bare = parse(&[]).expect_err("an error");
    assert_eq!(
        bare.kind(),
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand,
        "help, as a usage error"
    );
    assert_eq!(bare.exit_code(), 2);
    assert_eq!(
        parse(&["frobnicate"]).expect_err("an error").kind(),
        ErrorKind::InvalidSubcommand
    );
    assert_eq!(
        parse(&["status", "--nope"]).expect_err("an error").kind(),
        ErrorKind::UnknownArgument
    );
    assert_eq!(
        parse(&["status", "--nope"])
            .expect_err("an error")
            .exit_code(),
        2
    );
}

#[test]
fn global_flags_work_before_and_after_the_command() {
    let cli = parse(&[
        "--api",
        "http://a:1",
        "--agent",
        "http://b:2",
        "--token",
        "t",
        "--json",
        "status",
    ])
    .expect("parses");
    assert_eq!(
        (
            cli.api.as_str(),
            cli.agent.as_str(),
            cli.token.as_deref(),
            cli.json
        ),
        ("http://a:1", "http://b:2", Some("t"), true)
    );
    let after = parse(&["status", "--json", "--api", "http://c:3"]).expect("parses");
    assert!(after.json);
    assert_eq!(after.api, "http://c:3");
}

#[test]
fn the_default_addresses_are_the_local_ones() {
    let cli = parse(&["status"]).expect("parses");
    if std::env::var_os("CONTROL_API_URL").is_none() {
        assert_eq!(cli.api, "http://localhost:8080");
    }
    if std::env::var_os("AGENT_URL").is_none() {
        assert_eq!(cli.agent, "http://localhost:8090");
    }
    assert!(!cli.json);
}

#[test]
fn status_has_no_arguments() {
    assert!(matches!(ok(&["status"]), Command::Status));
}

#[test]
fn chats_list_add_remove_pause_resume_set() {
    assert!(matches!(
        ok(&["chats", "list"]),
        Command::Chats(ChatsCommand::List)
    ));
    match ok(&[
        "chats",
        "add",
        "@uy_bancos",
        "--name",
        "Bancos",
        "--tags",
        "banks,uy",
        "--local-only",
    ]) {
        Command::Chats(ChatsCommand::Add {
            reference,
            name,
            tags,
            local_only,
        }) => {
            assert_eq!(reference, "@uy_bancos");
            assert_eq!(name.as_deref(), Some("Bancos"));
            assert_eq!(tags, ["banks", "uy"]);
            assert_eq!(local_only, Some(true));
        }
        other => panic!("{other:?}"),
    }
    match ok(&["chats", "add", "@x", "--local-only", "false"]) {
        Command::Chats(ChatsCommand::Add {
            local_only,
            tags,
            name,
            ..
        }) => {
            assert_eq!(local_only, Some(false));
            assert!(tags.is_empty() && name.is_none());
        }
        other => panic!("{other:?}"),
    }
    match ok(&["chats", "add", "@x"]) {
        Command::Chats(ChatsCommand::Add { local_only, .. }) => assert_eq!(local_only, None),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        ok(&["chats", "remove", "@x", "-y"]),
        Command::Chats(ChatsCommand::Remove { yes: true, .. })
    ));
    assert!(matches!(
        ok(&["chats", "remove", "@x"]),
        Command::Chats(ChatsCommand::Remove { yes: false, .. })
    ));
    assert!(matches!(
        ok(&["chats", "pause"]),
        Command::Chats(ChatsCommand::Pause { reference: None })
    ));
    assert!(matches!(
        ok(&["chats", "resume", "@x"]),
        Command::Chats(ChatsCommand::Resume { reference: Some(_) })
    ));
    match ok(&["chats", "set", "@x", "local_only=true", "tags=a,b"]) {
        Command::Chats(ChatsCommand::Set {
            reference,
            assignments,
        }) => {
            assert_eq!(reference, "@x");
            assert_eq!(assignments, ["local_only=true", "tags=a,b"]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn chat_commands_refuse_missing_arguments() {
    assert!(parse(&["chats", "add"]).is_err());
    assert!(parse(&["chats", "remove"]).is_err());
    assert!(parse(&["chats", "set", "@x"]).is_err());
    assert!(parse(&["chats"]).is_err());
}

#[test]
fn telegram_login_logout_dialogs() {
    assert!(matches!(
        ok(&["telegram", "login"]),
        Command::Telegram(TelegramCommand::Login)
    ));
    assert!(matches!(
        ok(&["telegram", "logout"]),
        Command::Telegram(TelegramCommand::Logout { yes: false })
    ));
    assert!(matches!(
        ok(&["telegram", "logout", "--yes"]),
        Command::Telegram(TelegramCommand::Logout { yes: true })
    ));
    assert!(matches!(
        ok(&["telegram", "dialogs"]),
        Command::Telegram(TelegramCommand::Dialogs)
    ));
}

#[test]
fn search_takes_a_query_and_optional_filters() {
    match ok(&[
        "search",
        "cédula",
        "--period",
        "last week",
        "--chat",
        "@x",
        "--limit",
        "5",
    ]) {
        Command::Search(args) => {
            assert_eq!(args.query, "cédula");
            assert_eq!(args.period.as_deref(), Some("last week"));
            assert_eq!(args.chat.as_deref(), Some("@x"));
            assert_eq!(args.limit, 5);
        }
        other => panic!("{other:?}"),
    }
    match ok(&["search", "q"]) {
        Command::Search(args) => assert_eq!((args.limit, args.period, args.chat), (10, None, None)),
        other => panic!("{other:?}"),
    }
    assert!(parse(&["search"]).is_err());
    assert!(parse(&["search", "q", "--limit", "many"]).is_err());
}

#[test]
fn ask_and_hot() {
    match ok(&["ask", "Сколько ждать?", "--period", "month"]) {
        Command::Ask(args) => assert_eq!(
            (args.question.as_str(), args.period.as_deref()),
            ("Сколько ждать?", Some("month"))
        ),
        other => panic!("{other:?}"),
    }
    assert!(matches!(ok(&["hot"]), Command::Hot { period } if period == "week"));
    assert!(matches!(ok(&["hot", "--period", "day"]), Command::Hot { period } if period == "day"));
}

#[test]
fn rate_takes_an_answer_id_and_up_down_or_none() {
    for (word, expected) in [
        ("up", RatingChoice::Up),
        ("down", RatingChoice::Down),
        ("none", RatingChoice::Withdraw),
    ] {
        assert!(matches!(
            ok(&["rate", "41", word]),
            Command::Rate { id: 41, rating } if rating == expected
        ));
    }
    assert_eq!(
        parse(&["rate", "41", "sideways"])
            .expect_err("an error")
            .kind(),
        ErrorKind::InvalidValue
    );
    assert!(parse(&["rate", "abc", "up"]).is_err());
    assert!(parse(&["rate", "41"]).is_err());
}

#[test]
fn digest_subcommands() {
    match ok(&["digest", "create", "--period", "week", "--target", "@c"]) {
        Command::Digest(DigestCommand::Create { period, target }) => {
            assert_eq!(
                (period.as_deref(), target.as_deref()),
                (Some("week"), Some("@c"))
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        ok(&["digest", "list", "--status", "draft"]),
        Command::Digest(DigestCommand::List { status: Some(_) })
    ));
    assert!(matches!(
        ok(&["digest", "show", "7"]),
        Command::Digest(DigestCommand::Show { id: 7 })
    ));
    assert!(matches!(
        ok(&["digest", "approve", "7"]),
        Command::Digest(DigestCommand::Approve { id: 7 })
    ));
    assert!(matches!(
        ok(&["digest", "publish", "7"]),
        Command::Digest(DigestCommand::Publish { id: 7 })
    ));
    assert!(matches!(
        ok(&["digest", "reject", "7"]),
        Command::Digest(DigestCommand::Reject { id: 7 })
    ));
    assert!(parse(&["digest", "show", "seven"]).is_err());
    assert!(parse(&["digest", "approve"]).is_err());
}

#[test]
fn jobs_reindex_and_backup() {
    assert!(matches!(
        ok(&["jobs", "list"]),
        Command::Jobs(JobsCommand::List)
    ));
    assert!(
        matches!(ok(&["jobs", "run", "topics"]), Command::Jobs(JobsCommand::Run { name }) if name == "topics")
    );
    assert!(parse(&["jobs", "run"]).is_err());
    match ok(&["reindex", "--chat", "@x", "--from", "2026-12-01"]) {
        Command::Reindex { chat, from } => assert_eq!(
            (chat.as_deref(), from.as_deref()),
            (Some("@x"), Some("2026-12-01"))
        ),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        ok(&["reindex"]),
        Command::Reindex {
            chat: None,
            from: None
        }
    ));
    assert!(matches!(
        ok(&["backup", "now"]),
        Command::Backup(BackupCommand::Now)
    ));
    assert!(matches!(
        ok(&["backup", "list"]),
        Command::Backup(BackupCommand::List)
    ));
    match ok(&["cleanup", "--logs", "--backups", "-y"]) {
        Command::Cleanup(args) => {
            assert!(args.logs && args.backups && args.yes);
            assert!(!args.database && !args.archive && !args.exports && !args.all);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        ok(&["cleanup", "--all"]),
        Command::Cleanup(args) if args.all && !args.yes
    ));
    assert!(matches!(
        ok(&["backup", "check"]),
        Command::Backup(BackupCommand::Check { id: None })
    ));
    assert!(
        matches!(ok(&["backup", "check", "2026-12-20T03-00-00Z"]), Command::Backup(BackupCommand::Check { id: Some(id) }) if id == "2026-12-20T03-00-00Z")
    );
    assert!(parse(&["backup"]).is_err());
}

#[test]
fn help_and_version_exit_cleanly() {
    assert_eq!(
        parse(&["--help"]).expect_err("help").kind(),
        ErrorKind::DisplayHelp
    );
    assert_eq!(
        parse(&["--version"]).expect_err("version").kind(),
        ErrorKind::DisplayVersion
    );
    assert_eq!(parse(&["--help"]).expect_err("help").exit_code(), 0);
}

#[test]
fn export_has_no_arguments() {
    assert!(matches!(ok(&["export"]), Command::Export));
}

#[test]
fn spending_has_no_arguments() {
    assert!(matches!(ok(&["spending"]), Command::Spending));
}

#[test]
fn doctor_takes_a_deploy_folder_and_the_models_flag() {
    let Command::Doctor(plain) = ok(&["doctor"]) else {
        panic!("expected doctor");
    };
    assert!(plain.deploy_dir.is_none());
    assert!(!plain.models);
    let Command::Doctor(full) = ok(&["doctor", "--models", "--deploy-dir", "server/deploy"]) else {
        panic!("expected doctor");
    };
    assert!(full.models);
    assert_eq!(
        full.deploy_dir.as_deref(),
        Some(std::path::Path::new("server/deploy"))
    );
}

#[test]
fn doctor_takes_the_global_json_flag() {
    assert!(parse(&["doctor", "--json"]).expect("parses").json);
}
