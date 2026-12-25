//! Understands the widget links people copy from the dashboard.

/// Where a widget link points.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    /// `http://host:port`
    origin: String,
    pub token: String,
}

impl Link {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (scheme, rest) = text.split_once("://")?;
        if !matches!(scheme, "http" | "https") {
            return None;
        }
        let (host, path) = rest.split_once('/')?;
        let token = path.strip_prefix("w/")?.split(['/', '?', '#']).next()?;
        if host.is_empty() || token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self { origin: format!("{scheme}://{host}"), token: token.to_owned() })
    }

    pub fn websocket(&self) -> String {
        // "http" becomes "ws" and "https" becomes "wss".
        format!("{}/ws/widget", self.origin.replacen("http", "ws", 1))
    }

    pub fn dashboard(&self) -> String {
        format!("{}/", self.origin)
    }

    pub fn page(&self) -> String {
        format!("{}/w/{}", self.origin, self.token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_from_the_dashboard_are_understood() {
        let link = Link::parse(" http://192.168.1.4:7373/w/abc123/bpm.txt\n").unwrap();
        assert_eq!(link.websocket(), "ws://192.168.1.4:7373/ws/widget");
        assert_eq!(link.token, "abc123");
        assert_eq!(link.page(), "http://192.168.1.4:7373/w/abc123");
        assert_eq!(Link::parse("https://hr.example/w/ff").unwrap().websocket(), "wss://hr.example/ws/widget");
    }

    #[test]
    fn anything_else_is_not_a_link() {
        for bad in
            ["", "http://localhost:7373/", "file:///w/abc", "localhost:7373/w/abc", "http://h/w/", "http://h/w/xyz"]
        {
            assert_eq!(Link::parse(bad), None, "{bad}");
        }
    }
}
