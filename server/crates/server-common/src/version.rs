//! The server's version: `[workspace.package] version` of `server/Cargo.toml`, which every
//! crate inherits. `/status`, `hdctl status` and the `starting` log line of every service
//! show it, and `CHANGELOG.md` names the same one.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::VERSION;

    #[test]
    fn the_version_is_a_dotted_triple_of_numbers() {
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "{VERSION}");
        assert!(parts.iter().all(|part| part.parse::<u32>().is_ok()));
    }

    #[test]
    fn the_changelog_names_this_version_first() {
        let changelog = include_str!("../../../CHANGELOG.md");
        let first = changelog
            .lines()
            .find_map(|line| line.strip_prefix("## ["))
            .and_then(|rest| rest.split_once(']'))
            .map(|(version, _)| version);
        assert_eq!(first, Some(VERSION));
    }
}
