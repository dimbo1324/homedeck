use ureq::http::Uri;

use crate::UpdateError;

const EXACT_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "huggingface.co",
];

const DOMAIN_SUFFIXES: &[&str] = &[".huggingface.co", ".hf.co"];

fn refused(url: &str) -> UpdateError {
    UpdateError::HostNotAllowed {
        url: url.chars().take(200).collect(),
    }
}

/// Accepts only an HTTPS URL, without credentials, on the default port, whose host is on
/// the list. Called for the first URL and again for every redirect hop.
pub(crate) fn ensure_allowed(url: &str) -> Result<(), UpdateError> {
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(refused(url));
    }
    let uri: Uri = url.parse().map_err(|_| refused(url))?;
    if !uri
        .scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https"))
    {
        return Err(refused(url));
    }
    let authority = uri.authority().ok_or_else(|| refused(url))?;
    if authority.as_str().contains('@') {
        return Err(refused(url));
    }
    if authority.port_u16().is_some_and(|port| port != 443) {
        return Err(refused(url));
    }
    let host = authority.host().to_ascii_lowercase();
    if host_is_allowed(&host) {
        Ok(())
    } else {
        Err(refused(url))
    }
}

fn host_is_allowed(host: &str) -> bool {
    EXACT_HOSTS.contains(&host)
        || DOMAIN_SUFFIXES
            .iter()
            .any(|suffix| host.len() > suffix.len() && host.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_host_and_subdomain_is_accepted() {
        for url in [
            "https://api.github.com/repos/a/b/releases/latest",
            "https://github.com/a/b/releases/download/v1/x.zip",
            "https://raw.githubusercontent.com/a/b/main/x.json",
            "https://objects.githubusercontent.com/github-production-release-asset/1",
            "https://release-assets.githubusercontent.com/x?sig=1",
            "https://huggingface.co/api/models/a/b?blobs=true",
            "https://cdn-lfs.huggingface.co/repos/ab/cd/ef",
            "https://cas-bridge.xethub.hf.co/xet-bridge-us/1/abc",
            "https://HuggingFace.co/a",
            "https://huggingface.co:443/a",
        ] {
            assert!(ensure_allowed(url).is_ok(), "{url}");
        }
    }

    #[test]
    fn lookalike_hosts_are_refused_at_the_label_boundary() {
        for url in [
            "https://huggingface.co.evil.com/a",
            "https://evilhuggingface.co/a",
            "https://evilhf.co/a",
            "https://hf.co/a",
            "https://xhuggingface.co/a",
            "https://github.com.evil.com/a",
            "https://notgithub.com/a",
            "https://huggingface.co./a",
            "https://.huggingface.co/a",
            "https://gist.githubusercontent.com/a",
        ] {
            assert!(
                matches!(ensure_allowed(url), Err(UpdateError::HostNotAllowed { .. })),
                "{url}"
            );
        }
    }

    #[test]
    fn plain_http_credentials_ports_and_odd_shapes_are_refused() {
        for url in [
            "http://huggingface.co/a",
            "https://huggingface.co@evil.com/a",
            "https://user:pass@huggingface.co/a",
            "https://huggingface.co:8443/a",
            "https://huggingface.co:80/a",
            "ftp://huggingface.co/a",
            "file:///etc/passwd",
            "//huggingface.co/a",
            "/relative/path",
            "https://huggingface.co\\@evil.com/a",
            "https://huggingface.co/a b",
            "https://huggingface.co/\na",
            "",
        ] {
            assert!(
                matches!(ensure_allowed(url), Err(UpdateError::HostNotAllowed { .. })),
                "{url:?}"
            );
        }
    }
}
