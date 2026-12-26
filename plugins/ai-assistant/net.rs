// The way to the server with the model, and where it leads: to this computer, into the own network or into the internet. What is
// not allowed is refused here, at the moment of connecting, whatever a name, a redirection or a proxy would say.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// From near to far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Here,
    Network,
    Internet,
}

impl Place {
    pub fn name(self) -> &'static str {
        match self {
            Place::Here => "here",
            Place::Network => "network",
            Place::Internet => "internet",
        }
    }
}

pub fn place_of(address: IpAddr) -> Place {
    match address {
        IpAddr::V4(address) => place_of_v4(address),
        IpAddr::V6(address) => {
            if let Some(address) = address.to_ipv4_mapped() {
                return place_of_v4(address);
            }
            let first = address.segments()[0];
            if address.is_loopback() {
                Place::Here
            } else if first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 {
                Place::Network
            } else {
                Place::Internet
            }
        }
    }
}

fn place_of_v4(address: Ipv4Addr) -> Place {
    let [a, b, ..] = address.octets();
    if address.is_loopback() {
        Place::Here
    } else if address.is_private() || address.is_link_local() || (a == 100 && (64..128).contains(&b)) {
        // (The last one: private networks such as Tailscale.)
        Place::Network
    } else {
        // Also what makes no sense: better too careful.
        Place::Internet
    }
}

/// The farthest of all addresses of a server; None: its name is not known.
pub fn place_of_server(url: &str) -> Option<Place> {
    let uri: Uri = url.parse().ok()?;
    let host = uri.host()?.trim_start_matches('[').trim_end_matches(']').to_string();
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("https") { 443 } else { 80 });
    (host.as_str(), port).to_socket_addrs().ok()?.map(|address| place_of(address.ip())).max()
}

/// Gives only addresses that are not farther than this.
#[derive(Debug)]
struct Guard(Place);

impl Resolver for Guard {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = DefaultResolver::default().resolve(uri, config, timeout)?;
        let mut allowed = self.empty();
        let near = |address: &&SocketAddr| place_of(address.ip()) <= self.0;
        all.iter().filter(near).for_each(|address| allowed.push(*address));
        if allowed.is_empty() {
            return Err(ureq::Error::Other(FAR.into()));
        }
        Ok(allowed)
    }
}

/// The answer if a server is farther than allowed. (The viewer knows this text: src/app/assistant.rs.)
pub const FAR: &str = "not allowed: outside of this computer";

/// The answer if something would go through the internet for everybody to read.
pub const OPEN: &str = "not allowed: not encrypted";

/// `farthest`: nothing beyond that is reached.
pub fn agent(farthest: Place, connect: Duration, answer: Duration) -> ureq::Agent {
    let config = Config::builder()
        // A proxy would hide where it goes, a redirection would lead somewhere else.
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(connect))
        // (A large model is loaded from the disk first.)
        .timeout_recv_response(Some(answer))
        .timeout_per_read(Some(answer))
        .user_agent("ExoImageViewer")
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), Guard(farthest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_and_far() {
        for (address, place) in [
            ("127.0.0.1", Place::Here),
            ("127.8.8.8", Place::Here),
            ("::1", Place::Here),
            ("::ffff:127.0.0.1", Place::Here),
            ("192.168.1.20", Place::Network),
            ("10.0.0.1", Place::Network),
            ("172.31.255.1", Place::Network),
            ("172.32.0.1", Place::Internet),
            ("100.100.1.1", Place::Network),
            ("fd12::1", Place::Network),
            ("fe80::1", Place::Network),
            ("8.8.8.8", Place::Internet),
            ("::ffff:8.8.8.8", Place::Internet),
            ("2606:4700::1111", Place::Internet),
            ("0.0.0.0", Place::Internet),
        ] {
            assert_eq!(place_of(address.parse().unwrap()), place, "{address}");
        }
        assert_eq!(place_of_server("http://127.0.0.1:11434"), Some(Place::Here));
        assert_eq!(place_of_server("http://[::1]:1234/v1"), Some(Place::Here));
        assert_eq!(place_of_server("http://8.8.8.8"), Some(Place::Internet));
        assert_eq!(place_of_server("nonsense"), None);
    }

    #[test]
    fn nothing_goes_farther_than_allowed() {
        let second = Duration::from_secs(1);
        let refused = |farthest, url: &str| {
            let answer = agent(farthest, second, second).get(url).call();
            answer.is_err_and(|err| err.to_string().contains(FAR))
        };
        // (An address for documentation: nothing would answer there.)
        assert!(refused(Place::Here, "http://203.0.113.7/"));
        assert!(refused(Place::Here, "http://192.168.1.20:1234/"));
        assert!(refused(Place::Network, "http://203.0.113.7/"));
    }

    #[test]
    fn a_redirection_is_not_followed() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            let answer = "HTTP/1.1 302 Found\r\nLocation: http://203.0.113.7/\r\nContent-Length: 0\r\n\r\n";
            stream.write_all(answer.as_bytes()).unwrap();
        });
        let second = Duration::from_secs(2);
        let answer = agent(Place::Here, second, second).get(&url).call();
        assert!(answer.is_err() || answer.is_ok_and(|answer| answer.status() == 302));
    }
}
