//! Everything networked: the HTTP server that receives, multicast discovery, and
//! the send/receive workers, ported from `cli/src/`. Nothing blocks the GPUI
//! thread: workers report through the unbounded `NetworkEvent` channel.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use bytes::Bytes;
use futures_util::{FutureExt, StreamExt};
use localsend::discovery::{
    DeviceChannel, DeviceIdentity, DiscoveryConfig, DiscoveryEvent, DiscoveryHandle, HttpChannel,
    StatefulDevice,
};
use localsend::http::client::ClientError;
use localsend::http::client::v2::LsHttpClientV2;
use localsend::http::dto_v2::{PrepareUploadRequestDtoV2, RegisterDtoV2};
use localsend::http::server::common::save::FileUploadTarget;
use localsend::http::server::v2::{PrepareUploadDecisionV2, ServerEventV2, SessionEndReasonV2};
use localsend::http::server::web::{WebConfig, WebDownloadConfig, WebDownloadEvent, WebMode};
use localsend::http::server::{ServerConfigV2, ServerHandle, start_with_port};
use localsend::model::discovery::DeviceType;
use localsend::model::discovery::ProtocolType;
use localsend::model::transfer::{FileContent, FileDto, FileMetadata};
use localsend::multicast::{DEFAULT_MULTICAST_GROUP, DEFAULT_MULTICAST_GROUP_V6, DEFAULT_PORT};
use localsend::util::error::ErrorChain;
use localsend::util::filename::{self, Rules};
use localsend::util::interface::{InterfaceFilter, local_interface_addresses};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::storage::{Favorite, QuickSaveMode, Storage};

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
        let channel = stateful.get_best_channel().and_then(|c| c.http().cloned());
        Self {
            alias: stateful.device.alias.clone(),
            fingerprint: stateful.device.fingerprint.clone(),
            device_model: stateful.device.device_model.clone(),
            device_type: stateful.device.device_type.clone(),
            https: channel
                .as_ref()
                .is_some_and(|c| c.protocol == ProtocolType::Https),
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
#[derive(Clone)]
pub struct PendingRequest {
    pub session_id: String,
    pub alias: String,
    pub files: Vec<(String, FileDto)>,
    pub size: u64,
    /// The sender's advertised model and type, for display.
    pub device_model: Option<String>,
    pub device_type: Option<DeviceType>,
    /// The sender's fingerprint was proven by its client certificate.
    /// Only then may the user pair with it.
    pub verified: bool,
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
#[derive(Debug)]
pub enum Answer {
    Accept(HashSet<String>),
    /// Accept the given file ids, some under new names (id -> name).
    AcceptRenamed {
        ids: HashSet<String>,
        renames: HashMap<String, String>,
    },
    /// Accept the selected files and remember the verified sender as paired.
    AcceptAndPair {
        ids: HashSet<String>,
        renames: HashMap<String, String>,
    },
    Decline,
}

/// Builds the answer for the receive UI. The selection is always explicit, so
/// deselecting everything accepts nothing instead of everything.
pub fn answer_for_selection(
    selected: &HashSet<String>,
    renames: &HashMap<String, String>,
    pair: bool,
) -> Answer {
    let renames: HashMap<String, String> = renames
        .iter()
        .filter(|(id, _)| selected.contains(*id))
        .map(|(id, name)| (id.clone(), name.clone()))
        .collect();
    if pair {
        Answer::AcceptAndPair {
            ids: selected.clone(),
            renames,
        }
    } else if renames.is_empty() {
        Answer::Accept(selected.clone())
    } else {
        Answer::AcceptRenamed {
            ids: selected.clone(),
            renames,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct DecisionPlan {
    ids: HashSet<String>,
    renames: HashMap<String, String>,
    pair: bool,
}

/// Filters a decision to offered file ids and drops pairing from an
/// unverified sender.
fn resolve_answer(
    answer: Answer,
    offered: &[(String, FileDto)],
    verified: bool,
) -> Option<DecisionPlan> {
    let offered_ids: HashSet<String> = offered.iter().map(|(id, _)| id.clone()).collect();
    let plan = match answer {
        Answer::Decline => return None,
        Answer::Accept(ids) => DecisionPlan {
            ids,
            renames: HashMap::new(),
            pair: false,
        },
        Answer::AcceptRenamed { ids, renames } => DecisionPlan {
            ids,
            renames,
            pair: false,
        },
        Answer::AcceptAndPair { ids, renames } => DecisionPlan {
            ids,
            renames,
            pair: verified,
        },
    };
    let ids: HashSet<String> = plan
        .ids
        .into_iter()
        .filter(|id| offered_ids.contains(id))
        .collect();
    let renames = plan
        .renames
        .into_iter()
        .filter(|(id, _)| ids.contains(id))
        .collect();
    Some(DecisionPlan {
        ids,
        renames,
        pair: plan.pair && !offered_ids.is_empty(),
    })
}

/// A slot the server loop polls for answers: (session id, answer), so a
/// late answer cannot be consumed by the next request.
pub type AnswerSlot = Arc<std::sync::Mutex<Option<(String, Answer)>>>;

/// What the UI reacts to. The receive lifecycle is also mirrored in the
/// shared snapshots for rendering; these events only signal changes.
pub enum NetworkEvent {
    Devices,
    DiscoveryFinished,
    /// The server started (`running`) with this port and these local IPs.
    Receiving {
        running: bool,
        port: u16,
        local_ips: Vec<String>,
    },
    /// The request waiting for a decision, or `None` once it is gone.
    Pending(Option<PendingRequest>),
    ReceiveStarted {
        session_id: String,
    },
    ReceiveProgress,
    ReceiveEnded {
        session_id: String,
        cancelled: bool,
    },
    /// A verified sender was accepted and paired; the app persists it on
    /// its own `Storage`.
    Paired(String),
    /// A message request: the text is the whole request.
    Message {
        alias: String,
        text: String,
    },
    /// A manual-address probe answered with this device.
    ManualDevice(Box<Device>),
    SendSessionStarted {
        session_id: String,
    },
    SendProgress(u64),
    SendEnded {
        success: bool,
        lines: Vec<String>,
    },
    Log(String),
}

/// Cheap copy of the running receive, for rendering and for the history.
#[derive(Clone)]
pub struct ReceiveSnapshot {
    pub session_id: String,
    pub alias: String,
    pub files: Vec<(String, u64)>,
    pub total: u64,
    pub transferred: u64,
    /// (file name, file type, saved path, size) per finished file.
    pub done_paths: Vec<(String, String, PathBuf, u64)>,
    pub failed: usize,
    pub cancelled: bool,
}

/// Cheap copy of the running send, for rendering.
#[derive(Clone)]
pub struct SendSnapshot {
    pub alias: String,
    pub sent: u64,
    pub total: u64,
}

/// State the tokio side writes and the GPUI side reads. The locks are only
/// ever held to swap a snapshot, never across an await.
#[derive(Clone, Default)]
pub struct Shared {
    pub devices: Arc<std::sync::Mutex<Vec<Device>>>,
    pub receive: Arc<std::sync::Mutex<Option<ReceiveState>>>,
    pub pending: Arc<std::sync::Mutex<Option<PendingRequest>>>,
    pub web_pending: Arc<std::sync::Mutex<Vec<WebPending>>>,
}

/// A browser asking to download the web-shared files.
#[derive(Clone)]
pub struct WebPending {
    pub session_id: String,
    pub ip: String,
    pub user_agent: Option<String>,
    /// `Some(true)` once accepted, `Some(false)` once declined.
    pub accepted: Option<bool>,
}

/// What the HTTP server serves at `/`: nothing, the upload page (browsers
/// send files to us), or the download page (browsers fetch our files).
#[derive(Clone, Default)]
pub enum WebChoice {
    #[default]
    Disabled,
    Upload {
        pin: Option<String>,
    },
    Download {
        files: HashMap<String, FileDto>,
        sources: HashMap<String, FileSource>,
        pin: Option<String>,
    },
}

pub struct ReceiveState {
    pub session_id: String,
    pub alias: String,
    pub progress: ReceiveProgress,
    pub started: Instant,
}

pub struct Network {
    pub tx: mpsc::UnboundedSender<NetworkEvent>,
    /// Mirrors the loop's snapshots for rendering.
    pub shared: Shared,
    answer: AnswerSlot,
    server: Option<Arc<ServerHandle>>,
    server_stop: Option<oneshot::Sender<()>>,
    discovery: Option<Arc<DiscoveryHandle>>,
    discovery_stop: Option<oneshot::Sender<()>>,
    /// Cancels the running send, if any.
    send_cancel: Arc<std::sync::Mutex<Option<CancellationToken>>>,
    /// Set before cancelling when the receiver asked for it.
    send_by_peer: Arc<AtomicBool>,
    /// Session of the running send, so a receiver cancel can be matched.
    send_session: Arc<std::sync::Mutex<Option<String>>>,
    /// The web share the server was last started with.
    web_choice: Arc<std::sync::Mutex<WebChoice>>,
    /// Sources for web-download file requests, by file id.
    web_sources: Arc<std::sync::Mutex<HashMap<String, FileSource>>>,
    /// Answers to web download requests, keyed by session id.
    web_answer: Arc<std::sync::Mutex<HashMap<String, bool>>>,
    /// Folder for the next receive session when set by the user.
    receive_destination: Arc<std::sync::Mutex<Option<PathBuf>>>,
    /// The latest settings, shared with the server loop so favorites and
    /// paired devices take effect without restarting the server.
    storage: Arc<std::sync::Mutex<Option<Storage>>>,
    /// Last storage the network was started with; restarts reuse it.
    current: Option<Storage>,
    /// Target IP of the running send, checked against CancelReceived.
    send_peer_ip: Arc<std::sync::Mutex<Option<std::net::IpAddr>>>,
}

impl Network {
    pub fn new(tx: mpsc::UnboundedSender<NetworkEvent>, shared: Shared) -> Self {
        Self {
            tx,
            shared,
            answer: Arc::new(std::sync::Mutex::new(None)),
            server: None,
            server_stop: None,
            discovery: None,
            discovery_stop: None,
            send_cancel: Arc::new(std::sync::Mutex::new(None)),
            send_by_peer: Arc::new(AtomicBool::new(false)),
            send_session: Arc::new(std::sync::Mutex::new(None)),
            web_choice: Arc::new(std::sync::Mutex::new(WebChoice::Disabled)),
            web_sources: Arc::new(std::sync::Mutex::new(HashMap::new())),
            web_answer: Arc::new(std::sync::Mutex::new(HashMap::new())),
            receive_destination: Arc::new(std::sync::Mutex::new(None)),
            storage: Arc::new(std::sync::Mutex::new(None)),
            current: None,
            send_peer_ip: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    fn emit(&self, event: NetworkEvent) {
        let _ = self.tx.send(event);
    }

    /// Starts the HTTP server and discovery with the stored settings.
    pub async fn start(&mut self, storage: &Storage) -> anyhow::Result<()> {
        self.current = Some(storage.clone());
        *self.storage.lock().unwrap() = Some(storage.clone());
        let result = self.start_server(storage).await;
        self.start_discovery(storage).await;
        self.refresh(
            &storage.settings().favorites.clone(),
            storage.settings().port,
        );
        result
    }

    /// Creates discovery with the given storage: the multicast device
    /// (alias, port, protocol) and the interface filter are captured here,
    /// so a settings change needs a fresh discovery.
    async fn start_discovery(&mut self, storage: &Storage) {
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
                interface_filter: interface_filter(settings),
                device: storage.multicast_device(),
                identity: DeviceIdentity {
                    cert_pem: storage.cert_pem().to_string(),
                    private_key_pem: storage.key_pem().to_string(),
                },
                timeout: Duration::from_millis(settings.discovery_timeout_ms.max(50)),
                event_tx: Some(discovery_tx),
            },
            discovery_stop_rx,
        )
        .await;
        if let Some(err) = discovery.multicast_error() {
            self.emit(NetworkEvent::Log(format!("Multicast unavailable: {err:#}")));
        }
        let discovery = Arc::new(discovery);
        self.discovery = Some(Arc::clone(&discovery));
        self.discovery_stop = Some(discovery_stop);

        let tx = self.tx.clone();
        let shared = self.shared.clone();
        let discovery_for_events = Arc::clone(&discovery);
        tokio::spawn(async move {
            while let Some(event) = discovery_rx.recv().await {
                match event {
                    DiscoveryEvent::Discovered { .. } | DiscoveryEvent::Updated { .. } => {
                        let mut devices: Vec<Device> = discovery_for_events
                            .devices()
                            .into_iter()
                            .map(Device::new)
                            .collect();
                        devices.sort_by_key(|device| device.alias.to_lowercase());
                        *shared.devices.lock().unwrap() = devices;
                        let _ = tx.send(NetworkEvent::Devices);
                    }
                    DiscoveryEvent::Unreachable { device, error } => {
                        let mut devices: Vec<Device> = discovery_for_events
                            .devices()
                            .into_iter()
                            .map(Device::new)
                            .collect();
                        devices.sort_by_key(|device| device.alias.to_lowercase());
                        *shared.devices.lock().unwrap() = devices;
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
    }

    async fn stop_discovery(&mut self) {
        if let Some(stop) = self.discovery_stop.take() {
            let _ = stop.send(());
        }
        if let Some(discovery) = self.discovery.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), discovery.wait_stopped()).await;
        }
    }

    /// Drops the pending card, the receive snapshot and any unconsumed
    /// answer, so nothing from a previous server leaks into the next one.
    fn clear_session_state(&self) {
        *self.shared.pending.lock().unwrap() = None;
        *self.shared.receive.lock().unwrap() = None;
        *self.answer.lock().unwrap() = None;
    }

    async fn start_server(&mut self, storage: &Storage) -> anyhow::Result<()> {
        self.clear_session_state();
        let settings = storage.settings();
        let (web_config, web_rx) = self.web_config();
        let (server_tx, mut server_rx) = mpsc::channel::<ServerEventV2>(16);
        let (server_stop, server_stop_rx) = oneshot::channel::<()>();
        // Extract the PIN first: a guard temporary here would live across the await.
        let pin = match &*self.web_choice.lock().unwrap() {
            WebChoice::Upload { pin } => pin.clone(),
            _ => settings.pin.clone(),
        };
        let server = start_with_port(
            settings.port,
            if settings.encryption {
                Some(storage.pin_cert())
            } else {
                None
            },
            storage.client_info(),
            None,
            Some(ServerConfigV2 {
                pin,
                verify_checksums: settings.verify_checksums,
                event_tx: server_tx,
            }),
            web_config,
            server_stop_rx,
        )
        .await
        .context("Could not start the HTTP server")?;
        let port = server.port();
        let local_ips: Vec<String> = server
            .local_addresses()
            .iter()
            .map(|a| a.ip().to_string())
            .collect();
        self.server = Some(Arc::new(server));
        self.server_stop = Some(server_stop);
        self.emit(NetworkEvent::Receiving {
            running: true,
            port,
            local_ips,
        });
        if let Some(mut web_rx) = web_rx {
            self.spawn_web_download_handler(&mut web_rx, storage);
        }

        let loop_state = ServerLoop {
            net_tx: self.tx.clone(),
            storage: storage.clone(),
            pending: Arc::clone(&self.shared.pending),
            answer: Arc::clone(&self.answer),
            receive: Arc::clone(&self.shared.receive),
            send_cancel: Arc::clone(&self.send_cancel),
            send_by_peer: Arc::clone(&self.send_by_peer),
            send_session: Arc::clone(&self.send_session),
            receive_destination: Arc::clone(&self.receive_destination),
            storage: Arc::clone(&self.storage),
            send_peer_ip: Arc::clone(&self.send_peer_ip),
            in_flight_uploads: Arc::new(AtomicUsize::new(0)),
        };
        tokio::spawn(async move {
            while let Some(event) = server_rx.recv().await {
                loop_state.handle(event);
            }
        });
        Ok(())
    }

    /// Port, PIN and encryption mode are fixed at start: changing them restarts.
    /// Discovery captures the multicast device and filters too, so it is
    /// stopped and recreated with the new storage.
    pub async fn restart_server(&mut self, storage: &Storage) -> anyhow::Result<()> {
        self.current = Some(storage.clone());
        *self.storage.lock().unwrap() = Some(storage.clone());
        self.stop_discovery().await;
        self.stop_server().await;
        let result = self.start_server(storage).await;
        // Discovery is independent of the HTTP bind: keep it alive so the
        // user can still see devices and fix the setting that failed.
        self.start_discovery(storage).await;
        self.refresh(
            &storage.settings().favorites.clone(),
            storage.settings().port,
        );
        result
    }

    async fn stop_server(&mut self) {
        if let Some(stop) = self.server_stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = tokio::time::timeout(Duration::from_secs(1), server.wait_stopped()).await;
        }
        self.clear_session_state();
        self.emit(NetworkEvent::Receiving {
            running: false,
            port: 0,
            local_ips: Vec::new(),
        });
    }

    pub async fn shutdown(&mut self) {
        self.stop_server().await;
        self.stop_discovery().await;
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
        let Some(discovery) = self.discovery.clone() else {
            return;
        };
        let known = favorites
            .iter()
            .filter_map(|favorite| {
                favorite.ip.clone().map(|host| HttpChannel {
                    host,
                    port: favorite.port,
                    protocol: if favorite.https {
                        ProtocolType::Https
                    } else {
                        ProtocolType::Http
                    },
                })
            })
            .collect::<Vec<_>>();
        let filter = self
            .current
            .as_ref()
            .map(|storage| interface_filter(storage.settings()))
            .unwrap_or_default();
        let interface_ips = local_interface_addresses(&filter).unwrap_or_default();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            discovery.announce().await;
            let _ = discovery
                .discover_staged(
                    known,
                    interface_ips,
                    port,
                    ProtocolType::Https,
                    Duration::from_secs(1),
                )
                .await;
            let _ = tx.send(NetworkEvent::Devices);
            let _ = tx.send(NetworkEvent::DiscoveryFinished);
        });
    }

    // ---- receiving -----------------------------------------------------

    /// Hands the user's decision to the server loop. The empty selection stays
    /// empty: core answers 204 and transfers nothing.
    pub fn answer(&self, session_id: Option<String>, answer: Answer) {
        let mut pending = self.shared.pending.lock().unwrap();
        let session_id =
            session_id.or_else(|| pending.as_ref().map(|request| request.session_id.clone()));
        if let Some(request) = pending.as_ref()
            && session_id.as_deref() == Some(request.session_id.as_str())
        {
            *pending = None;
        }
        drop(pending);
        // Tag the answer with its session: a late answer must not be
        // consumed by the next request.
        if let Some(session_id) = session_id {
            *self.answer.lock().unwrap() = Some((session_id, answer));
        }
    }

    /// Stops the receive session locally and tells the sender.
    pub async fn cancel_receive(&mut self) {
        let Some(state) = self.shared.receive.lock().unwrap().take() else {
            return;
        };
        if let Some(server) = &self.server {
            server.cancel_v2_session(&state.session_id).await;
        }
        self.emit(NetworkEvent::ReceiveEnded {
            session_id: state.session_id,
            cancelled: true,
        });
    }

    // ---- sending -------------------------------------------------------

    /// Sends `payload` to `device`; progress and the outcome arrive as events.
    pub fn send(&self, storage: Storage, device: StatefulDevice, payload: Payload) {
        let tx = self.tx.clone();
        let discovery = self.discovery.clone();
        let target_ip = device
            .get_best_channel()
            .and_then(|channel| channel.http())
            .and_then(|http| http.host.split('%').next())
            .and_then(|host| host.parse::<std::net::IpAddr>().ok());
        *self.send_peer_ip.lock().unwrap() = target_ip;
        self.send_by_peer.store(false, Ordering::Relaxed);
        *self.send_session.lock().unwrap() = None;
        let cancel = SendStop {
            token: CancellationToken::new(),
            by_peer: Arc::clone(&self.send_by_peer),
        };
        *self.send_cancel.lock().unwrap() = Some(cancel.token.clone());
        let cancel_slot = Arc::clone(&self.send_cancel);
        let session_slot = Arc::clone(&self.send_session);
        let peer_ip_slot = Arc::clone(&self.send_peer_ip);
        let cancel_for_task = cancel.clone();
        tokio::spawn(async move {
            let result = std::panic::AssertUnwindSafe(send_inner(
                &tx,
                &storage,
                device,
                payload,
                cancel_for_task,
                &session_slot,
            ))
            .catch_unwind()
            .await;
            let (success, lines, dialed) = match result {
                Ok(value) => value,
                Err(_) => (false, vec!["Send failed unexpectedly".to_string()], None),
            };
            *session_slot.lock().unwrap() = None;
            *peer_ip_slot.lock().unwrap() = None;
            *cancel_slot.lock().unwrap() = None;
            // Rank the device's channels by what the first request showed.
            if let (Some(discovery), Some((fingerprint, channel, result))) = (discovery, dialed) {
                discovery.report_outbound(&fingerprint, channel, result);
            }
            let _ = tx.send(NetworkEvent::SendEnded { success, lines });
        });
    }

    /// Cancels the running send; the upload request aborts on the token and
    /// the task tells the receiver.
    pub fn cancel_send(&self) {
        if let Some(token) = self.send_cancel.lock().unwrap().clone() {
            token.cancel();
        }
    }
}

/// The server event loop: the only owner of the responder channels, so it alone
/// can accept or decline. The app answers through the shared `answer` slot.
impl Network {
    /// The web configuration for the next server start, from the current choice.
    /// Download mode also returns the receiver for its events.
    fn web_config(&self) -> (WebConfig, Option<mpsc::Receiver<WebDownloadEvent>>) {
        match &*self.web_choice.lock().unwrap() {
            WebChoice::Disabled => (WebConfig::default(), None),
            WebChoice::Upload { .. } => (
                WebConfig {
                    mode: WebMode::Upload,
                    ..WebConfig::default()
                },
                None,
            ),
            WebChoice::Download { files, pin, .. } => {
                let (event_tx, event_rx) = mpsc::channel::<WebDownloadEvent>(16);
                (
                    WebConfig {
                        mode: WebMode::Download(WebDownloadConfig {
                            files: files.clone(),
                            pin: pin.clone(),
                            event_tx,
                        }),
                        ..WebConfig::default()
                    },
                    Some(event_rx),
                )
            }
        }
    }

    /// Answers browser download requests (or auto-accepts them) and serves
    /// file contents, until the server stops and the channel closes.
    fn spawn_web_download_handler(
        &self,
        rx: &mut mpsc::Receiver<WebDownloadEvent>,
        storage: &Storage,
    ) {
        let shared = self.shared.clone();
        let answer = Arc::clone(&self.web_answer);
        let sources = Arc::clone(&self.web_sources);
        let auto_accept = storage.settings().share_via_link_auto_accept;
        let mut rx = std::mem::replace(rx, mpsc::channel(1).1);
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    WebDownloadEvent::PrepareDownload {
                        ip,
                        session_id,
                        user_agent,
                        decision_tx,
                    } => {
                        shared.web_pending.lock().unwrap().push(WebPending {
                            session_id: session_id.clone(),
                            ip: ip.ip.to_string(),
                            user_agent,
                            accepted: None,
                        });
                        if auto_accept {
                            mark_web_pending(&shared, &session_id, true);
                            let _ = decision_tx.send(true);
                            continue;
                        }
                        let shared2 = shared.clone();
                        let answer2 = Arc::clone(&answer);
                        let session2 = session_id.clone();
                        tokio::spawn(async move {
                            let decision = loop {
                                if decision_tx.is_closed() {
                                    break None;
                                }
                                let taken = answer2.lock().unwrap().remove(&session2);
                                if let Some(accepted) = taken {
                                    break Some(accepted);
                                }
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            };
                            let Some(accepted) = decision else {
                                shared2
                                    .web_pending
                                    .lock()
                                    .unwrap()
                                    .retain(|p| p.session_id != session2);
                                return;
                            };
                            mark_web_pending(&shared2, &session2, accepted);
                            let _ = decision_tx.send(accepted);
                        });
                    }
                    WebDownloadEvent::FileDownload {
                        file_id,
                        content_tx,
                        ..
                    } => {
                        let content = sources.lock().unwrap().get(&file_id).cloned().map(
                            |source| match source {
                                FileSource::Path(path) => FileContent::Path(path),
                                FileSource::Bytes(bytes) => {
                                    let (tx, stream_rx) = mpsc::channel::<Bytes>(1);
                                    tokio::spawn(async move {
                                        let _ = tx.send(bytes).await;
                                    });
                                    FileContent::Stream(stream_rx)
                                }
                            },
                        );
                        if let Some(content) = content {
                            let _ = content_tx.send(content);
                        }
                    }
                }
            }
        });
    }

    /// Switches the web share and restarts the server with it.
    pub async fn set_web(&mut self, choice: WebChoice) {
        if let WebChoice::Download { sources, .. } = &choice {
            *self.web_sources.lock().unwrap() = sources.clone();
        } else {
            self.web_sources.lock().unwrap().clear();
        }
        self.shared.web_pending.lock().unwrap().clear();
        self.web_answer.lock().unwrap().clear();
        *self.web_choice.lock().unwrap() = choice;
        if let Some(storage) = self.current.clone()
            && let Err(err) = self.restart_server(&storage).await
        {
            self.emit(NetworkEvent::Log(format!("{err:#}")));
        }
    }

    /// Answers a pending web download request.
    pub fn answer_web(&self, session_id: String, accept: bool) {
        self.web_answer.lock().unwrap().insert(session_id, accept);
    }

    /// Probes the given hosts (manual address / favorites) and publishes
    /// the first device that answers.
    pub async fn discover_manual(&self, hosts: Vec<String>, port: u16, https: bool) {
        let Some(discovery) = self.discovery.clone() else {
            self.emit(NetworkEvent::Log("Discovery is not running".into()));
            return;
        };
        let protocol = if https {
            ProtocolType::Https
        } else {
            ProtocolType::Http
        };
        for host in &hosts {
            match discovery.discover(host, port, protocol).await {
                Ok(Some(device)) => {
                    let mut devices = self.shared.devices.lock().unwrap();
                    let device = Device::new(device);
                    devices.retain(|d| d.fingerprint != device.fingerprint);
                    devices.push(device.clone());
                    drop(devices);
                    self.emit(NetworkEvent::ManualDevice(Box::new(device)));
                    self.emit(NetworkEvent::Devices);
                    return;
                }
                Ok(None) => {
                    self.emit(NetworkEvent::Log(format!("{host} is this device")));
                    return;
                }
                Err(_) => continue,
            }
        }
        self.emit(NetworkEvent::Log(
            "No device answered at that address".into(),
        ));
    }
}

fn mark_web_pending(shared: &Shared, session_id: &str, accepted: bool) {
    let mut pending = shared.web_pending.lock().unwrap();
    if let Some(entry) = pending.iter_mut().find(|p| p.session_id == session_id) {
        entry.accepted = Some(accepted);
    }
}

/// The discovery interface filter from the whitelist/blacklist settings.
pub(crate) fn interface_filter(settings: &crate::storage::Settings) -> InterfaceFilter {
    InterfaceFilter {
        whitelist: (!settings.network_whitelist.is_empty())
            .then(|| settings.network_whitelist.clone()),
        blacklist: (!settings.network_blacklist.is_empty())
            .then(|| settings.network_blacklist.clone()),
    }
}

struct ServerLoop {
    net_tx: mpsc::UnboundedSender<NetworkEvent>,
    storage: Arc<std::sync::Mutex<Option<Storage>>>,
    pending: Arc<std::sync::Mutex<Option<PendingRequest>>>,
    answer: AnswerSlot,
    receive: Arc<std::sync::Mutex<Option<ReceiveState>>>,
    send_cancel: Arc<std::sync::Mutex<Option<CancellationToken>>>,
    send_by_peer: Arc<AtomicBool>,
    send_session: Arc<std::sync::Mutex<Option<String>>>,
    receive_destination: Arc<std::sync::Mutex<Option<PathBuf>>>,
    send_peer_ip: Arc<std::sync::Mutex<Option<std::net::IpAddr>>>,
    in_flight_uploads: Arc<AtomicUsize>,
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
            ServerEventV2::FileUpload {
                session_id,
                file_id,
                file,
                target_tx,
            } => {
                self.file_upload(session_id, file_id, file, target_tx);
            }
            ServerEventV2::SessionEnd { session_id, reason } => {
                let cancelled = matches!(reason, SessionEndReasonV2::Cancelled);
                let tx = self.net_tx.clone();
                let in_flight = Arc::clone(&self.in_flight_uploads);
                // SessionEnd can arrive before the receive task has recorded
                // the last finished file; wait until every upload has updated
                // the snapshot before reporting the end.
                tokio::spawn(async move {
                    while in_flight.load(Ordering::SeqCst) > 0 {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    let _ = tx.send(NetworkEvent::ReceiveEnded {
                        session_id,
                        cancelled,
                    });
                });
            }
            ServerEventV2::PrepareUploadAborted { session_id } => {
                let mut pending = self.pending.lock().unwrap();
                if pending.as_ref().is_some_and(|p| p.session_id == session_id) {
                    *pending = None;
                    let _ = self.net_tx.send(NetworkEvent::Pending(None));
                }
            }
            ServerEventV2::CancelReceived { ip, session_id } => {
                let ours =
                    self.send_session.lock().unwrap().as_deref() == Some(session_id.as_str());
                let from_target = self
                    .send_peer_ip
                    .lock()
                    .unwrap()
                    .is_some_and(|target| target == ip.ip);
                if ours && from_target {
                    self.send_by_peer.store(true, Ordering::Relaxed);
                    if let Some(token) = self.send_cancel.lock().unwrap().clone() {
                        token.cancel();
                    }
                }
            }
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
        _ip: localsend::http::server::PeerIp,
        info: RegisterDtoV2,
        sender_fingerprint: Option<String>,
        files: HashMap<String, FileDto>,
        decision_tx: oneshot::Sender<PrepareUploadDecisionV2>,
    ) {
        // Queued by a server that has since been stopped: the sender is gone.
        if decision_tx.is_closed() {
            return;
        }
        let Some(storage) = self.storage.lock().unwrap().clone() else {
            return;
        };
        let settings = storage.settings();
        // With encryption off the fingerprint is only self-reported.
        let verified = sender_fingerprint.is_some() && settings.encryption;
        let paired = verified
            && sender_fingerprint
                .as_deref()
                .is_some_and(|fingerprint| storage.is_paired(fingerprint));
        let quick_save = match settings.quick_save {
            QuickSaveMode::On => true,
            QuickSaveMode::Paired => paired,
            QuickSaveMode::Off => false,
        };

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

        if quick_save {
            let ids: HashSet<String> = listed.iter().map(|(id, _)| id.clone()).collect();
            // Install the receive state before telling core to start, or the
            // first FileUpload can arrive before there is anywhere to put it.
            *self.receive.lock().unwrap() = Some(ReceiveState {
                session_id: session_id.clone(),
                alias,
                progress: ReceiveProgress {
                    files: listed,
                    ..Default::default()
                },
                started: Instant::now(),
            });
            if decision_tx
                .send(PrepareUploadDecisionV2::Accept(ids))
                .is_ok()
            {
                let _ = self
                    .net_tx
                    .send(NetworkEvent::ReceiveStarted { session_id });
            } else {
                let mut slot = self.receive.lock().unwrap();
                if slot.as_ref().is_some_and(|s| s.session_id == session_id) {
                    *slot = None;
                }
            }
            return;
        }

        *self.receive.lock().unwrap() = None;
        let device_model = info.device_model.clone();
        let device_type = info.device_type;
        let request = PendingRequest {
            session_id,
            alias,
            files: listed,
            size,
            device_model,
            device_type,
            verified,
        };
        *self.pending.lock().unwrap() = Some(request.clone());
        let _ = self
            .net_tx
            .send(NetworkEvent::Pending(Some(request.clone())));

        // Wait for the user's answer; the sender may also give up first.
        let answer = Arc::clone(&self.answer);
        let pending = Arc::clone(&self.pending);
        let net_tx = self.net_tx.clone();
        let receive = Arc::clone(&self.receive);
        let session_for_state = request.session_id.clone();
        let alias_for_state = request.alias.clone();
        let files_for_state = request.files.clone();
        let pairable = if verified {
            sender_fingerprint.clone()
        } else {
            None
        };
        tokio::spawn(async move {
            let decision = loop {
                if decision_tx.is_closed() {
                    break None;
                }
                // Only consume an answer tagged with this session.
                let taken = {
                    let mut slot = answer.lock().unwrap();
                    if slot
                        .as_ref()
                        .is_some_and(|(id, _)| id == &session_for_state)
                    {
                        slot.take().map(|(_, decision)| decision)
                    } else {
                        None
                    }
                };
                if taken.is_some() {
                    break taken;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            };
            // A newer request may already own the pending slot.
            {
                let mut pending = pending.lock().unwrap();
                if pending
                    .as_ref()
                    .is_some_and(|p| p.session_id == session_for_state)
                {
                    *pending = None;
                }
            }
            let Some(decision) = decision else {
                let _ = net_tx.send(NetworkEvent::Pending(None));
                return;
            };
            let Some(plan) = resolve_answer(decision, &files_for_state, verified) else {
                let _ = decision_tx.send(PrepareUploadDecisionV2::Decline);
                let _ = net_tx.send(NetworkEvent::Pending(None));
                return;
            };
            let DecisionPlan { ids, renames, pair } = plan;
            if ids.is_empty() {
                let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(ids));
                let _ = net_tx.send(NetworkEvent::Pending(None));
                return;
            }
            let files_for_state = files_for_state
                .into_iter()
                .filter(|(id, _)| ids.contains(id))
                .map(|(id, mut file)| {
                    if let Some(name) = renames.get(&id) {
                        file.file_name = name.clone();
                    }
                    (id, file)
                })
                .collect::<Vec<(String, FileDto)>>();
            // Install the state before accepting so the first upload finds it.
            *receive.lock().unwrap() = Some(ReceiveState {
                session_id: session_for_state.clone(),
                alias: alias_for_state,
                progress: ReceiveProgress {
                    files: files_for_state,
                    ..Default::default()
                },
                started: Instant::now(),
            });
            if decision_tx
                .send(PrepareUploadDecisionV2::Accept(ids))
                .is_ok()
            {
                if pair && let Some(fingerprint) = pairable {
                    let _ = net_tx.send(NetworkEvent::Paired(fingerprint));
                }
                let _ = net_tx.send(NetworkEvent::Pending(None));
                let _ = net_tx.send(NetworkEvent::ReceiveStarted {
                    session_id: session_for_state,
                });
            } else {
                let mut slot = receive.lock().unwrap();
                if slot
                    .as_ref()
                    .is_some_and(|s| s.session_id == session_for_state)
                {
                    *slot = None;
                }
                let _ = net_tx.send(NetworkEvent::Pending(None));
            }
        });
    }

    fn file_upload(
        &self,
        session_id: String,
        file_id: String,
        file: FileDto,
        target_tx: oneshot::Sender<FileUploadTarget>,
    ) {
        let (path, progress, effective_name) = {
            let mut state = self.receive.lock().unwrap();
            let Some(state) = state.as_mut().filter(|s| s.session_id == session_id) else {
                // Unknown session: dropping the responder fails the request.
                return;
            };
            let effective_name = state
                .progress
                .files
                .iter()
                .find(|(id, _)| id == &file_id)
                .map(|(_, file)| file.file_name.clone())
                .unwrap_or_else(|| file.file_name.clone());
            let destination = self
                .receive_destination
                .lock()
                .unwrap()
                .clone()
                .or_else(|| {
                    self.storage
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(Storage::destination)
                })
                .unwrap_or_else(|| PathBuf::from("."));
            let path = match create_unique(&destination, &effective_name) {
                Ok(path) => path,
                Err(err) => {
                    let _ = self.net_tx.send(NetworkEvent::Log(format!(
                        "Could not create {effective_name}: {err}"
                    )));
                    return;
                }
            };
            let progress = Arc::new(AtomicU64::new(0));
            state
                .progress
                .bytes
                .insert(file_id.clone(), progress.clone());
            (path, progress, effective_name)
        };

        self.in_flight_uploads.fetch_add(1, Ordering::SeqCst);
        let net_tx = self.net_tx.clone();
        let receive = Arc::clone(&self.receive);
        let in_flight = Arc::clone(&self.in_flight_uploads);
        tokio::spawn(async move {
            let result = receive_into(path.clone(), progress, target_tx).await;
            {
                let mut state = receive.lock().unwrap();
                if let Some(state) = state.as_mut().filter(|s| s.session_id == session_id) {
                    match result {
                        Ok(()) => {
                            state.progress.done.insert(file_id, path);
                        }
                        Err(err) => {
                            let _ = net_tx.send(NetworkEvent::Log(format!(
                                "Failed to receive {effective_name}: {err}"
                            )));
                            state.progress.failed.insert(file_id, err);
                        }
                    }
                }
            }
            in_flight.fetch_sub(1, Ordering::SeqCst);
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

/// Splits a peer-supplied path into safe components, keeping the directory
/// structure of folder transfers but never allowing parent traversal or
/// absolute paths.
fn relative_components(file_name: &str) -> Result<Vec<String>, String> {
    if file_name.starts_with('/') || file_name.starts_with('\\') {
        return Err("Path traversal detected".to_string());
    }
    let mut components = Vec::new();
    for part in file_name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("Path traversal detected".to_string());
        }
        if components.is_empty() && part.contains(':') {
            // Windows drive prefix or a URL-style name, not a relative file.
            return Err("Path traversal detected".to_string());
        }
        components.push(filename::sanitize(part, Rules::current()));
    }
    if components.is_empty() {
        components.push(filename::sanitize("", Rules::current()));
    }
    Ok(components)
}

/// Creates the destination file without ever overwriting, like the app does.
/// The peer-supplied name may contain directories for a folder transfer.
pub fn create_unique(dir: &std::path::Path, file_name: &str) -> std::io::Result<PathBuf> {
    let components = relative_components(file_name)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidInput, err))?;
    let (name, parents) = components
        .split_last()
        .expect("relative_components is never empty");
    let parent = parents
        .iter()
        .fold(dir.to_path_buf(), |path, component| path.join(component));
    std::fs::create_dir_all(&parent)?;
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let mut path = parent.join(name);
    let mut i = 0;
    loop {
        match std::fs::File::create_new(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                i += 1;
                path = parent.join(format!("{stem} ({i}){extension}"));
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

fn upload_body(
    content: FileContent,
    progress: impl Fn(u64) + Send + 'static,
) -> localsend::reqwest::Body {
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
    storage: &Storage,
    device: StatefulDevice,
    payload: Payload,
    stop: SendStop,
    send_session: &Arc<std::sync::Mutex<Option<String>>>,
) -> (
    bool,
    Vec<String>,
    Option<(String, DeviceChannel, Result<(), String>)>,
) {
    let mut lines = Vec::new();
    let alias = device.device.alias.clone();
    let mut log = |line: String| lines.push(format!("{alias}: {line}"));

    let channel = device.get_best_channel();
    let http = channel.and_then(|channel| channel.http().cloned());
    let Some(http) = http else {
        log("No address to reach this device".into());
        return (false, lines, None);
    };
    let protocol = http.protocol;
    let expected = match protocol {
        ProtocolType::Https => Some(device.device.fingerprint.clone()),
        ProtocolType::Http => None,
    };
    let client =
        match LsHttpClientV2::try_new(storage.key_pem(), storage.cert_pem(), expected, None) {
            Ok(client) => client,
            Err(err) => {
                log(format!("Could not create the HTTP client: {err}"));
                return (false, lines, None);
            }
        };

    let offered = payload.files.len();
    let is_message = offered == 1 && payload.files.values().all(|file| file.preview.is_some());
    let mut sources = payload.sources;
    let mut files = payload.files;
    if storage.settings().create_checksums {
        for (id, file) in files.iter_mut() {
            let result = match sources.get(id) {
                Some(FileSource::Path(path)) => localsend::crypto::hash::sha256_file_content(
                    FileContent::Path(path.clone()),
                    &stop.token,
                    |_| {},
                )
                .await
                .map_err(|err| err.to_string()),
                Some(FileSource::Bytes(bytes)) => Ok(localsend::crypto::hash::sha256_hex(bytes)),
                None => continue,
            };
            match result {
                Ok(hash) => file.sha256 = Some(hash),
                Err(err) => {
                    log(format!("Could not hash {}: {err}", file.file_name));
                    return (false, lines, None);
                }
            }
        }
    }
    let prepared = client
        .prepare_upload(
            protocol,
            &http.host,
            http.port,
            None,
            PrepareUploadRequestDtoV2 {
                info: payload.info,
                files: files.clone(),
            },
            None,
            stop.token.clone(),
        )
        .await;

    let mut dialed = None;
    if let Some(result) = channel_outcome(&prepared)
        && let Some(channel) = channel.cloned()
    {
        dialed = Some((device.device.fingerprint.clone(), channel, result));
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
            return (true, lines, dialed);
        }
        log("Everything was declined".into());
        return (false, lines, None);
    };

    *send_session.lock().unwrap() = Some(response.session_id.clone());
    let _ = tx.send(NetworkEvent::SendSessionStarted {
        session_id: response.session_id.clone(),
    });
    if response.files.len() < offered {
        log(format!(
            "receiver accepted {} of {offered} files",
            response.files.len()
        ));
    }

    let mut ids: Vec<String> = response
        .files
        .keys()
        .filter(|id| files.contains_key(*id))
        .cloned()
        .collect();
    if ids.len() != response.files.len() {
        log(format!(
            "ignored {} unknown file id(s) from the receiver",
            response.files.len() - ids.len()
        ));
    }
    if ids.is_empty() {
        log("Everything was declined".into());
        return (false, lines, None);
    }
    ids.sort_by_key(|id| files[id].file_name.clone());

    let started = Instant::now();
    let mut sent_files = 0usize;
    let mut sent_bytes = 0u64;
    for file_id in ids {
        let token = response.files[&file_id].clone();
        let Some(file) = files.get(&file_id).cloned() else {
            continue;
        };
        let content = match sources.remove(&file_id) {
            Some(FileSource::Path(path)) => FileContent::Path(path),
            Some(FileSource::Bytes(bytes)) => {
                let (bytes_tx, bytes_rx) = mpsc::channel(1);
                let _ = bytes_tx.try_send(bytes);
                FileContent::Stream(bytes_rx)
            }
            None => {
                log(format!("No content for {}", file.file_name));
                continue;
            }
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
                    let _ = client
                        .cancel(protocol, &http.host, http.port, &response.session_id)
                        .await;
                    log(format!("Cancelled ({sent_files} sent)"));
                }
                return (false, lines, None);
            }
            Err(err) => {
                log(format!("Failed to upload {}: {err}", file.file_name));
                let _ = client
                    .cancel(protocol, &http.host, http.port, &response.session_id)
                    .await;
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
    (true, lines, dialed)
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

/// Builds the render snapshot of a receive session.
pub fn receive_snapshot(state: &ReceiveState, cancelled: bool) -> ReceiveSnapshot {
    let done_paths = state
        .progress
        .files
        .iter()
        .filter_map(|(id, file)| {
            state.progress.done.get(id).map(|path| {
                (
                    file.file_name.clone(),
                    file.file_type.clone(),
                    path.clone(),
                    file.size,
                )
            })
        })
        .collect::<Vec<_>>();
    ReceiveSnapshot {
        session_id: state.session_id.clone(),
        alias: state.alias.clone(),
        files: state
            .progress
            .files
            .iter()
            .map(|(_, file)| (file.file_name.clone(), file.size))
            .collect(),
        total: state.progress.total(),
        transferred: state.progress.transferred(),
        failed: state.progress.failed.len(),
        done_paths,
        cancelled,
    }
}

/// Commands from the GPUI side to the tokio side, which owns the [`Network`].
#[allow(clippy::large_enum_variant)]
pub enum NetCommand {
    Start(Storage),
    /// Port, PIN, encryption and the other server settings are fixed at
    /// start, so any change restarts server and discovery.
    Restart(Storage),
    Answer {
        session_id: Option<String>,
        answer: Answer,
    },
    /// New settings without restarting: favorites, pairing, send mode.
    UpdateStorage(Storage),
    Refresh(Storage),
    CancelReceive,
    /// The UI recorded the finished receive; drop its snapshot.
    FinishReceive(String),
    Send {
        storage: Storage,
        device: StatefulDevice,
        payload: Payload,
    },
    CancelSend,
    /// Switch the web share (restarting the server with it).
    SetWeb(WebChoice),
    /// Answer a web download request.
    AnswerWeb {
        session_id: String,
        accept: bool,
    },
    /// Probe manual addresses (host or #visual-id candidates) for a device.
    DiscoverManual {
        hosts: Vec<String>,
        port: u16,
        https: bool,
    },
    /// Folder for receives of this session; `None` falls back to the setting.
    SetReceiveDestination(Option<PathBuf>),
    StopServer,
    StartServer,
    Shutdown,
}

/// Runs the network on the caller's tokio runtime until `Shutdown` or until
/// every command sender is dropped.
pub async fn run_commands(
    mut rx: mpsc::UnboundedReceiver<NetCommand>,
    tx: mpsc::UnboundedSender<NetworkEvent>,
    shared: Shared,
) {
    let mut network = Network::new(tx, shared);
    let mut current: Option<Storage> = None;
    while let Some(cmd) = rx.recv().await {
        match cmd {
            NetCommand::Start(storage) => {
                if let Err(err) = network.start(&storage).await {
                    network.emit(NetworkEvent::Log(format!("{err:#}")));
                }
                current = Some(storage);
            }
            NetCommand::Restart(storage) => {
                // restart_server recreates discovery and refreshes it.
                if let Err(err) = network.restart_server(&storage).await {
                    network.emit(NetworkEvent::Log(format!("{err:#}")));
                }
                current = Some(storage);
            }
            NetCommand::Answer { session_id, answer } => network.answer(session_id, answer),
            NetCommand::UpdateStorage(storage) => {
                *network.storage.lock().unwrap() = Some(storage.clone());
                network.current = Some(storage.clone());
                current = Some(storage);
            }
            NetCommand::Refresh(storage) => {
                *network.storage.lock().unwrap() = Some(storage.clone());
                network.current = Some(storage.clone());
                network.refresh(
                    &storage.settings().favorites.clone(),
                    storage.settings().port,
                );
                current = Some(storage);
            }
            NetCommand::CancelReceive => network.cancel_receive().await,
            NetCommand::FinishReceive(session_id) => {
                let mut receive = network.shared.receive.lock().unwrap();
                if receive.as_ref().is_some_and(|s| s.session_id == session_id) {
                    *receive = None;
                }
            }
            NetCommand::Send {
                storage,
                device,
                payload,
            } => {
                network.send(storage, device, payload);
            }
            NetCommand::CancelSend => network.cancel_send(),
            NetCommand::SetWeb(choice) => network.set_web(choice).await,
            NetCommand::AnswerWeb { session_id, accept } => {
                network.answer_web(session_id, accept);
            }
            NetCommand::DiscoverManual { hosts, port, https } => {
                network.discover_manual(hosts, port, https).await;
            }
            NetCommand::SetReceiveDestination(destination) => {
                *network.receive_destination.lock().unwrap() = destination;
            }
            NetCommand::StopServer => network.stop_server().await,
            NetCommand::StartServer => {
                if let Some(storage) = current.clone()
                    && let Err(err) = network.start_server(&storage).await
                {
                    network.emit(NetworkEvent::Log(format!("{err:#}")));
                }
            }
            NetCommand::Shutdown => break,
        }
    }
    network.shutdown().await;
}

/// Expands picked files and directories into one offer, like the CLI does:
/// directories keep their root name so receivers can rebuild the tree.
pub fn files_payload(info: RegisterDtoV2, picked: &[PathBuf]) -> (Payload, u64) {
    let mut files: HashMap<String, FileDto> = HashMap::new();
    let mut sources: HashMap<String, FileSource> = HashMap::new();
    let mut total = 0u64;
    for path in picked {
        collect_path(path, &mut files, &mut sources, &mut total);
    }
    (
        Payload {
            info,
            files,
            sources,
        },
        total,
    )
}

fn collect_path(
    path: &Path,
    files: &mut HashMap<String, FileDto>,
    sources: &mut HashMap<String, FileSource>,
    total: &mut u64,
) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    if metadata.is_file() {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unnamed".to_string());
        insert_file(path, name, &metadata, files, sources, total);
        return;
    }
    if !metadata.is_dir() {
        return;
    }
    let Some(root) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|| {
            path.canonicalize()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        })
    else {
        return;
    };
    collect_dir(path, &root, files, sources, total);
}

fn collect_dir(
    dir: &Path,
    prefix: &str,
    files: &mut HashMap<String, FileDto>,
    sources: &mut HashMap<String, FileSource>,
    total: &mut u64,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = format!("{prefix}/{name}");
        if metadata.is_dir() {
            collect_dir(&path, &rel, files, sources, total);
        } else if metadata.is_file() {
            insert_file(&path, rel, &metadata, files, sources, total);
        }
    }
}

fn insert_file(
    path: &Path,
    file_name: String,
    metadata: &std::fs::Metadata,
    files: &mut HashMap<String, FileDto>,
    sources: &mut HashMap<String, FileSource>,
    total: &mut u64,
) {
    let id = uuid::Uuid::new_v4().to_string();
    *total += metadata.len();
    files.insert(
        id.clone(),
        FileDto {
            id: id.clone(),
            file_name,
            size: metadata.len(),
            file_type: mime_guess::from_path(path)
                .first_or_octet_stream()
                .to_string(),
            sha256: None,
            preview: None,
            metadata: FileMetadata::from_fs_metadata(metadata),
        },
    );
    sources.insert(id, FileSource::Path(path.to_path_buf()));
}

/// Builds the offer of a text: a message carried by the preview of a single
/// text file when it fits, a `.txt` file otherwise (like the CLI).
pub fn text_payload(info: RegisterDtoV2, text: &str) -> (Payload, u64) {
    let id = uuid::Uuid::new_v4().to_string();
    let size = text.len() as u64;
    let preview = (size <= MAX_MESSAGE_BYTES as u64).then(|| text.to_string());
    let bytes = Bytes::copy_from_slice(text.as_bytes());
    let file = FileDto {
        id: id.clone(),
        file_name: format!("{id}.txt"),
        size,
        file_type: "text/plain".to_string(),
        sha256: None,
        preview,
        metadata: None,
    };
    (
        Payload {
            info,
            files: HashMap::from([(id.clone(), file)]),
            sources: HashMap::from([(id, FileSource::Bytes(bytes))]),
        },
        size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> FileDto {
        FileDto {
            id: name.to_string(),
            file_name: name.to_string(),
            size,
            file_type: "application/octet-stream".to_string(),
            sha256: None,
            preview: None,
            metadata: None,
        }
    }

    fn offered(names: &[&str]) -> Vec<(String, FileDto)> {
        names
            .iter()
            .map(|name| (name.to_string(), file(name, 1)))
            .collect()
    }

    #[test]
    fn answer_filters_unknown_ids_and_keeps_all_selected_files() {
        let offered = offered(&["a", "b", "c"]);
        let plan = resolve_answer(
            Answer::AcceptRenamed {
                ids: ["a", "b", "unknown"].map(String::from).into(),
                renames: HashMap::from([("a".to_string(), "renamed".to_string())]),
            },
            &offered,
            true,
        )
        .expect("accept");
        assert_eq!(plan.ids, ["a", "b"].map(String::from).into());
        assert_eq!(
            plan.renames,
            HashMap::from([("a".to_string(), "renamed".to_string())])
        );
        assert!(!plan.pair);
    }

    #[test]
    fn empty_answer_is_not_expanded_to_everything() {
        let plan = resolve_answer(Answer::Accept(HashSet::new()), &offered(&["a", "b"]), true)
            .expect("accept");
        assert!(plan.ids.is_empty());
        assert!(!plan.pair);
    }

    #[test]
    fn pairing_requires_a_verified_sender() {
        let answer = Answer::AcceptAndPair {
            ids: ["a"].map(String::from).into(),
            renames: HashMap::new(),
        };
        assert!(
            !resolve_answer(answer, &offered(&["a"]), false)
                .unwrap()
                .pair
        );
        let answer = Answer::AcceptAndPair {
            ids: ["a"].map(String::from).into(),
            renames: HashMap::new(),
        };
        assert!(resolve_answer(answer, &offered(&["a"]), true).unwrap().pair);
        assert!(resolve_answer(Answer::Decline, &offered(&["a"]), true).is_none());
    }

    #[test]
    fn folder_paths_keep_their_directories() {
        assert_eq!(
            relative_components("Photos/2026/picture.jpg").unwrap(),
            vec![
                "Photos".to_string(),
                "2026".to_string(),
                "picture.jpg".to_string()
            ]
        );
        assert_eq!(
            relative_components("Photos\\2026\\picture.jpg").unwrap(),
            vec![
                "Photos".to_string(),
                "2026".to_string(),
                "picture.jpg".to_string()
            ]
        );
        assert_eq!(
            relative_components("./a/./b").unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn path_traversal_and_absolute_names_are_rejected() {
        for name in [
            "../secret",
            "a/../../secret",
            "/etc/passwd",
            "C:\\Windows\\x",
            "\\server\\x",
        ] {
            assert!(relative_components(name).is_err(), "{name} was accepted");
        }
    }

    #[test]
    fn create_unique_creates_nested_dirs_and_never_overwrites() {
        let root =
            std::env::temp_dir().join(format!("localsend-desktop-test-{}", uuid::Uuid::new_v4()));
        let first = create_unique(&root, "trip/day1/photo.jpg").unwrap();
        assert_eq!(first, root.join("trip/day1/photo.jpg"));
        assert!(first.exists());
        let second = create_unique(&root, "trip/day1/photo.jpg").unwrap();
        assert_eq!(second, root.join("trip/day1/photo (1).jpg"));
        assert!(second.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn create_unique_sanitizes_illegal_names() {
        let root =
            std::env::temp_dir().join(format!("localsend-desktop-test-{}", uuid::Uuid::new_v4()));
        let path = create_unique(&root, "bad\u{7f}name.txt").unwrap();
        assert!(
            !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains('\u{7f}')
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn messages_need_one_small_text_file() {
        let mut text = file("id.txt", 4);
        text.file_type = "text/plain".into();
        text.preview = Some("hola".into());
        assert_eq!(
            message_of(&HashMap::from([(text.id.clone(), text.clone())])),
            Some("hola".into())
        );
        let mut image = text.clone();
        image.file_type = "image/png".into();
        assert_eq!(
            message_of(&HashMap::from([(image.id.clone(), image)])),
            None
        );
        let mut large = text;
        large.size = (MAX_MESSAGE_BYTES + 1) as u64;
        assert_eq!(
            message_of(&HashMap::from([(large.id.clone(), large)])),
            None
        );
    }

    #[test]
    fn receive_snapshot_counts_only_accepted_files() {
        let state = ReceiveState {
            session_id: "s".into(),
            alias: "peer".into(),
            started: Instant::now(),
            progress: ReceiveProgress {
                files: offered(&["a", "b"]),
                bytes: HashMap::from([("a".into(), Arc::new(AtomicU64::new(3)))]),
                done: HashMap::from([("a".into(), PathBuf::from("/tmp/a"))]),
                failed: HashMap::new(),
            },
        };
        let snapshot = receive_snapshot(&state, false);
        assert_eq!(snapshot.total, 2);
        assert_eq!(snapshot.transferred, 3);
        assert_eq!(snapshot.done_paths.len(), 1);
        assert_eq!(snapshot.files.len(), 2);
    }

    #[tokio::test]
    async fn receive_into_reports_progress_and_removes_a_failed_file() {
        let root =
            std::env::temp_dir().join(format!("localsend-desktop-test-{}", uuid::Uuid::new_v4()));
        let path = create_unique(&root, "failed.bin").unwrap();
        let progress = Arc::new(AtomicU64::new(0));
        let (target_tx, target_rx) = oneshot::channel();
        let path_for_task = path.clone();
        let task =
            tokio::spawn(async move { receive_into(path_for_task, progress, target_tx).await });
        let FileUploadTarget::Path {
            result_tx,
            progress_tx,
            ..
        } = target_rx.await.unwrap()
        else {
            panic!("expected a path target");
        };
        progress_tx.unwrap().send(4).await.unwrap();
        result_tx.send(Err("checksum mismatch".into())).unwrap();
        assert_eq!(task.await.unwrap(), Err("checksum mismatch".into()));
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn format_bytes_uses_decimal_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1000), "1.0 kB");
        assert_eq!(format_bytes(1_500_000), "1.5 MB");
    }
}
