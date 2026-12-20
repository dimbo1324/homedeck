#[cfg(unix)]
use super::*;

#[cfg(unix)]
mod unix {
    use std::time::Duration;

    use super::*;

    async fn sh(script: &str, timeout: Duration, cancel: &CancellationToken) -> io::Result<RunEnd> {
        run(
            Path::new("/bin/sh"),
            &["-c".to_string(), script.to_string()],
            timeout,
            cancel,
        )
        .await
    }

    #[tokio::test]
    async fn a_command_that_succeeds_is_a_success() {
        let end = sh("exit 0", Duration::from_secs(5), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(end, RunEnd::Success);
    }

    #[tokio::test]
    async fn a_failing_command_reports_its_exit_code() {
        let end = sh("exit 7", Duration::from_secs(5), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(end, RunEnd::Failed("exited with code 7".to_string()));
    }

    #[tokio::test]
    async fn a_command_that_runs_too_long_is_killed() {
        let started = std::time::Instant::now();
        let end = sh(
            "sleep 60",
            Duration::from_millis(200),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(end, RunEnd::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn cancelling_kills_the_command() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let end = sh("sleep 60", Duration::from_secs(60), &cancel)
            .await
            .unwrap();
        assert_eq!(end, RunEnd::Cancelled);
    }

    #[tokio::test]
    async fn output_is_discarded_and_a_missing_program_is_an_io_error() {
        let end = sh(
            "echo secret words; echo more >&2",
            Duration::from_secs(5),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(end, RunEnd::Success);
        let missing = run(
            Path::new("/nonexistent/tool"),
            &[],
            Duration::from_secs(1),
            &CancellationToken::new(),
        )
        .await;
        assert!(missing.is_err());
    }

    #[tokio::test]
    async fn standard_output_can_be_collected_and_a_failure_is_an_error() {
        let out = output(
            Path::new("/bin/sh"),
            &["-c".into(), "printf abc".into()],
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(out, b"abc");
        assert!(
            output(
                Path::new("/bin/sh"),
                &["-c".into(), "exit 2".into()],
                Duration::from_secs(5)
            )
            .await
            .is_err()
        );
        let slow = output(
            Path::new("/bin/sh"),
            &["-c".into(), "sleep 30".into()],
            Duration::from_millis(200),
        )
        .await;
        assert_eq!(slow.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
