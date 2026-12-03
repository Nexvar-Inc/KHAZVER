use super::{configure_sync_stream, error, network_timeout};
use crate::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::hmac;
use std::{
    io::{self, Cursor, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use tungstenite::{
    Error as WebSocketError, Message, WebSocket,
    client::IntoClientRequest,
    http::{HeaderValue, header::AUTHORIZATION},
    protocol::WebSocketConfig,
    stream::MaybeTlsStream,
};
use url::Url;

const PATH: &str = "/nexus-sync";
const BLOCK: usize = 64 * 1024;

pub(super) fn address(value: &str) -> Result<String> {
    let invalid = || error("Нужен HTTPS-адрес туннеля с доменным именем и портом 443.");
    let mut url = Url::parse(value.trim()).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "https" | "wss")
        || url.port_or_known_default() != Some(443)
        || url.domain().is_none_or(|host| !host.contains('.'))
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "/" | PATH)
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    url.set_scheme("wss").map_err(|_| invalid())?;
    url.set_path(PATH);
    Ok(url.into())
}

fn authorization(token: &[u8; 32]) -> String {
    // The outer proxy receives a separate authenticator. The sync token travels inside TLS.
    let key = hmac::Key::new(hmac::HMAC_SHA256, token);
    let tag = hmac::sign(&key, b"NEXUS WebSocket authentication v1");
    format!("Bearer {}", URL_SAFE_NO_PAD.encode(tag.as_ref()))
}

fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(BLOCK)
        .write_buffer_size(0)
        .max_message_size(Some(BLOCK))
        .max_frame_size(Some(BLOCK))
}

pub(super) fn connect(
    relay: &str,
    token: &[u8; 32],
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>> {
    let relay = address(relay)?;
    let url = Url::parse(&relay).map_err(error)?;
    let host = url
        .domain()
        .ok_or_else(|| error("Не указан домен туннеля KHAZ'VER."))?;
    let candidates = (host, 443)
        .to_socket_addrs()
        .map_err(|err| error(format!("Не удалось найти интернет-адрес KHAZ'VER. ({err})")))?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut socket = None;
    for candidate in candidates {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        if let Ok(connected) =
            TcpStream::connect_timeout(&candidate, remaining.min(Duration::from_secs(3)))
        {
            socket = Some(connected);
            break;
        }
    }
    let socket = socket.ok_or_else(|| {
        error("Интернет-адрес KHAZ'VER недоступен. Проверьте, включён ли доступ на ПК.")
    })?;
    configure_sync_stream(&socket)?;
    let mut request = relay.into_client_request().map_err(error)?;
    request.headers_mut().insert(
        AUTHORIZATION,
        HeaderValue::from_str(&authorization(token)).map_err(error)?,
    );
    let (socket, _) = tungstenite::client_tls_with_config(request, socket, Some(websocket_config()), None)
        .map_err(|err| match err {
            tungstenite::HandshakeError::Failure(WebSocketError::Io(ref io)) if network_timeout(io) => {
                error("Интернет-канал KHAZ'VER не ответил вовремя. Проверьте соединение телефона и интернет-доступ на ПК.")
            }
            other => error(format!("Не удалось открыть интернет-канал KHAZ'VER. ({other})")),
        })?;
    Ok(WebSocketStream::new(socket))
}

#[cfg(any(desktop, test))]
pub(super) fn accept(socket: TcpStream, token: &[u8; 32]) -> Result<WebSocketStream<TcpStream>> {
    use subtle::ConstantTimeEq;
    use tungstenite::{
        handshake::server::{ErrorResponse, Request, Response},
        http::StatusCode,
    };

    let expected = authorization(token);
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    let check = |request: &Request, response: Response| {
        let authorized = request
            .headers()
            .get(AUTHORIZATION)
            .is_some_and(|value| bool::from(value.as_bytes().ct_eq(expected.as_bytes())));
        if request
            .uri()
            .path_and_query()
            .is_some_and(|path| path.as_str() == PATH)
            && authorized
        {
            Ok(response)
        } else {
            let mut rejected = ErrorResponse::new(None);
            *rejected.status_mut() = StatusCode::NOT_FOUND;
            Err(rejected)
        }
    };
    let socket = tungstenite::accept_hdr_with_config(socket, check, Some(websocket_config()))
        .map_err(error)?;
    configure_sync_stream(socket.get_ref())?;
    Ok(WebSocketStream::new(socket))
}

pub(super) struct WebSocketStream<S> {
    socket: WebSocket<S>,
    pending: Cursor<tungstenite::Bytes>,
}

impl<S> WebSocketStream<S> {
    fn new(socket: WebSocket<S>) -> Self {
        Self {
            socket,
            pending: Cursor::default(),
        }
    }
}

impl<S: Read + Write> Read for WebSocketStream<S> {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        loop {
            let count = self.pending.read(data)?;
            if count > 0 {
                return Ok(count);
            }
            match self.socket.read() {
                Ok(Message::Binary(bytes)) => self.pending = Cursor::new(bytes),
                Ok(Message::Ping(_)) => self.socket.flush().map_err(websocket_io)?,
                Ok(Message::Pong(_)) => {}
                Ok(Message::Close(_))
                | Err(WebSocketError::ConnectionClosed | WebSocketError::AlreadyClosed) => {
                    return Ok(0);
                }
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Expected a binary WebSocket message",
                    ));
                }
                Err(err) => return Err(websocket_io(err)),
            }
        }
    }
}

impl<S: Read + Write> Write for WebSocketStream<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let size = data.len().min(BLOCK);
        if size != 0 {
            self.socket
                .send(Message::Binary(data[..size].to_vec().into()))
                .map_err(websocket_io)?;
        }
        Ok(size)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush().map_err(websocket_io)
    }
}

fn websocket_io(err: WebSocketError) -> io::Error {
    match err {
        WebSocketError::Io(io) => io,
        WebSocketError::ConnectionClosed | WebSocketError::AlreadyClosed => {
            io::ErrorKind::BrokenPipe.into()
        }
        other => io::Error::other(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, model::DocumentInput};
    use std::{
        fs,
        net::{Ipv4Addr, SocketAddr, TcpListener},
        sync::atomic::AtomicBool,
    };
    use tungstenite::http::StatusCode;

    fn fixture_stream(
        target: SocketAddr,
        token: &[u8; 32],
    ) -> tungstenite::Result<WebSocket<TcpStream>> {
        let mut request = format!("ws://{target}{PATH}").into_client_request()?;
        request.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_str(&authorization(token)).unwrap(),
        );
        let stream = TcpStream::connect_timeout(&target, Duration::from_secs(4))?;
        configure_sync_stream(&stream).unwrap();
        tungstenite::client::client_with_config(request, stream, Some(websocket_config()))
            .map(|(websocket, _)| websocket)
            .map_err(|err| match err {
                tungstenite::HandshakeError::Failure(err) => err,
                _ => panic!("Unexpected nonblocking test handshake"),
            })
    }

    #[test]
    fn internet_sync_rejects_invalid_bearer_and_transfers_over_inner_tls() {
        use super::super::{
            Endpoint, Pairing, SyncOutcome, client_exchange, client_socket, make_identity,
            serve_transport, server_config,
        };
        let folder = tempfile::tempdir().unwrap();
        let pc = Store::open(folder.path().join("pc")).unwrap();
        let phone = Store::open(folder.path().join("phone")).unwrap();
        let identity = make_identity().unwrap();
        let pair = Pairing {
            endpoint: Endpoint::Internet {
                relay: "wss://nexus.example.com/nexus-sync".into(),
                local_address: None,
            },
            certificate: identity.certificate.clone(),
            token: identity.token,
        };
        let note = pc
            .create_document(
                "note",
                DocumentInput {
                    title: "Internet transport".into(),
                    body: "Via WebSocket".into(),
                    category: String::new(),
                    tags: String::new(),
                    favorite: false,
                    pinned: false,
                    color: "none".into(),
                },
            )
            .unwrap();
        let contents = vec![19; BLOCK + 113];
        let source = folder.path().join("fixture.bin");
        fs::write(&source, &contents).unwrap();
        let attachment = pc
            .add_attachment(crate::Owner::Document(note.id), &source)
            .unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let target = listener.local_addr().unwrap();

        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let (socket, _) = listener.accept().unwrap();
                configure_sync_stream(&socket).unwrap();
                assert!(accept(socket, &identity.token).is_err());
                let (socket, _) = listener.accept().unwrap();
                configure_sync_stream(&socket).unwrap();
                let websocket = accept(socket, &identity.token).unwrap();
                let tls = server_config(&identity).unwrap();
                assert!(serve_transport(
                    websocket,
                    &pc,
                    &tls,
                    &identity.token,
                    &AtomicBool::new(true),
                    &AtomicBool::new(true)
                ));
            });
            let rejected = fixture_stream(target, &[0; 32]);
            let websocket = WebSocketStream::new(fixture_stream(target, &identity.token).unwrap());
            let mut wire = rustls::StreamOwned::new(client_socket(&pair).unwrap(), websocket);
            assert!(matches!(
                client_exchange(&phone, &mut wire, &pair, None).unwrap(),
                SyncOutcome::Done { .. }
            ));
            worker.join().unwrap();
            assert!(
                matches!(rejected, Err(WebSocketError::Http(response)) if response.status() == StatusCode::NOT_FOUND)
            );
        });

        let output = folder.path().join("received.bin");
        phone.save_attachment_as(attachment.id, &output).unwrap();
        assert_eq!(fs::read(output).unwrap(), contents);
    }

    #[test]
    fn relay_address_requires_an_https_origin_and_expected_path() {
        assert_eq!(
            address("https://sync.example.com").unwrap(),
            "wss://sync.example.com/nexus-sync"
        );
        assert!(address("http://sync.example.com").is_err());
        assert!(address("https://sync.example.com/custom").is_err());
        assert!(address("https://user@sync.example.com").is_err());
    }
}
