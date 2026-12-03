use super::{error, internet};
use crate::Result;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    net::SocketAddr,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
#[cfg(windows)]
use std::{
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    ptr,
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::CREATE_NO_WINDOW,
    },
};

#[cfg(windows)]
pub(super) const BINARY_NAME: &str = "cloudflared.exe";
#[cfg(target_os = "linux")]
pub(super) const BINARY_NAME: &str = "cloudflared";

#[cfg(windows)]
type ProcessLifetime = OwnedHandle;
#[cfg(target_os = "linux")]
type ProcessLifetime = mpsc::Sender<()>;

pub(super) struct QuickTunnel {
    child: Child,
    _lifetime: ProcessLifetime,
    _config: tempfile::TempPath,
}

impl QuickTunnel {
    pub(super) fn open(binary: &Path, origin: SocketAddr) -> Result<(String, Self)> {
        if !binary.is_file() {
            return Err(error(format!("В установке KHAZ'VER отсутствует {BINARY_NAME}.")));
        }
        let config = tempfile::Builder::new()
            .suffix(".yaml")
            .tempfile()?
            .into_temp_path();
        fs::write(&config, "{}\n")?;
        let mut command = Command::new(binary);
        command
            .args([
                "tunnel",
                "--no-autoupdate",
                "--protocol",
                "http2",
                "--metrics",
                "127.0.0.1:0",
                "--config",
            ])
            .arg(&config)
            .arg("--url")
            .arg(format!("http://{origin}"))
            .env_remove("TUNNEL_TOKEN")
            .env_remove("TUNNEL_TOKEN_FILE")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let (child, lifetime) = spawn_connector(command)?;
        let mut tunnel = Self {
            child,
            _lifetime: lifetime,
            _config: config,
        };
        let output = tunnel
            .child
            .stderr
            .take()
            .ok_or_else(|| error("Не удалось прочитать статус туннеля."))?;
        let (send, received) = mpsc::channel();
        thread::Builder::new()
            .name("nexus-tunnel-status".into())
            .spawn(move || {
                let mut registered = false;
                let mut relay = None;
                let mut status = Some(send);
                for line in BufReader::new(output)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    if status.is_none() {
                        continue;
                    }
                    if relay.is_none() {
                        relay = line.split_ascii_whitespace().find_map(quick_address);
                    }
                    registered |= line.contains("Registered tunnel connection");
                    if registered && relay.is_some() {
                        if let Some(sender) = status.take() {
                            let _ = sender.send(relay.take().unwrap());
                        }
                    }
                }
            })?;
        let url = received.recv_timeout(Duration::from_secs(40)).map_err(|_| {
            error("Не удалось запустить временный туннель Cloudflare. Проверь интернет на ПК или укажи адрес своего туннеля.")
        })?;
        Ok((url, tunnel))
    }

    pub(super) fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for QuickTunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn quick_address(word: &str) -> Option<String> {
    let url = url::Url::parse(word.trim_matches(['|', '"', '\''])).ok()?;
    let name = url.domain()?.strip_suffix(".trycloudflare.com")?;
    if name.is_empty() || name.contains('.') || matches!(name, "api" | "www") {
        return None;
    }
    internet::address(url.as_str()).ok()
}

#[cfg(windows)]
fn spawn_connector(mut command: Command) -> io::Result<(Child, ProcessLifetime)> {
    let job = kill_on_close_job()?;
    let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
    let assigned = unsafe {
        AssignProcessToJobObject(
            job.as_raw_handle() as HANDLE,
            child.as_raw_handle() as HANDLE,
        )
    };
    if assigned == 0 {
        let reason = io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(reason);
    }
    Ok((child, job))
}

#[cfg(target_os = "linux")]
fn spawn_connector(mut command: Command) -> io::Result<(Child, ProcessLifetime)> {
    use nix::{
        sys::{prctl::set_pdeathsig, signal::Signal},
        unistd::{getpid, getppid},
    };
    use std::os::unix::process::CommandExt;

    let parent = getpid();
    // Use only async-signal-safe operations between fork and exec.
    unsafe {
        command.pre_exec(move || {
            set_pdeathsig(Signal::SIGKILL)?;
            if getppid() != parent {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            Ok(())
        });
    }

    // Linux ties the parent-death signal to the spawning thread.
    let (keep_alive, ended) = mpsc::channel();
    let (started, result) = mpsc::sync_channel(0);
    thread::Builder::new()
        .name("nexus-tunnel-owner".into())
        .spawn(move || match started.send(command.spawn()) {
            Ok(()) => {
                let _ = ended.recv();
            }
            Err(mpsc::SendError(Ok(mut child))) => {
                let _ = child.kill();
                let _ = child.wait();
            }
            Err(mpsc::SendError(Err(_))) => {}
        })?;
    let child = result.recv().map_err(|_| io::ErrorKind::BrokenPipe)??;
    Ok((child, keep_alive))
}

#[cfg(windows)]
fn kill_on_close_job() -> io::Result<OwnedHandle> {
    // The job handle is private and non-inheritable so closing it ends the connector.
    let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle as _) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            handle.as_raw_handle() as HANDLE,
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, model::DocumentInput};
    use std::{
        net::{Ipv4Addr, TcpListener},
        sync::atomic::AtomicBool,
        time::Instant,
    };

    #[test]
    #[ignore = "creates a temporary Cloudflare endpoint for a synthetic sync test"]
    fn cloudflare_carries_a_sync_with_synthetic_data() {
        use super::super::{
            Endpoint, Pairing, SyncOutcome, client_exchange, client_socket, configure_sync_stream,
            make_identity, serve_transport, server_config,
        };
        let folder = tempfile::tempdir().unwrap();
        let pc = Store::open(folder.path().join("pc")).unwrap();
        let phone = Store::open(folder.path().join("phone")).unwrap();
        let note = |title: &str, body: &str| DocumentInput {
            title: title.into(),
            body: body.into(),
            category: String::new(),
            tags: String::new(),
            favorite: false,
            pinned: false,
            color: "none".into(),
        };
        let from_pc = pc
            .create_document("note", note("Tunnel test PC", "Desktop test note"))
            .unwrap();
        let from_phone = phone
            .create_document("note", note("Tunnel test phone", "Android test note"))
            .unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let binary = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sidecars")
            .join(BINARY_NAME);
        let (relay, _tunnel) = QuickTunnel::open(&binary, listener.local_addr().unwrap()).unwrap();
        let identity = make_identity().unwrap();
        let pair = Pairing {
            endpoint: Endpoint::Internet {
                relay: relay.clone(),
                local_address: None,
            },
            certificate: identity.certificate.clone(),
            token: identity.token,
        };

        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(40);
                let socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(err)
                            if err.kind() == io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(err) => panic!("Cloudflare did not forward the test connection: {err}"),
                    }
                };
                configure_sync_stream(&socket).unwrap();
                let websocket = internet::accept(socket, &identity.token).unwrap();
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
            let stream = internet::connect(&relay, &pair.token).unwrap();
            let mut wire = rustls::StreamOwned::new(client_socket(&pair).unwrap(), stream);
            assert!(matches!(
                client_exchange(&phone, &mut wire, &pair, None).unwrap(),
                SyncOutcome::Done { .. }
            ));
            worker.join().unwrap();
        });
        assert_eq!(phone.document(from_pc.id).unwrap().fields, from_pc.fields);
        assert_eq!(pc.document(from_phone.id).unwrap().fields, from_phone.fields);
    }
}
