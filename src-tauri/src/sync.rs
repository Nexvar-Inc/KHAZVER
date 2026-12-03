use crate::{Error, Result, Store, store::sync_data::*};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rcgen::generate_simple_self_signed;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Duration,
};
use subtle::ConstantTimeEq;

mod internet;
#[cfg(any(windows, target_os = "linux"))]
mod quick_tunnel;

const PORT: u16 = 42657;
const HOST: &str = "nexus-sync.local";
const PROTOCOL: u32 = 1;
const FRAME: u64 = 96 * 1024 * 1024;
const FILE_BYTES: u64 = 24 * 1024 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
struct Pairing {
    #[serde(flatten)]
    endpoint: Endpoint,
    certificate: Vec<u8>,
    token: [u8; 32],
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Endpoint {
    Local { address: Ipv4Addr },
    Internet {
        relay: String,
        #[serde(default, rename = "localAddress", skip_serializing_if = "Option::is_none")]
        local_address: Option<Ipv4Addr>,
    },
}

impl Endpoint {
    fn display(&self) -> String {
        match self {
            Self::Local { address } => address.to_string(),
            Self::Internet { relay, .. } => relay.replacen("wss://", "https://", 1),
        }
    }

    fn is_internet(&self) -> bool {
        matches!(self, Self::Internet { .. })
    }

    fn local_address(&self) -> Option<Ipv4Addr> {
        match self {
            Self::Local { address } => Some(*address),
            Self::Internet { local_address, .. } => *local_address,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Identity {
    certificate: Vec<u8>,
    key: Vec<u8>,
    token: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Hello {
    version: u32,
    token: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Exchange {
    base: Snapshot,
    phone: Snapshot,
    confirm: Option<Confirmation>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Confirmation {
    pub(crate) fingerprint: String,
    pub(crate) choice: Choice,
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Ready,
    Plan {
        image: Snapshot,
        missing: Vec<TransferFile>,
        backup: bool,
    },
    Conflict {
        fingerprint: String,
        entries: Vec<Conflict>,
    },
    Done,
    Failure(String),
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum SyncOutcome {
    Done {
        at: i64,
    },
    Conflict {
        fingerprint: String,
        entries: Vec<Conflict>,
    },
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum SyncRoute {
    Local,
    Internet,
}

#[derive(Serialize)]
pub(crate) struct ClientSyncResult {
    #[serde(flatten)]
    outcome: SyncOutcome,
    via: SyncRoute,
}

#[derive(Serialize)]
pub(crate) struct Network {
    pub(crate) address: Ipv4Addr,
    prefix: u32,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LinkStatus {
    running: bool,
    address: Option<String>,
    internet: bool,
    local_address: Option<Ipv4Addr>,
    public_url: Option<String>,
    paired: bool,
    last_sync: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct PairCode {
    code: String,
    qr: String,
}

#[cfg(desktop)]
pub(crate) enum ListenOn {
    Local(Ipv4Addr),
    Internet {
        public_url: Option<String>,
        local_address: Option<Ipv4Addr>,
    },
}

#[cfg(desktop)]
struct BoundListener {
    socket: std::net::TcpListener,
    network: Option<Network>,
}

#[cfg(desktop)]
impl BoundListener {
    fn local(address: Ipv4Addr) -> Result<Self> {
        let network = private_networks()?
            .into_iter()
            .find(|network| network.address == address)
            .ok_or_else(|| error("Этот IPv4-адрес не принадлежит активному частному подключению."))?;
        Self::bind(SocketAddrV4::new(address, PORT), Some(network))
    }

    fn bind(address: SocketAddrV4, network: Option<Network>) -> Result<Self> {
        let socket = std::net::TcpListener::bind(address).map_err(|err| {
            error(format!("Не удалось включить приём подключений KHAZ'VER на {address}. ({err})"))
        })?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, network })
    }

    fn route_for(&self, peer: Ipv4Addr) -> Option<SyncRoute> {
        match &self.network {
            Some(network) => {
                let mask = u32::MAX << (32 - network.prefix);
                (peer.is_private() && (u32::from(peer) & mask) == (u32::from(network.address) & mask))
                    .then_some(SyncRoute::Local)
            }
            None => peer.is_loopback().then_some(SyncRoute::Internet),
        }
    }
}

#[cfg(desktop)]
struct Listener {
    sockets: Vec<BoundListener>,
    #[cfg(any(windows, target_os = "linux"))]
    quick_tunnel: Option<quick_tunnel::QuickTunnel>,
}

#[cfg(desktop)]
impl Listener {
    fn accept(&self) -> io::Result<Option<(TcpStream, SyncRoute)>> {
        for listener in &self.sockets {
            match listener.socket.accept() {
                Ok((socket, SocketAddr::V4(peer))) => {
                    if let Some(route) = listener.route_for(*peer.ip()) {
                        return Ok(Some((socket, route)));
                    }
                }
                Ok(_) => {}
                Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset) => {}
                Err(err) => return Err(err),
            }
        }
        Ok(None)
    }
}

struct Server {
    endpoint: Endpoint,
    enabled: Arc<AtomicBool>,
    last_sync: Arc<AtomicI64>,
    #[cfg(desktop)]
    listener: Arc<Mutex<Option<Listener>>>,
}

pub(crate) struct Sync {
    config: PathBuf,
    server: Mutex<Option<Server>>,
    client: Mutex<()>,
    ready: Arc<AtomicBool>,
}

impl Sync {
    pub(crate) fn new(config: PathBuf) -> Self {
        Self {
            config,
            server: Mutex::new(None),
            client: Mutex::new(()),
            ready: Arc::new(AtomicBool::new(true)),
        }
    }

    pub(crate) fn set_ready(&self, ready: bool) {
        self.ready.store(ready, Ordering::Release);
    }

    pub(crate) fn status(&self, store: &Store) -> Result<LinkStatus> {
        let server = self.server.lock().map_err(error)?;
        let pair = self.read_pair()?;
        let seen = if let Some(pair) = &pair {
            store.sync_date(&peer_id(pair))?
        } else {
            server
                .as_ref()
                .map(|server| server.last_sync.load(Ordering::Relaxed))
                .filter(|at| *at > 0)
        };
        let endpoint = pair.as_ref().map(|p| &p.endpoint).or_else(|| server.as_ref().map(|s| &s.endpoint));
        #[cfg(desktop)]
        let public_url = read_json::<String>(&self.config.join("sync-public-url.json")).unwrap_or(None);
        #[cfg(mobile)]
        let public_url = None;
        Ok(LinkStatus {
            running: server
                .as_ref()
                .is_some_and(|s| s.enabled.load(Ordering::Acquire)),
            address: endpoint.map(Endpoint::display),
            internet: endpoint.is_some_and(Endpoint::is_internet),
            local_address: endpoint.and_then(Endpoint::local_address),
            public_url,
            paired: pair.is_some() || seen.is_some(),
            last_sync: seen,
        })
    }

    pub(crate) fn set_pair(&self, input: &str) -> Result<()> {
        let _guard = self.client.try_lock().map_err(|_| busy())?;
        let (prefix, raw) = input.trim().split_once(':')
            .filter(|(prefix, _)| matches!(*prefix, "NEXUS1" | "NEXUS2"))
            .ok_or_else(|| error("Вставьте код KHAZ'VER с компьютера."))?;
        if raw.len() > 12000 {
            return Err(error("Код подключения слишком длинный."));
        }
        let data = URL_SAFE_NO_PAD
            .decode(raw)
            .map_err(|_| error("Код подключения повреждён."))?;
        let mut pair = parse_pair(&data)?;
        match (&mut pair.endpoint, prefix) {
            (Endpoint::Local { address }, "NEXUS1") if address.is_private() => {}
            (Endpoint::Internet { relay, local_address }, "NEXUS2")
                if local_address.as_ref().is_none_or(Ipv4Addr::is_private) =>
            {
                *relay = internet::address(relay)?;
            }
            _ => return Err(error("В коде KHAZ'VER указан неверный адрес подключения.")),
        }
        if pair.certificate.len() > 4096 {
            return Err(error("Сертификат подключения KHAZ'VER повреждён."));
        }
        client_config(&pair)?;
        save_json(&self.config.join("sync-pair.json"), &pair)
    }

    pub(crate) fn forget(&self) -> Result<()> {
        let _guard = self.client.try_lock().map_err(|_| busy())?;
        remove_if_present(&self.config.join("sync-pair.json"))
    }

    pub(crate) fn run_client(
        &self,
        store: &Store,
        confirm: Option<Confirmation>,
    ) -> Result<ClientSyncResult> {
        let _guard = self.client.try_lock().map_err(|_| busy())?;
        let pair = self
            .read_pair()?
            .ok_or_else(|| error("Подключите Android к KHAZ'VER на компьютере."))?;
        let (outcome, via) = match &pair.endpoint {
            Endpoint::Local { address } => {
                let address = SocketAddrV4::new(*address, PORT).into();
                let stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).map_err(|err|
                    error(format!("ПК недоступен. Проверьте домашнюю сеть и состояние синхронизации в KHAZ'VER. ({err})")))?;
                configure_sync_stream(&stream)?;
                let mut wire = StreamOwned::new(client_socket(&pair)?, stream);
                (client_exchange(store, &mut wire, &pair, confirm), SyncRoute::Local)
            }
            Endpoint::Internet { relay, local_address } => {
                let home = local_address.and_then(|address| {
                    let address = SocketAddrV4::new(address, PORT).into();
                    connect_home(&pair, address).ok()
                });
                // Choose a route before exchanging snapshots or applying changes.
                if let Some(mut wire) = home {
                    (client_exchange(store, &mut wire, &pair, confirm), SyncRoute::Local)
                } else {
                    let stream = internet::connect(relay, &pair.token)?;
                    let mut wire = StreamOwned::new(client_socket(&pair)?, stream);
                    (client_exchange(store, &mut wire, &pair, confirm), SyncRoute::Internet)
                }
            }
        };
        match outcome {
            Err(Error::Io(err)) if network_timeout(&err) => Err(error(match via {
                SyncRoute::Local => "ПК не ответил вовремя по домашней сети. Проверьте соединение и повторите обмен.",
                SyncRoute::Internet => "Время ожидания ответа через интернет истекло. Проверьте, включён ли интернет-доступ в KHAZ'VER на ПК.",
            })),
            result => Ok(ClientSyncResult { outcome: result?, via }),
        }
    }

    fn read_pair(&self) -> Result<Option<Pairing>> {
        read_json(&self.config.join("sync-pair.json"))
    }

    #[cfg(desktop)]
    pub(crate) fn start(&self, app: &tauri::AppHandle, target: ListenOn) -> Result<()> {
        use std::thread;
        use tauri::{Emitter, Manager};
        let mut server = self.server.lock().map_err(error)?;
        if server.as_ref().is_some_and(|s| s.enabled.load(Ordering::Acquire)) {
            return Err(error("Синхронизация уже включена."));
        }
        let identity = self.identity()?;
        let tls = server_config(&identity)?;
        let (endpoint, receiver) = match target {
            ListenOn::Local(address) => {
                let receiver = Listener {
                    sockets: vec![BoundListener::local(address)?],
                    #[cfg(any(windows, target_os = "linux"))]
                    quick_tunnel: None,
                };
                (Endpoint::Local { address }, receiver)
            }
            #[cfg(any(windows, target_os = "linux"))]
            ListenOn::Internet { public_url, local_address } => {
                let mut sockets = Vec::new();
                if let Some(address) = local_address {
                    sockets.push(BoundListener::local(address)?);
                }
                let saved = public_url.as_deref().map(str::trim).filter(|url| !url.is_empty())
                    .map(internet::address).transpose()?;
                let port = if saved.is_some() { PORT } else { 0 };
                let origin = BoundListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port), None)?;
                let (relay, quick_tunnel) = if let Some(url) = saved {
                    save_json(&self.config.join("sync-public-url.json"), &url.replacen("wss://", "https://", 1))?;
                    (url, None)
                } else {
                    let path = app.path().resource_dir().map_err(error)?.join(quick_tunnel::BINARY_NAME);
                    let (url, tunnel) = quick_tunnel::QuickTunnel::open(&path, origin.socket.local_addr()?)?;
                    remove_if_present(&self.config.join("sync-public-url.json"))?;
                    (url, Some(tunnel))
                };
                sockets.push(origin);
                (Endpoint::Internet { relay, local_address }, Listener { sockets, quick_tunnel })
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            ListenOn::Internet { .. } => return Err(error("Включите интернет-доступ в KHAZ'VER на Windows или Linux.")),
        };
        let listener = Arc::new(Mutex::new(Some(receiver)));
        let incoming = listener.clone();
        let enabled = Arc::new(AtomicBool::new(true));
        let active = enabled.clone();
        let last_sync = Arc::new(AtomicI64::new(0));
        let when = last_sync.clone();
        let ready = self.ready.clone();
        let app = app.clone();
        thread::Builder::new()
            .name("nexus-sync".into())
            .spawn(move || {
                while active.load(Ordering::Acquire) {
                    let connection = {
                        let Ok(mut slot) = incoming.lock() else { break };
                        let Some(listener) = slot.as_mut() else { break };
                        #[cfg(any(windows, target_os = "linux"))]
                        if listener.quick_tunnel.as_mut().is_some_and(|tunnel| !tunnel.running()) {
                            break;
                        }
                        listener.accept()
                    };
                    match connection {
                        Ok(Some((socket, route))) => {
                            let Ok(()) = configure_sync_stream(&socket) else {
                                continue;
                            };
                            let store = app.state::<Store>();
                            let did_sync = if matches!(route, SyncRoute::Internet) {
                                let Ok(relay) = internet::accept(socket, &identity.token) else { continue };
                                serve_transport(relay, &store, &tls, &identity.token, &active, &ready)
                            } else {
                                serve_transport(socket, &store, &tls, &identity.token, &active, &ready)
                            };
                            if did_sync {
                                when.store(now_ms(), Ordering::Relaxed);
                                let _ = app.emit_to("main", "nexus-synced", ());
                            }
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(150)),
                        Err(_) => break,
                    }
                }
                if let Ok(mut slot) = incoming.lock() {
                    slot.take();
                }
                active.store(false, Ordering::Release);
                let _ = app.emit_to("main", "nexus-synced", ());
            })?;
        *server = Some(Server {
            endpoint,
            enabled,
            last_sync,
            listener,
        });
        Ok(())
    }

    #[cfg(desktop)]
    pub(crate) fn stop(&self) -> Result<()> {
        if let Some(server) = self.server.lock().map_err(error)?.take() {
            server.enabled.store(false, Ordering::Release);
            server.listener.lock().map_err(error)?.take();
        }
        Ok(())
    }

    #[cfg(desktop)]
    pub(crate) fn reset(&self) -> Result<()> {
        self.stop()?;
        remove_if_present(&self.config.join("sync-identity.json"))
    }

    #[cfg(desktop)]
    pub(crate) fn code(&self) -> Result<PairCode> {
        let guard = self.server.lock().map_err(error)?;
        let server = guard
            .as_ref()
            .filter(|s| s.enabled.load(Ordering::Acquire))
            .ok_or_else(|| error("Сначала включите синхронизацию в частной сети."))?;
        let identity = self.identity()?;
        let pair = Pairing {
            endpoint: server.endpoint.clone(),
            certificate: identity.certificate,
            token: identity.token,
        };
        let prefix = if pair.endpoint.is_internet() { "NEXUS2" } else { "NEXUS1" };
        let code = format!(
            "{prefix}:{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&CompactPair::from(&pair))?)
        );
        let qr = qrcode::QrCode::new(code.as_bytes()).map_err(error)?;
        let bitmap = qr
            .render::<image::Luma<u8>>()
            .quiet_zone(true)
            .module_dimensions(5, 5)
            .build();
        let mut png = Cursor::new(Vec::new());
        bitmap
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(error)?;
        let qr = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        );
        Ok(PairCode { code, qr })
    }

    #[cfg(desktop)]
    fn identity(&self) -> Result<Identity> {
        let path = self.config.join("sync-identity.json");
        if let Some(saved) = read_json(&path)? {
            return Ok(saved);
        }
        let value = make_identity()?;
        save_json(&path, &value)?;
        Ok(value)
    }
}

fn make_identity() -> Result<Identity> {
    let certificate = generate_simple_self_signed(vec![HOST.into()]).map_err(error)?;
    let mut token = [0; 32];
    SystemRandom::new()
        .fill(&mut token)
        .map_err(|_| error("Не удалось создать ключ подключения."))?;
    Ok(Identity {
        certificate: certificate.cert.der().to_vec(),
        key: certificate.signing_key.serialize_der(),
        token,
    })
}

// Compact certificate representation keeps the QR easy to scan.
#[derive(Deserialize, Serialize)]
struct CompactPair {
    #[serde(flatten)]
    endpoint: Endpoint,
    cert: String,
    secret: String,
}

impl From<&Pairing> for CompactPair {
    fn from(pair: &Pairing) -> Self {
        Self {
            endpoint: pair.endpoint.clone(),
            cert: URL_SAFE_NO_PAD.encode(&pair.certificate),
            secret: URL_SAFE_NO_PAD.encode(pair.token),
        }
    }
}

fn parse_pair(data: &[u8]) -> Result<Pairing> {
    let compact: CompactPair =
        serde_json::from_slice(data).map_err(|_| error("Код подключения повреждён."))?;
    let certificate = URL_SAFE_NO_PAD.decode(compact.cert).map_err(error)?;
    let token = URL_SAFE_NO_PAD
        .decode(compact.secret)
        .map_err(error)?
        .try_into()
        .map_err(|_| error("Неверный ключ подключения."))?;
    Ok(Pairing {
        endpoint: compact.endpoint,
        certificate,
        token,
    })
}

#[cfg(windows)]
pub(crate) fn private_networks() -> Result<Vec<Network>> {
    use std::{os::windows::process::CommandExt, process::Command};
    let result = Command::new("powershell.exe").creation_flags(0x0800_0000).args([
        "-NoProfile","-NonInteractive","-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ErrorActionPreference='Stop'; Get-NetConnectionProfile | Where-Object NetworkCategory -eq Private | ForEach-Object { Get-NetIPAddress -InterfaceIndex $_.InterfaceIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object AddressState -eq Preferred | ForEach-Object { '{0}|{1}|{2}' -f $_.IPAddress,$_.PrefixLength,$_.InterfaceAlias } }",
    ]).output()?;
    if !result.status.success() {
        return Err(error("Windows не предоставила сведения о частных сетях."));
    }
    Ok(String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '|');
            let address = fields
                .next()?
                .parse::<Ipv4Addr>()
                .ok()
                .filter(Ipv4Addr::is_private)?;
            let prefix = fields
                .next()?
                .parse::<u32>()
                .ok()
                .filter(|prefix| (8..=30).contains(prefix))?;
            let name = fields.next()?.trim().to_owned();
            Some(Network {
                address,
                prefix,
                name,
            })
        })
        .collect())
}

#[cfg(target_os = "linux")]
pub(crate) fn private_networks() -> Result<Vec<Network>> {
    use nix::{ifaddrs::getifaddrs, net::if_::InterfaceFlags};

    Ok(getifaddrs()
        .map_err(error)?
        .filter_map(|interface| {
            if !interface
                .flags
                .contains(InterfaceFlags::IFF_UP | InterfaceFlags::IFF_RUNNING)
            {
                return None;
            }
            let address = interface.address?.as_sockaddr_in()?.ip();
            let mask = u32::from(interface.netmask?.as_sockaddr_in()?.ip());
            let prefix = mask.leading_ones();
            (address.is_private() && prefix == mask.count_ones() && (8..=30).contains(&prefix))
                .then_some(Network {
                    address,
                    prefix,
                    name: interface.interface_name,
                })
        })
        .collect())
}

#[cfg(all(desktop, not(any(windows, target_os = "linux"))))]
pub(crate) fn private_networks() -> Result<Vec<Network>> {
    Err(error(
        "Синхронизация с компьютером доступна на Windows и Linux.",
    ))
}

fn client_config(pair: &Pairing) -> Result<Arc<ClientConfig>> {
    let mut store = RootCertStore::empty();
    store
        .add(CertificateDer::from(pair.certificate.clone()))
        .map_err(error)?;
    Ok(Arc::new(
        ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .map_err(error)?
            .with_root_certificates(store)
            .with_no_client_auth(),
    ))
}

fn client_socket(pair: &Pairing) -> Result<ClientConnection> {
    ClientConnection::new(
        client_config(pair)?,
        ServerName::try_from(HOST).map_err(error)?,
    )
    .map_err(error)
}

fn server_config(identity: &Identity) -> Result<Arc<ServerConfig>> {
    Ok(Arc::new(
        ServerConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .map_err(error)?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(identity.certificate.clone())],
                PrivatePkcs8KeyDer::from(identity.key.clone()).into(),
            )
            .map_err(error)?,
    ))
}

fn configure_sync_stream(socket: &TcpStream) -> Result<()> {
    // Winsock carries the listener's nonblocking mode over to accepted sockets.
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(20)))?;
    socket.set_write_timeout(Some(Duration::from_secs(20)))?;
    Ok(())
}

fn connect_home(pair: &Pairing, address: SocketAddr) -> Result<StreamOwned<ClientConnection, TcpStream>> {
    let mut socket = TcpStream::connect_timeout(&address, Duration::from_millis(800))?;
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut tls = client_socket(pair)?;
    tls.complete_io(&mut socket)?;
    configure_sync_stream(&socket)?;
    Ok(StreamOwned::new(tls, socket))
}

fn network_timeout(err: &io::Error) -> bool {
    matches!(err.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}

#[cfg(any(desktop, test))]
fn serve_transport(
    stream: impl Read + Write,
    store: &Store,
    tls: &Arc<ServerConfig>,
    token: &[u8; 32],
    active: &AtomicBool,
    ready: &AtomicBool,
) -> bool {
    let Ok(tls) = ServerConnection::new(tls.clone()) else { return false };
    let mut wire = StreamOwned::new(tls, stream);
    match server_exchange(store, &mut wire, token, active, ready) {
        Ok(applied) => applied,
        Err(err) => {
            let _ = write_frame(&mut wire, &Reply::Failure(err.to_string()));
            false
        }
    }
}

fn peer_id(pair: &Pairing) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, &pair.certificate))
}

fn client_exchange(
    store: &Store,
    wire: &mut (impl Read + Write),
    pair: &Pairing,
    confirm: Option<Confirmation>,
) -> Result<SyncOutcome> {
    let peer = peer_id(pair);
    let (capture, base, _) = store.capture_sync(Some(&peer))?;
    write_frame(
        wire,
        &Hello {
            version: PROTOCOL,
            token: pair.token,
        },
    )?;
    if !matches!(reply(wire)?, Reply::Ready) {
        return Err(protocol_error());
    }
    write_frame(
        wire,
        &Exchange {
            base,
            phone: capture.image.clone(),
            confirm,
        },
    )?;
    let (image, must_send, backup) = match reply(wire)? {
        Reply::Plan {
            image,
            missing,
            backup,
        } => (image, missing, backup),
        Reply::Conflict {
            fingerprint,
            entries,
        } => {
            return Ok(SyncOutcome::Conflict {
                fingerprint,
                entries,
            });
        }
        _ => return Err(protocol_error()),
    };
    image.validate()?;
    let own = capture.image.files()?;
    let merged = image.files()?;
    check_requests(&must_send, &own, &merged)?;
    let wanted = needed(&capture, &image)?;
    let inbound = store.sync_staging()?;
    if backup {
        store.sync_recovery()?;
    }
    write_frame(wire, &wanted)?;
    for file in must_send {
        send_file(wire, &file, open_transfer(&capture, &file)?)?;
    }
    if !matches!(reply(wire)?, Reply::Done) {
        return Err(protocol_error());
    }
    receive_files(wire, inbound.path(), &wanted)?;
    store.apply_sync(&capture, &image, inbound.path(), Some(&peer))?;
    Ok(SyncOutcome::Done { at: now_ms() })
}

fn server_exchange(
    store: &Store,
    wire: &mut (impl Read + Write),
    token: &[u8; 32],
    active: &AtomicBool,
    ready: &AtomicBool,
) -> Result<bool> {
    let hello: Hello = read_bounded(wire, 512)?;
    if hello.version != PROTOCOL || !bool::from(hello.token.ct_eq(token)) {
        return Err(error("Проверьте код подключения и версию KHAZ'VER."));
    }
    check_server(active, ready)?;
    write_frame(wire, &Reply::Ready)?;
    let exchange: Exchange = read_bounded(wire, FRAME)?;
    let (capture, _, _) = store.capture_sync(None)?;
    let (image, conflicts) = merge(
        &exchange.base,
        &capture.image,
        &exchange.phone,
        exchange.confirm.as_ref().map(|c| c.choice),
    )?;
    let force = !conflicts.is_empty();
    if force {
        let fingerprint = URL_SAFE_NO_PAD.encode(digest::digest(
            &digest::SHA256,
            &serde_json::to_vec(&(&exchange.base, &capture.image, &exchange.phone))?,
        ));
        if exchange
            .confirm
            .as_ref()
            .is_none_or(|c| c.fingerprint != fingerprint)
        {
            write_frame(
                wire,
                &Reply::Conflict {
                    fingerprint,
                    entries: conflicts,
                },
            )?;
            return Ok(false);
        }
    }
    let missing = needed(&capture, &image)?;
    let pc = capture.image.files()?;
    let phone = exchange.phone.files()?;
    let final_files = image.files()?;
    check_requests(&missing, &phone, &final_files)?;
    write_frame(
        wire,
        &Reply::Plan {
            image: image.clone(),
            missing: missing.clone(),
            backup: force,
        },
    )?;
    let outbound: Vec<TransferFile> = read_bounded(wire, 4 * 1024 * 1024)?;
    check_requests(&outbound, &pc, &final_files)?;
    let incoming = store.sync_staging()?;
    receive_files(wire, incoming.path(), &missing)?;
    check_server(active, ready)?;
    if force {
        store.sync_recovery()?;
    }
    let outgoing = outbound
        .iter()
        .map(|meta| open_transfer(&capture, meta))
        .collect::<Result<Vec<_>>>()?;
    check_server(active, ready)?;
    store.apply_sync(&capture, &image, incoming.path(), None)?;
    write_frame(wire, &Reply::Done)?;
    for (meta, file) in outbound.iter().zip(outgoing) {
        send_file(wire, meta, file)?;
    }
    Ok(true)
}

fn check_server(active: &AtomicBool, ready: &AtomicBool) -> Result<()> {
    if !active.load(Ordering::Acquire) {
        return Err(error("Приём подключений остановлен."));
    }
    if !ready.load(Ordering::Acquire) {
        return Err(error(
            "Для обмена откройте «Синхронизация» или «Главная панель» в KHAZ'VER на ПК.",
        ));
    }
    Ok(())
}

fn check_requests(
    wanted: &[TransferFile],
    source: &BTreeMap<String, TransferFile>,
    final_files: &BTreeMap<String, TransferFile>,
) -> Result<()> {
    let mut keys = HashSet::new();
    let mut bytes = 0u64;
    for file in wanted {
        if !keys.insert(&file.key)
            || source.get(&file.key) != Some(file)
            || final_files.get(&file.key) != Some(file)
        {
            return Err(error("Компьютер и телефон расходятся в перечне вложений."));
        }
        bytes += file.size;
        if bytes > FILE_BYTES {
            return Err(error("Совокупный размер передаваемых вложений превышен."));
        }
    }
    Ok(())
}

fn send_file(wire: &mut impl Write, meta: &TransferFile, file: File) -> Result<()> {
    if io::copy(&mut file.take(meta.size), wire)? != meta.size {
        return Err(error("Вложение изменилось при передаче."));
    }
    wire.flush()?;
    Ok(())
}

fn receive_files(wire: &mut impl Read, directory: &Path, files: &[TransferFile]) -> Result<()> {
    for file in files {
        let mut target = File::create(directory.join(&file.key))?;
        if io::copy(&mut wire.take(file.size), &mut target)? != file.size {
            return Err(error("Передача файла прервалась. Повторите обмен."));
        }
    }
    Ok(())
}

fn write_frame<T: Serialize>(wire: &mut impl Write, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > FRAME {
        return Err(error("Объём записей для одного обмена превышен."));
    }
    wire.write_all(&(bytes.len() as u32).to_be_bytes())?;
    wire.write_all(&bytes)?;
    wire.flush()?;
    Ok(())
}

fn read_bounded<T: DeserializeOwned>(wire: &mut impl Read, limit: u64) -> Result<T> {
    let mut length = [0; 4];
    wire.read_exact(&mut length)?;
    let len = u32::from_be_bytes(length);
    if u64::from(len) > limit {
        return Err(protocol_error());
    }
    let mut bytes = vec![0; len as usize];
    wire.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn reply(wire: &mut impl Read) -> Result<Reply> {
    match read_bounded(wire, FRAME)? {
        Reply::Failure(reason) => Err(error(reason)),
        other => Ok(other),
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn save_json(path: &Path, payload: &impl Serialize) -> Result<()> {
    let mut staged = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(protocol_error)?)?;
    serde_json::to_writer(&mut staged, payload)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|err| err.error)?;
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn protocol_error() -> Error {
    error("Версии протокола KHAZ'VER несовместимы или передача прервалась.")
}
fn busy() -> Error {
    error("Обмен уже выполняется.")
}
fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn error(value: impl std::fmt::Display) -> Error {
    Error::Invalid(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Owner, model::{DocumentInput,ProjectInput}};
    use std::sync::mpsc::{self,Receiver,Sender};

    struct Pipe {
        inbound: Receiver<Vec<u8>>,
        outbound: Sender<Vec<u8>>,
        chunk: Cursor<Vec<u8>>,
    }

    fn pipes() -> (Pipe,Pipe) {
        let (left,left_in) = mpsc::channel();
        let (right,right_in) = mpsc::channel();
        (Pipe { inbound:left_in,outbound:right,chunk:Cursor::default() },
         Pipe { inbound:right_in,outbound:left,chunk:Cursor::default() })
    }

    impl Read for Pipe {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            if dst.is_empty() { return Ok(0); }
            let used = self.chunk.read(dst)?;
            if used != 0 { return Ok(used); }
            match self.inbound.recv_timeout(Duration::from_secs(5)) {
                Ok(chunk) => { self.chunk = Cursor::new(chunk); self.chunk.read(dst) }
                Err(mpsc::RecvTimeoutError::Disconnected) => Ok(0),
                Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
            }
        }
    }

    impl Write for Pipe {
        fn write(&mut self, source: &[u8]) -> io::Result<usize> {
            self.outbound.send(source.to_vec()).map_err(|_| io::ErrorKind::BrokenPipe)?;
            Ok(source.len())
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    fn online(pc: &Store, phone: &Store, shared: &Identity, token: [u8;32],
        confirm: Option<Confirmation>) -> Result<SyncOutcome> {
        let (left,right) = pipes();
        let pair = Pairing {
            endpoint: Endpoint::Local { address: Ipv4Addr::new(192, 168, 0, 12) },
            certificate: shared.certificate.clone(),
            token,
        };
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut wire = StreamOwned::new(ServerConnection::new(server_config(shared).unwrap()).unwrap(),left);
                if let Err(err) = server_exchange(pc,&mut wire,&shared.token,&AtomicBool::new(true),&AtomicBool::new(true)) {
                    let _ = write_frame(&mut wire,&Reply::Failure(err.to_string()));
                }
            });
            let mut wire = StreamOwned::new(client_socket(&pair)?,right);
            let result = client_exchange(phone,&mut wire,&pair,confirm);
            drop(wire);
            server.join().unwrap();
            result
        })
    }

    fn doc(title: &str, body: &str) -> DocumentInput {
        DocumentInput { title:title.into(),body:body.into(),category:"Стенд".into(),
            tags:String::new(),favorite:false,pinned:false,color:"none".into() }
    }

    #[test]
    fn keeps_existing_local_pairing_and_accepts_internet_codes() {
        let folder = tempfile::tempdir().unwrap();
        let identity = make_identity().unwrap();
        let old = serde_json::json!({ "address": "192.168.0.12", "certificate": identity.certificate, "token": identity.token });
        let pair = serde_json::from_value::<Pairing>(old).unwrap();
        let sync = Sync::new(folder.path().into());
        let local = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&CompactPair::from(&pair)).unwrap());
        sync.set_pair(&format!("NEXUS1:{local}")).unwrap();
        assert_eq!(sync.read_pair().unwrap().unwrap().endpoint.display(), "192.168.0.12");
        let mut internet = Pairing {
            endpoint: Endpoint::Internet { relay: "wss://link.example.com/nexus-sync".into(), local_address: None },
            ..pair
        };
        let new_code = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&CompactPair::from(&internet)).unwrap());
        sync.set_pair(&format!("NEXUS2:{new_code}")).unwrap();
        let selected = sync.read_pair().unwrap().unwrap();
        assert_eq!(selected.endpoint.display(), "https://link.example.com/nexus-sync");
        assert!(selected.endpoint.local_address().is_none());
        assert_eq!(peer_id(&internet), peer_id(&selected));

        let Endpoint::Internet { local_address, .. } = &mut internet.endpoint else { unreachable!() };
        *local_address = Some(Ipv4Addr::new(192, 168, 0, 12));
        let combined = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&CompactPair::from(&internet)).unwrap());
        sync.set_pair(&format!("NEXUS2:{combined}")).unwrap();
        let selected = sync.read_pair().unwrap().unwrap();
        assert_eq!(selected.endpoint.local_address(), Some(Ipv4Addr::new(192, 168, 0, 12)));
        assert_eq!(peer_id(&internet), peer_id(&selected));
    }

    #[test]
    fn home_route_requires_the_paired_certificate() {
        let identity = make_identity().unwrap();
        let other = make_identity().unwrap();
        let local = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = local.local_addr().unwrap();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let tls = server_config(&identity).unwrap();
                for _ in 0..2 {
                    let (mut socket, _) = local.accept().unwrap();
                    configure_sync_stream(&socket).unwrap();
                    let mut connection = ServerConnection::new(tls.clone()).unwrap();
                    let _ = connection.complete_io(&mut socket);
                }
            });
            let mut pair = Pairing {
                endpoint: Endpoint::Local { address: Ipv4Addr::new(192, 168, 0, 12) },
                certificate: identity.certificate.clone(),
                token: identity.token,
            };
            let correct = connect_home(&pair, address);
            pair.certificate = other.certificate;
            let wrong = connect_home(&pair, address);
            worker.join().unwrap();
            assert!(correct.is_ok());
            assert!(wrong.is_err());
        });
    }

    #[cfg(windows)]
    #[test]
    fn windows_accepted_socket_waits_for_client_data() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let (mut server, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("Test connection was not accepted: {err}"),
            }
        };
        configure_sync_stream(&server).unwrap();

        std::thread::scope(|scope| {
            let sender = scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                client.write_all(b"NEXUS").unwrap();
            });
            let mut greeting = [0; 5];
            server.read_exact(&mut greeting).unwrap();
            assert_eq!(&greeting, b"NEXUS");
            sender.join().unwrap();
        });
    }

    #[test]
    fn paired_apps_transfer_both_directions_and_preserve_separate_offline_edits() {
        let temp = tempfile::tempdir().unwrap();
        let pc = Store::open(temp.path().join("pc")).unwrap();
        let android = Store::open(temp.path().join("phone")).unwrap();
        let identity = make_identity().unwrap();
        let left = pc.create_document("knowledge",doc("Отчёт","Исходный текст")).unwrap();
        let right = android.create_document("note",doc("Телефон","Новая заметка")).unwrap();
        assert_ne!(left.id,right.id);
        let image = temp.path().join("image.png");
        fs::write(&image,include_bytes!("../../assets/brand/generated/tray-icon.png")).unwrap();
        let owner_pc = Owner::Document(left.id);
        let owner_phone = Owner::Document(right.id);
        let file_pc = pc.add_attachment(owner_pc,&image).unwrap();
        let file_phone = android.add_attachment(owner_phone,&image).unwrap();
        let token = identity.token;
        let exchange = || online(&pc,&android,&identity,token,None).unwrap();
        assert!(matches!(exchange(),SyncOutcome::Done { .. }));
        assert_eq!(android.attachment(file_pc.id).unwrap().name,"image.png");
        let downloaded = temp.path().join("android.png");
        android.save_attachment_as(file_pc.id,&downloaded).unwrap();
        assert_eq!(fs::read(&downloaded).unwrap(),fs::read(&image).unwrap());
        let downloaded = temp.path().join("pc.png");
        pc.save_attachment_as(file_phone.id,&downloaded).unwrap();
        assert_eq!(fs::read(downloaded).unwrap(),fs::read(&image).unwrap());

        let pc_doc = pc.document(left.id).unwrap();
        let phone_doc = android.document(left.id).unwrap();
        pc.save_document(left.id,pc_doc.revision,doc("Новое название","Исходный текст")).unwrap();
        android.save_document(left.id,phone_doc.revision,doc("Отчёт","Изменение с телефона")).unwrap();
        assert!(matches!(exchange(),SyncOutcome::Done { .. }));
        let expected = doc("Новое название","Изменение с телефона");
        assert_eq!(pc.document(left.id).unwrap().fields,expected);
        assert_eq!(android.document(left.id).unwrap().fields,expected);
        assert_eq!(pc.search_knowledge("телефона").unwrap()[0].id,left.id);
        assert_eq!(android.search_knowledge("телефона").unwrap()[0].id,left.id);
        assert!(matches!(exchange(),SyncOutcome::Done { .. }));
        assert_eq!(pc.documents("knowledge","active","").unwrap().len(),1);
    }

    #[test]
    fn conflicting_edits_wait_for_choice_and_preserve_backups() {
        let temp = tempfile::tempdir().unwrap();
        let pc = Store::open(temp.path().join("pc")).unwrap();
        let phone = Store::open(temp.path().join("phone")).unwrap();
        let identity = make_identity().unwrap();
        let start = pc.create_document("note",doc("Документ","Черновик")).unwrap();
        let exchange = |confirm| online(&pc,&phone,&identity,identity.token,confirm).unwrap();
        exchange(None);
        pc.save_document(start.id,start.revision,doc("Документ","Версия ПК")).unwrap();
        phone.save_document(start.id,start.revision,doc("Документ","Версия Android")).unwrap();
        let SyncOutcome::Conflict { fingerprint,entries } = exchange(None) else { panic!("Expected review"); };
        assert_eq!(entries[0].pc,"Версия ПК");
        assert_eq!(entries[0].phone,"Версия Android");
        assert_eq!(pc.document(start.id).unwrap().fields.body,"Версия ПК");
        assert_eq!(phone.document(start.id).unwrap().fields.body,"Версия Android");
        assert!(matches!(exchange(Some(Confirmation { fingerprint,choice:Choice::Phone })),SyncOutcome::Done { .. }));
        assert_eq!(pc.document(start.id).unwrap().fields.body,"Версия Android");
        for store in [&pc,&phone] {
            assert_eq!(fs::read_dir(store.settings().unwrap().data_dir.join("sync-recovery")).unwrap().count(),1);
        }
    }

    #[test]
    fn bad_key_and_constraint_failure_leave_local_data_intact() {
        let temp = tempfile::tempdir().unwrap();
        let pc = Store::open(temp.path().join("pc")).unwrap();
        let phone = Store::open(temp.path().join("phone")).unwrap();
        let identity = make_identity().unwrap();
        let build = |title:&str| ProjectInput {
            number:"Одинаковый номер".into(),parent_id:None,title:title.into(),body:String::new(),
            status:"active".into(),priority:"normal".into(),due_at:None,
        };
        pc.save_project(None,build("Работы ПК")).unwrap();
        phone.save_project(None,build("Работы телефона")).unwrap();
        assert!(online(&pc,&phone,&identity,[0;32],None).is_err());
        assert!(online(&pc,&phone,&identity,identity.token,None).is_err());
        assert_eq!(pc.projects(false).unwrap()[0].fields.title,"Работы ПК");
        assert_eq!(phone.projects(false).unwrap()[0].fields.title,"Работы телефона");
    }
}
