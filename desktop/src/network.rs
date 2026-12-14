//! Everything networked: the HTTP server that receives, multicast discovery, and
//! the send/receive workers, ported from `cli/src/`. Nothing blocks the GPUI
//! thread: workers report through the unbounded `NetworkEvent` channel.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use bytes::Bytes;
use futures_util::StreamExt;
use localsend::discovery::{
    DEFAULT_DISCOVERY_TIMEOUT, DeviceChannel, DeviceIdentity, DiscoveryConfig, DiscoveryEvent,
    DiscoveryHandle, HttpChannel, ProtocolType, StatefulDevice,
};
use localsend::http::client::ClientError;
use localsend::http::client::v2::LsHttpClientV2;
use localsend::http::dto_v2::{PrepareUploadRequestDtoV2, RegisterDtoV2};
use localsend::http::server::common::save::FileUploadTarget;
use localsend::http::server::v2::{PrepareUploadDecisionV2, ServerEventV2, SessionEndReasonV2};
use localsend::http::server::web::{WebConfig, WebMode};
use localsend::http::server::{ServerConfigV2, ServerHandle, start_with_port};
use localsend::model::transfer::{FileContent, FileDto};
use localsend::model::discovery::DeviceType;
use localsend::multicast::{DEFAULT_MULTICAST_GROUP, DEFAULT_MULTICAST_GROUP_V6, DEFAULT_PORT};
use localsend::util::error::ErrorChain;
use localsend::util::filename::{self, Rules};
use localsend::util::interface::{InterfaceFilter, local_interface_addresses};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::storage::{Favorite, HistoryEntry, Settings, Storage};

/// One small text file carries its content in `preview`; nothing to download.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;

/// A device in the discovery store, flattened for the UI.
#[derive(Clone)]
pub struct Device {
    pub alias: String,
    pub fingerprint: String,
    pub device_model: Option<String>,
    pub device_type: Option<DeviceType>,
    pub https: bool,
    pub port: u16,
    pub address: String,
    pub download: bool,
    /// Kept so the send worker can rank and dial its channels.
    pub stateful: StatefulDevice,
}

impl Device {
    fn new(stateful: StatefulDevice) -> Self {
        let channel = stateful.get_best_channel().and_then(|c| c.http().ok().cloned());
        Self {
            alias: stateful.device.alias.clone(),
            fingerprint: stateful.device.fingerprint.clone(),
            device_model: stateful.device.device_model.clone(),
            device_type: stateful.device.device_type,
            https: channel.as_ref().is_some_and(|c| c.protocol == ProtocolType::Https),
            port: channel.as_ref().map(|c| c.port).unwrap_or(DEFAULT_PORT),
            address: channel.map(|c| c.host).unwrap_or_default(),
            download: stateful.device.download,
            stateful,
        }
    }
}

/// Where the bytes of an offered file come from.
#[derive(Clone)]
pub enum FileSource {
    Path(PathBuf),
    Bytes(Bytes),
}

/// An outgoing offer: the request header plus one source per file id.
pub struct Payload {
    pub info: RegisterDtoV2,
    pub files: HashMap<String, FileDto>,
    pub sources: HashMap<String, FileSource>,
}

/// An incoming request waiting for the user's decision.
pub struct PendingRequest {
    pub session_id: String,
    pub alias: String,
    pub files: Vec<(String, FileDto)>,
    pub size: u64,
    /// The sender's text, when the request is a message: accepting it transfers nothing.
    pub message: Option<String>,
    /// Paired senders are accepted without asking.
    pub paired: bool,
}

/// Snapshot of a running receive session, cheap to copy for rendering.
#[derive(Clone, Default)]
pub struct ReceiveProgress {
    pub files: Vec<(String, FileDto)>,
    /// Bytes written so far, per file id.
    pub bytes: HashMap<String, Arc<AtomicU64>>,
    pub done: HashMap<String, PathBuf>,
    pub failed: HashMap<String, String>,
}

impl ReceiveProgress {
    pub fn total(&self) -> u64 {
        self.files.iter().map(|(_, file)| file.size).sum()
    }

    pub fn transferred(&self) -> u64 {
        self.bytes.values().map(|b| b.load(Ordering::Relaxed)).sum()
    }
}

/// What the user decided about the pending request. The server loop owns the
/// responder; the app only fills this slot.
pub enum Answer {
    Accept(HashSet<String>),
    Decline,
    /// Accept all files and remember the (verified) sender.
    AcceptAndPair,
}

/// A slot the server loop polls for answers.
pub type AnswerSlot = Arc<std::sync::Mutex<Option<Answer>>>;

pub struct ReceiveState {
    pub session_id: String,
    pub alias: String,
    pub progress: ReceiveProgress,
    pub started: Instant,
}

pub struct Network {
    pub tx: mpsc::UnboundedSender<NetworkEvent>,
    /// Mirrors the loop's receive session for rendering.
    pub receive: Arc<std::sync::Mutex<Option<ReceiveState>>>,
    /// Set by the server loop, read by the app.
    pub pending: Arc<std::sync::Mutex<Option<PendingRequest>>>,
    answer: AnswerSlot,
    server: Option<Arc<ServerHandle>>,
    server_stop: Option<oneshot::Sender<()>>,
    discovery: Option<Arc<DiscoveryHandle>>,
    discovery_stop: Option<oneshot::Sender<()>>,
}

impl Network {
    pub fn new(tx: mpsc::UnboundedSender<NetworkEvent>) -> Self {
        Self {
            tx,
            receive: Arc::new(std::sync::Mutex::new(None)),
            pending: Arc::new(std::sync::Mutex::new(None)),
            answer: Arc::new(std::sync::Mutex::new(None)),
            server: None,
            server_stop: None,
            discovery: None,
            discovery_stop: None,
        }
    }

    fn emit(&self, event: NetworkEvent) {
        let _ = self.tx.send(event);
    }

    /// Starts the HTTP server and discovery with the stored settings.
    pub async fn start(&mut self, storage: &Storage) -> anyhow::Result<()> {
        self.start_server(storage).await?;
        let settings = storage.settings();
        let (discovery_tx, mut discovery_rx) = mpsc::channel::<DiscoveryEvent>(64);
        let (discovery_stop, discovery_stop_rx) = oneshot::channel::<()>();
        let discovery = localsend::discovery::start(
            DiscoveryConfig {
                group: settings
                    .multicast_group
                    .as_deref()
                    .and_then(|group| group.parse().ok())
                    .unwrap_or(DEFAULT_MULTICAST_GROUP),
                group_v6: Some(DEFAULT_MULTICAST_GROUP_V6),
                port: DEFAULT_PORT,
                interface_filter: InterfaceFilter::default(),
                device: storage.multicast_device(),
                identity: DeviceIdentity {
                    cert_pem: storage.cert_pem().to_string(),
                    private_key_pem: storage.key_pem().to_string(),
                },
                timeout: DEFAULT_DISCOVERY_TIMEOUT,
                event_tx: Some(discovery_tx),
            },
            discovery_stop_rx,
        )
        .await;
        if let Some(err) = discovery.multicast_error() {
            self.emit(NetworkEvent::Log(format!("Multicast unavailable: {err:#}")));
        }
        self.discovery = Some(Arc::clone(&discovery));
        self.discovery_stop = Some(discovery_stop);

        let tx = self.tx.clone();
        tokio::spawn(async move {
            while let Some(event) = discovery_rx.recv().await {
                match event {
                    DiscoveryEvent::Discovered { .. } | DiscoveryEvent::Updated { .. } => {
                        let _ = tx.send(NetworkEvent::Devices);
                    }
                    DiscoveryEvent::Unreachable { device, error } => {
                        let _ = tx.send(NetworkEvent::Log(format!(
                            "{} could not be reached: {error}",
                            device.alias
                        )));
                    }
                    DiscoveryEvent::MulticastFailed => {
                        let _ = tx.send(NetworkEvent::Log(
                            "Multicast stopped working; only HTTP discovery is left".into(),
                        ));
                    }
                }
            }
        });
        Ok(())
    }

    async fn start_server(&mut self, storage: &Storage) -> anyhow::Result<()> {
        let settings = storage.settings();
        let (server_tx, mut server_rx) = mpsc::channel::<ServerEventV2>(16);
        let (server_stop, server_stop_rx) = oneshot::channel::<()>();
        let server = start_with_port(
            settings.port,
            if settings.encryption { Some(storage.pin_cert()) } else { None },
            storage.client_info(),
            None,
            Some(ServerConfigV2 {
                pin: settings.pin.clone(),
                verify_checksums: settings.verify_checksums,
                event_tx: server_tx,
            }),
            WebConfig {
                mode: WebMode::Disabled,
                ..WebConfig::default()
            },
            server_stop_rx,
        )
        .await
        .context("Could not start the HTTP server")?;
        self.server = Some(Arc::new(server));
        self.server_stop = Some(server_stop);
        self.emit(NetworkEvent::Receiving { running: true });

        let loop_state = ServerLoop {
            net_tx: self.tx.clone(),
            storage: storage.clone(),
            pending: Arc::clone(&self.pending),
            answer: Arc::clone(&self.answer),
            receive: Arc::clone(&self.receive),
        };
        tokio::spawn(async move {
            while let Some(event) = server_rx.recv().await {
                loop_state.handle(event);
            }
        });
        Ok(())
    }

    /// Port, PIN and encryption mode are fixed at start: changing them restarts.
    pub async fn restart_server(&mut self, storage: &Storage) -> anyhow::Result<()> {
        self.stop_server().await;
        self.start_server(storage).await
    }

    async fn stop_server(&mut self) {
        if let Some(stop) = self.server_stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), server.wait_stopped()).await;
        }
        self.emit(NetworkEvent::Receiving { running: false });
    }

    pub async fn shutdown(&mut self) {
        self.stop_server().await;
        if let Some(stop) = self.discovery_stop.take() {
            let _ = stop.send(());
        }
        if let Some(discovery) = self.discovery.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), discovery.wait_stopped()).await;
        }
    }

    pub fn is_running(&self) -> bool {
        self.server.is_some()
    }

    pub fn devices(&self) -> Vec<Device> {
        self.discovery
            .as_ref()
            .map(|discovery| {
                let mut devices: Vec<Device> =
                    discovery.devices().into_iter().map(Device::new).collect();
                devices.sort_by_key(|device| device.alias.to_lowercase());
                devices
            })
            .unwrap_or_default()
    }

    /// Announce, probe the favorites, then scan subnets if nothing answered.
    pub fn refresh(&self, favorites: &[Favorite], port: u16) {
        let Some(discovery) = self.discovery.clone() else { return };
        let known = favorites
            .iter()
            .filter_map(|favorite| {
                favorite.ip.clone().map(|host| HttpChannel {
                    host,
                    port: favorite.port,
                    protocol: if favorite.https { ProtocolType::Https } else { ProtocolType::Http },
                })
            })
            .collect::<Vec<_>>();
        let interface_ips = local_interface_addresses(&InterfaceFilter::default()).unwrap_or_default();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            discovery.announce();
            let _ = discovery
                .discover_staged(known, interface_ips, port, ProtocolType::Https, Duration::from_secs(1))
                .await;
            let _ = tx.send(NetworkEvent::Devices);
            let _ = tx.send(NetworkEvent::DiscoveryFinished);
        });
    }

    // ---- receiving -----------------------------------------------------

    /// Hands the user's decision to the server loop. `Answer::Accept` with an
    /// empty set means "everything offered".
    pub fn answer(&self, answer: Answer) {
        let answer = match answer {
            Answer::Accept(ids) if ids.is_empty() => {
                let offered = self
                    .pending
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|request| request.files.iter().map(|(id, _)| id.clone()).collect())
                    .unwrap_or_default();
                Answer::Accept(offered)
            }
            other => other,
        };
        *self.pending.lock().unwrap() = None;
        *self.answer.lock().unwrap() = Some(answer);
    }

    /// Stops the receive session locally and tells the sender.
    pub async fn cancel_receive(&mut self, storage: &Storage) {
        let Some(state) = self.receive.lock().unwrap().take() else { return };
        if let Some(server) = &self.server {
            server.cancel_v2_session(&state.session_id).await;
        }
        self.emit(NetworkEvent::ReceiveEnded {
            session_id: state.session_id,
        });
    }

    /// Appends the history entry of a finished receive and persists it.
    pub fn remember_receive(&self, storage: &mut Storage, state: &ReceiveState) {
        if !storage.settings().save_to_history {
            return;
        }
        let entries = state
            .progress
            .files
            .iter()
            .filter_map(|(id, file)| {
                state.progress.done.get(id).map(|path| HistoryEntry {
                    file_name: file.file_name.clone(),
                    file_type: file.file_type.clone(),
                    path: path.display().to_string(),
                    file_size: file.size,
                    sender_alias: state.alias.clone(),
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            storage.push_history(entries);
        }
    }

    // ---- sending -------------------------------------------------------

    /// Sends `payload` to `device`; progress and the outcome arrive as events.
    pub fn send(&self, storage: Arc<Storage>, device: StatefulDevice, payload: Payload) {
        let tx = self.tx.clone();
        let discovery = self.discovery.clone();
        let cancel = SendStop {
            token: CancellationToken::new(),
            by_peer: Arc::new(AtomicBool::new(false)),
        };
        let cancel_for_task = cancel.clone();
        tokio::spawn(async move {
            let (success, lines, dialed) = send_inner(&tx, storage, device, payload, cancel_for_task).await;
            // Rank the device's channels by what the first request showed.
            if let (Some(discovery), Some((fingerprint, channel, result))) = (discovery, dialed) {
                discovery.report_outbound(&fingerprint, channel, result);
            }
            let _ = tx.send(NetworkEvent::SendEnded { success, lines });
        });
    }

    /// The token of a send started from `send`: cancelling it aborts the
    /// current request and tells the receiver.
    pub fn cancel_handle(stop: &SendStop) -> CancellationToken {
        stop.token.clone()
    }
}


/// The server event loop: the only owner of the responder channels, so it alone
/// can accept or decline. The app answers through the shared `answer` slot.
struct ServerLoop {
    net_tx: mpsc::UnboundedSender<NetworkEvent>,
    storage: Storage,
    pending: Arc<std::sync::Mutex<Option<PendingRequest>>>,
    answer: AnswerSlot,
    receive: Arc<std::sync::Mutex<Option<ReceiveState>>>,
}

impl ServerLoop {
    fn handle(&self, event: ServerEventV2) {
        match event {
            // Peers that answer our announcement; the discovery store already has them.
            ServerEventV2::Register { .. } => {}
            ServerEventV2::PrepareUpload {
                session_id,
                ip,
                info,
                sender_fingerprint,
                files,
                decision_tx,
            } => self.prepare_upload(session_id, ip, info, sender_fingerprint, files, decision_tx),
            ServerEventV2::FileUpload { session_id, file_id, file, target_tx } => {
                self.file_upload(session_id, file_id, file, target_tx);
            }
            ServerEventV2::SessionEnd { session_id, reason } => {
                let mut state = self.receive.lock().unwrap();
                if let Some(state) = state.as_mut().filter(|s| s.session_id == session_id) {
                    if matches!(reason, SessionEndReasonV2::Cancelled) {
                        state.progress.failed.insert(String::new(), "cancelled".into());
                    }
                }
                let _ = self.net_tx.send(NetworkEvent::ReceiveEnded { session_id });
            }
            ServerEventV2::PrepareUploadAborted { session_id } => {
                let mut pending = self.pending.lock().unwrap();
                if pending.as_ref().is_some_and(|p| p.session_id == session_id) {
                    *pending = None;
                    let _ = self.net_tx.send(NetworkEvent::Pending(None));
                }
            }
            ServerEventV2::CancelReceived { .. } => {}
            ServerEventV2::ListenerFailed { error } => {
                let _ = self
                    .net_tx
                    .send(NetworkEvent::Log(format!("Server stopped: {error}")));
            }
        }
    }

    fn prepare_upload(
        &self,
        session_id: String,
        ip: localsend::http::server::PeerIp,
        info: RegisterDtoV2,
        sender_fingerprint: Option<String>,
        files: HashMap<String, FileDto>,
        decision_tx: oneshot::Sender<PrepareUploadDecisionV2>,
    ) {
        // Queued by a server that has since been stopped: the sender is gone.
        if decision_tx.is_closed() {
            return;
        }
        let verified = sender_fingerprint.is_some();
        let paired = verified
            && sender_fingerprint
                .as_deref()
                .is_some_and(|fingerprint| self.storage.is_paired(fingerprint));

        // A message carries its text in `preview`: accepting no file ends the
        // session and nothing is transferred.
        if let Some(text) = message_of(&files) {
            let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(HashSet::new()));
            let _ = self.net_tx.send(NetworkEvent::Message {
                alias: info.alias.clone(),
                text,
            });
            return;
        }

        let mut listed: Vec<(String, FileDto)> = files.into_iter().collect();
        listed.sort_by(|a, b| a.1.file_name.cmp(&b.1.file_name));
        let size = listed.iter().map(|(_, file)| file.size).sum();
        let alias = info.alias.clone();

        if paired {
            // Quick save: favorites are accepted without asking.
            let ids: HashSet<String> = listed.iter().map(|(id, _)| id.clone()).collect();
            let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(ids));
            self.start_receive(session_id, alias, listed);
            return;
        }

        *self.receive.lock().unwrap() = None;
        let request = PendingRequest {
            session_id,
            alias,
            files: listed,
            size,
            message: None,
            paired: false,
        };
        *self.pending.lock().unwrap() = Some(request.clone());
        let _ = self.net_tx.send(NetworkEvent::Pending(Some(request.clone())));

        // Wait for the user's answer; the sender may also give up first.
        let answer = Arc::clone(&self.answer);
        let pending = Arc::clone(&self.pending);
        let net_tx = self.net_tx.clone();
        let receive = Arc::clone(&self.receive);
        let mut storage = self.storage.clone();
        let session_for_state = request.session_id.clone();
        let alias_for_state = request.alias.clone();
        let files_for_state = request.files.clone();
        let pairable = sender_fingerprint.clone();
        tokio::spawn(async move {
            let decision = loop {
                if decision_tx.is_closed() {
                    break None;
                }
                if let Some(decision) = answer.lock().unwrap().take() {
                    break Some(decision);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            };
            *pending.lock().unwrap() = None;
            let Some(decision) = decision else {
                let _ = net_tx.send(NetworkEvent::Pending(None));
                return;
            };
            let (ids, pair) = match decision {
                Answer::Decline => {
                    // Dropping the responder is how a request is declined.
                    return;
                }
                Answer::Accept(chosen) => (chosen, false),
                Answer::AcceptAndPair => (HashSet::new(), true),
            };
            let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(ids));
            if pair {
                if let Some(fingerprint) = pairable {
                    storage.add_paired(&fingerprint);
                }
            }
            *receive.lock().unwrap() = Some(ReceiveState {
                session_id: session_for_state.clone(),
                alias: alias_for_state,
                progress: ReceiveProgress {
                    files: files_for_state,
                    ..Default::default()
                },
                started: Instant::now(),
            });
            let _ = net_tx.send(NetworkEvent::Pending(None));
            let _ = net_tx.send(NetworkEvent::ReceiveStarted {
                session_id: session_for_state,
            });
        });
    }

    fn start_receive(&self, session_id: String, alias: String, files: Vec<(String, FileDto)>) {
        *self.receive.lock().unwrap() = Some(ReceiveState {
            session_id: session_id.clone(),
            alias,
            progress: ReceiveProgress { files, ..Default::default() },
            started: Instant::now(),
        });
        let _ = self
            .net_tx
            .send(NetworkEvent::ReceiveStarted { session_id });
    }

    fn file_upload(
        &self,
        session_id: String,
        file_id: String,
        file: FileDto,
        target_tx: oneshot::Sender<FileUploadTarget>,
    ) {
        let destination = self.storage.destination();
        let path = match create_unique(&destination, &file.file_name) {
            Ok(path) => path,
            Err(err) => {
                let _ = self.net_tx.send(NetworkEvent::Log(format!(
                    "Could not create {}: {err}",
                    file.file_name
                )));
                return;
            }
        };
        let progress = Arc::new(AtomicU64::new(0));
        {
            let mut state = self.receive.lock().unwrap();
            let Some(state) = state.as_mut().filter(|s| s.session_id == session_id) else {
                // Unknown session: dropping the responder fails the request.
                return;
            };
            state.progress.bytes.insert(file_id.clone(), progress.clone());
        }

        let net_tx = self.net_tx.clone();
        let receive = Arc::clone(&self.receive);
        tokio::spawn(async move {
            let result = receive_into(path.clone(), progress, target_tx).await;
            let mut state = receive.lock().unwrap();
            if let Some(state) = state.as_mut().filter(|s| s.session_id == session_id) {
                match result {
                    Ok(()) => {
                        state.progress.done.insert(file_id, path);
                    }
                    Err(err) => {
                        let _ = net_tx.send(NetworkEvent::Log(format!(
                            "Failed to receive {}: {err}",
                            file.file_name
                        )));
                        state.progress.failed.insert(file_id, err);
                    }
                }
            }
            let _ = net_tx.send(NetworkEvent::ReceiveProgress);
        });
    }
}

/// Cancels and tracks one outgoing transfer.
pub struct SendStop {
    token: CancellationToken,
    /// Set before cancelling when the receiver asked for it.
    by_peer: Arc<AtomicBool>,
}

impl Clone for SendStop {
    fn clone(&self) -> Self {
        Self {
            token: self.token.clone(),
            by_peer: Arc::clone(&self.by_peer),
        }
    }
}

/// Creates the destination file without ever overwriting, like the app does.
pub fn create_unique(dir: &std::path::Path, file_name: &str) -> std::io::Result<PathBuf> {
    let name = filename::sanitize_path(file_name, Rules::current());
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let mut path = dir.join(&name);
    let mut i = 0;
    loop {
        match std::fs::File::create_new(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                i += 1;
                path = dir.join(format!("{stem} ({i}){extension}"));
            }
            result => return result.map(|_| path),
        }
    }
}

/// The text of a message request, which needs no transfer at all.
pub fn message_of(files: &HashMap<String, FileDto>) -> Option<String> {
    if files.len() != 1 {
        return None;
    }
    let file = files.values().next()?;
    if file.file_type != "text" && !file.file_type.starts_with("text/") {
        return None;
    }
    if file.size > MAX_MESSAGE_BYTES as u64 {
        return None;
    }
    file.preview
        .as_ref()
        .filter(|preview| preview.len() <= MAX_MESSAGE_BYTES)
        .cloned()
}

/// Writes one file into the destination, reporting cumulative bytes.
async fn receive_into(
    path: PathBuf,
    progress: Arc<AtomicU64>,
    target_tx: oneshot::Sender<FileUploadTarget>,
) -> Result<(), String> {
    let (progress_tx, mut progress_rx) = mpsc::channel::<u64>(16);
    let (result_tx, result_rx) = oneshot::channel::<Result<(), String>>();
    let _ = target_tx.send(FileUploadTarget::Path {
        path: path.clone(),
        result_tx,
        progress_tx: Some(progress_tx),
    });
    let (result, ()) = tokio::join!(result_rx, async {
        while let Some(written) = progress_rx.recv().await {
            progress.store(written, Ordering::Relaxed);
        }
    });
    let result = result.unwrap_or_else(|_| Err("Upload aborted".to_string()));
    if result.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
    }
    result
}

fn upload_body(content: FileContent, progress: impl Fn(u64) + Send + 'static) -> localsend::reqwest::Body {
    let mut sent = 0u64;
    let stream = content.into_stream().map(move |chunk| {
        let chunk = chunk?;
        sent += chunk.len() as u64;
        progress(sent);
        Ok::<Bytes, anyhow::Error>(chunk)
    });
    localsend::reqwest::Body::wrap_stream(stream)
}

async fn send_inner(
    tx: &mpsc::UnboundedSender<NetworkEvent>,
    storage: Arc<Storage>,
    device: StatefulDevice,
    payload: Payload,
    stop: SendStop,
) -> (bool, Vec<String>, Option<(String, DeviceChannel, Result<(), String>)>) {
    let mut lines = Vec::new();
    let alias = device.device.alias.clone();
    let mut log = |line: String| lines.push(format!("{alias}: {line}"));

    let channel = device.get_best_channel();
    let http = channel.as_ref().and_then(|channel| channel.http().ok().cloned());
    let Some(http) = http else {
        log("No address to reach this device".into());
        return (false, lines, None);
    };
    let protocol = http.protocol;
    let expected = match protocol {
        ProtocolType::Https => Some(device.device.fingerprint.clone()),
        ProtocolType::Http => None,
    };
    let client = match LsHttpClientV2::try_new(storage.key_pem(), storage.cert_pem(), expected, None) {
        Ok(client) => client,
        Err(err) => {
            log(format!("Could not create the HTTP client: {err}"));
            return (false, lines, None);
        }
    };

    let offered = payload.files.len();
    let is_message = offered == 1 && payload.files.values().all(|file| file.preview.is_some());
    let mut sources = payload.sources;
    let files = payload.files;
    let prepared = client
        .prepare_upload(
            protocol,
            &http.host,
            http.port,
            None,
            PrepareUploadRequestDtoV2 { info: payload.info, files: files.clone() },
            None,
            stop.token.clone(),
        )
        .await;

    let mut dialed = None;
    if let Some(result) = channel_outcome(&prepared) {
        if let Some(channel) = channel.cloned() {
            dialed = Some((device.device.fingerprint.clone(), channel.clone(), result.clone()));
            let _ = tx.send(NetworkEvent::SendDialed {
                fingerprint: device.device.fingerprint.clone(),
                channel,
                result,
            });
        }
    }

    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(ClientError::Cancelled) => {
            log("Cancelled".into());
            return (false, lines, None);
        }
        Err(ClientError::StatusCode(err)) => {
            log(match err.status {
                401 => "PIN required".to_string(),
                403 => "Declined".to_string(),
                409 => "Blocked by another session".to_string(),
                429 => "Too many requests".to_string(),
                status => format!("Failed with status {status}"),
            });
            return (false, lines, None);
        }
        Err(err) => {
            log(format!("{err}"));
            return (false, lines, None);
        }
    };

    let Some(response) = prepared.response else {
        if is_message {
            log("Message sent".into());
            return (true, lines, None);
        }
        log("Everything was declined".into());
        return (false, lines, None);
    };

    let _ = tx.send(NetworkEvent::SendSessionStarted {
        session_id: response.session_id.clone(),
    });
    if response.files.len() < offered {
        log(format!("receiver accepted {} of {offered} files", response.files.len()));
    }

    let mut ids: Vec<String> = response.files.keys().cloned().collect();
    ids.sort_by_key(|id| files[id].file_name.clone());

    let started = Instant::now();
    let mut sent_files = 0usize;
    let mut sent_bytes = 0u64;
    for file_id in ids {
        let token = response.files[&file_id].clone();
        let file = files[&file_id].clone();
        let content = match sources.remove(&file_id) {
            Some(FileSource::Path(path)) => FileContent::Path(path),
            Some(FileSource::Bytes(bytes)) => {
                let (bytes_tx, bytes_rx) = mpsc::channel(1);
                let _ = bytes_tx.try_send(bytes);
                FileContent::Stream(bytes_rx)
            }
            None => continue,
        };
        let base = sent_bytes;
        let tx_progress = tx.clone();
        let body = upload_body(content, move |bytes| {
            let _ = tx_progress.send(NetworkEvent::SendProgress(base + bytes));
        });

        match client
            .upload(
                protocol,
                &http.host,
                http.port,
                None,
                &response.session_id,
                &file_id,
                &token,
                body,
                stop.token.clone(),
            )
            .await
        {
            Ok(()) => {
                sent_files += 1;
                sent_bytes += file.size;
            }
            Err(ClientError::Cancelled) => {
                if stop.by_peer.load(Ordering::Relaxed) {
                    log(format!("Cancelled by receiver ({sent_files} sent)"));
                } else {
                    let _ = client.cancel(protocol, &http.host, http.port, &response.session_id).await;
                    log(format!("Cancelled ({sent_files} sent)"));
                }
                return (false, lines, None);
            }
            Err(err) => {
                log(format!("Failed to upload {}: {err}", file.file_name));
                let _ = client.cancel(protocol, &http.host, http.port, &response.session_id).await;
                return (false, lines, None);
            }
        }
    }

    if is_message && sent_files == 1 {
        log("Message sent".into());
        return (true, lines, dialed);
    }
    log(format!(
        "Sent {sent_files} file{} ({}) in {:.1}s",
        if sent_files == 1 { "" } else { "s" },
        format_bytes(sent_bytes),
        started.elapsed().as_secs_f32()
    ));
    (true, lines)
}

/// The first request tells whether the channel works; errors that came back
/// from the device still count as reachable.
fn channel_outcome<T>(result: &Result<T, ClientError>) -> Option<Result<(), String>> {
    match result {
        Err(err) if err.is_unreachable() => Some(Err(ErrorChain(err).to_string())),
        Ok(_) | Err(ClientError::StatusCode(_) | ClientError::Reqwest(_)) => Some(Ok(())),
        Err(_) => None,
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < UNITS.len() {
        value /= 1000.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
