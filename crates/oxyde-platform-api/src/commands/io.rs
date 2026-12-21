/// `\\server` on Windows, `smb://server/` elsewhere.
pub fn is_network_server(path: &str) -> bool {
    if !cfg!(target_os = "windows") {
        return crate::platform::platform().is_remote_uri(path)
            && path.split_once("://").is_some_and(|(scheme, rest)| {
                let server = rest.trim_end_matches('/');
                !scheme.eq_ignore_ascii_case("network")
                    && !server.is_empty()
                    && !server.contains('/')
            });
    }
    path.strip_prefix("\\\\").is_some_and(|tail| {
        let server = tail.trim_end_matches('\\');
        !server.is_empty() && !server.contains(['\\', '/']) && server != "?" && server != "."
    })
}
