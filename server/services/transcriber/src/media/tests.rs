use super::*;

fn archive_with(relative: &str, content: &[u8]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
    dir
}

#[test]
fn a_plain_relative_path_resolves_under_the_archive() {
    let archive = archive_with("example_-1001/media/2026-12/5.ogg", b"x");
    let found = resolve(archive.path(), "example_-1001/media/2026-12/5.ogg").unwrap();
    assert!(found.ends_with("example_-1001/media/2026-12/5.ogg"));
    assert!(found.starts_with(archive.path()));
}

#[test]
fn paths_that_could_leave_the_archive_or_are_not_files_are_refused() {
    let archive = archive_with("chat/media/5.ogg", b"x");
    std::fs::write(archive.path().join("secret"), b"s").unwrap();
    for path in [
        "",
        "../secret",
        "chat/../../secret",
        "/etc/passwd",
        "chat\\media\\5.ogg",
        "chat/media/5.ogg\u{0}",
        "chat/./media/5.ogg",
        "chat/media",
        "chat/media/missing.ogg",
        "C:/Windows/win.ini",
    ] {
        assert!(
            matches!(resolve(archive.path(), path), Err(MediaError::Missing)),
            "{path:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_or_as_the_file_is_never_followed() {
    let archive = archive_with("chat/media/real.ogg", b"x");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("stolen.ogg"), b"s").unwrap();
    std::os::unix::fs::symlink(outside.path(), archive.path().join("chat/linked")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("stolen.ogg"),
        archive.path().join("chat/media/5.ogg"),
    )
    .unwrap();
    assert!(resolve(archive.path(), "chat/linked/stolen.ogg").is_err());
    assert!(resolve(archive.path(), "chat/media/5.ogg").is_err());
    assert!(resolve(archive.path(), "chat/media/real.ogg").is_ok());
}

#[tokio::test]
async fn the_work_folder_exists_while_held_and_is_gone_after() {
    let base = tempfile::tempdir().unwrap();
    let path = {
        let work = WorkDir::create(base.path()).await.unwrap();
        assert!(work.path().is_dir());
        assert!(work.path().starts_with(base.path()));
        std::fs::write(work.path().join("audio.wav"), b"w").unwrap();
        work.path().to_path_buf()
    };
    assert!(!path.exists());
}

#[tokio::test]
async fn two_work_folders_never_collide() {
    let base = tempfile::tempdir().unwrap();
    let a = WorkDir::create(base.path()).await.unwrap();
    let b = WorkDir::create(base.path()).await.unwrap();
    assert_ne!(a.path(), b.path());
}

#[cfg(unix)]
mod tools {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn tool(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[tokio::test]
    async fn the_duration_is_read_from_ffprobes_json() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = config(dir.path());
        config.ffprobe = tool(
            dir.path(),
            "ffprobe",
            r#"echo '{"streams":[{"index":0}],"format":{"duration":"61.250000"}}'"#,
        );
        assert_eq!(
            probe_duration(&config, Path::new("/x.ogg")).await,
            Some(61.25)
        );
    }

    #[tokio::test]
    async fn an_unknown_garbled_or_failing_probe_is_no_duration() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = config(dir.path());
        for body in [
            r#"echo '{"format":{"duration":"N/A"}}'"#,
            r#"echo '{"format":{}}'"#,
            "echo oops",
            "exit 1",
            r#"echo '{"format":{"duration":"-3"}}'"#,
        ] {
            config.ffprobe = tool(dir.path(), "ffprobe", body);
            assert_eq!(
                probe_duration(&config, Path::new("/x.ogg")).await,
                None,
                "{body}"
            );
        }
        config.ffprobe = dir.path().join("absent");
        assert_eq!(probe_duration(&config, Path::new("/x.ogg")).await, None);
    }

    #[tokio::test]
    async fn the_conversion_passes_the_arguments_homedeck_uses_and_reports_failures() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("args.txt");
        let mut config = config(dir.path());
        config.ffmpeg = tool(
            dir.path(),
            "ffmpeg",
            &format!("echo \"$@\" > {}", log.display()),
        );
        to_wav(
            &config,
            Path::new("/in/a.ogg"),
            Path::new("/w/audio.wav"),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&log).unwrap().trim(),
            "-nostdin -v error -y -i /in/a.ogg -map 0:a:0 -vn -ac 1 -ar 16000 -c:a pcm_s16le /w/audio.wav"
        );
        config.ffmpeg = tool(dir.path(), "ffmpeg", "exit 1");
        let failed = to_wav(
            &config,
            Path::new("/in/a.ogg"),
            Path::new("/w/a.wav"),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(failed, Err(MediaError::Convert(reason)) if reason.contains("code 1")));
        config.ffmpeg = dir.path().join("absent");
        let missing = to_wav(
            &config,
            Path::new("/in/a.ogg"),
            Path::new("/w/a.wav"),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(missing, Err(MediaError::Convert(_))));
    }

    #[tokio::test]
    async fn a_cancelled_conversion_is_reported_as_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = config(dir.path());
        config.ffmpeg = tool(dir.path(), "ffmpeg", "sleep 60");
        let cancel = CancellationToken::new();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            stopper.cancel();
        });
        let result = to_wav(
            &config,
            Path::new("/in/a.ogg"),
            Path::new("/w/a.wav"),
            &cancel,
        )
        .await;
        assert!(matches!(result, Err(MediaError::Cancelled)));
    }
}
