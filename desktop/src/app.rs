//! Application state: settings, the HTTP server, discovery and the device list.
//!
//! Everything here talks to the `localsend` core crate (packages/core), the same
//! crate the Flutter app and the CLI use, so this build is indistinguishable on
//! the wire from the Flutter frontend.

use std::net::Ipv4Addr;
use std::time::Duration;

use gpui::{App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, WeakEntity};
use localsend::discovery::{self, DiscoveryConfig, DiscoveryEvent, DiscoveryHandle};
use localsend::http::server::internal::InternalEvent;
use localsend::http::server::v2::{PrepareUploadDecisionV2, ServerEventV2};
use localsend::http::server::web::WebConfig;
use localsend::http::server::internal::InternalConfig;
use localsend::http::server::{self, ServerConfigV2, TlsConfig};
use localsend::model::discovery::{DeviceType, ProtocolType, PROTOCOL_VERSION_V2};
use localsend::multicast::{self, MulticastDevice};
use tokio::sync::{mpsc, oneshot};

use crate::storage::{self as storage_file, Settings, Storage};

/// A peer as the Send tab lists it.
#[derive(Clone, Debug)]
pub struct Peer {
    pub alias: String,
    pub fingerprint: String,
    pub host: String,
    pub port: u16,
    pub protocol: ProtocolType,
    pub confirmed: bool,
}

/// A transfer another device offered and the user has not answered yet.
#[derive(Clone, Debug)]
pub struct IncomingTransfer {
    pub session_id: String,
    pub sender: String,
    pub files: Vec<(String, u64)>,
}

/// Everything the views read.
pub struct AppState {
    pub storage: Storage,
    pub running: bool,
    pub incoming: Option<IncomingTransfer>,
    pub peers: Vec<Peer>,
    pub local_ips: Vec<String>,
    pub port: u16,
    pub error: Option<String>,
    server_stop: Option<oneshot::Sender<()>>,
}

impl EventEmitter<()> for AppState {}

impl AppState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let storage = match Storage::load() {
            Ok(storage) => storage,
            Err(err) => {
                eprintln!("Could not load the settings: {err:#}");
                storage_file::fallback()
            }
        };
        let mut state = Self {
            storage,
            running: false,
            incoming: None,
            peers: Vec::new(),
            local_ips: Vec::new(),
            port: 0,
            error: None,
            server_stop: None,
        };
        state.start(cx);
        state
    }

    /// Binds the HTTP server and starts discovery.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.running || self.server_stop.is_some() {
            return;
        }

        let (server_stop, server_stop_rx) = oneshot::channel();
        let (discovery_stop, discovery_stop_rx) = oneshot::channel();
        let (server_tx, mut server_rx) = mpsc::channel::<ServerEventV2>(32);
        let (discovery_tx, mut discovery_rx) = mpsc::channel::<DiscoveryEvent>(64);
        let (internal_tx, mut internal_rx) = mpsc::channel::<InternalEvent>(4);

        let settings = self.storage.settings().clone();
        let tls: Option<TlsConfig> = if settings.encryption {
            Some(self.storage.pinned())
        } else {
            None
        };
        let config = ServerConfigV2 {
            pin: settings.pin.clone(),
            verify_checksums: settings.verify_checksums,
            event_tx: server_tx,
        };
        let internal = InternalConfig {
            show_token: uuid::Uuid::new_v4().to_string(),
            event_tx: internal_tx,
        };
        let info = self.storage.client_info();
        let identity = self.storage.identity();
        let device = self.storage.multicast_device();
        let requested_port = settings.port;
        let cert_ok = settings.encryption;

        self.server_stop = Some(server_stop);

        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let started = server::start_with_port(
                requested_port,
                tls,
                info,
                Some(internal),
                Some(config),
                WebConfig::default(),
                server_stop_rx,
            )
            .await;

            let handle = match started {
                Ok(handle) => handle,
                Err(err) => {
                    let message = format!("{err:#}");
                    let _ = this.update(cx, |state, cx| {
                        state.error = Some(message);
                        state.server_stop = None;
                        cx.notify();
                    });
                    return;
                }
            };

            let local_ips: Vec<String> = handle.local_addresses().iter().map(|a| a.ip().to_string()).collect();
            let port = handle.port();

            let discovery_config = DiscoveryConfig {
                group: multicast::DEFAULT_MULTICAST_GROUP,
                group_v6: Some(multicast::DEFAULT_MULTICAST_GROUP_V6),
                port: multicast::DEFAULT_PORT,
                interface_filter: Default::default(),
                device: MulticastDevice {
                    port,
                    protocol: if cert_ok { ProtocolType::Https } else { ProtocolType::Http },
                    ..device
                },
                identity,
                timeout: Duration::from_millis(700),
                event_tx: Some(discovery_tx),
            };
            let discovery: DiscoveryHandle = discovery::start(discovery_config, discovery_stop_rx).await;
            discovery.announce().await;

            let _ = this.update(cx, |state, cx| {
                state.running = true;
                state.port = port;
                state.local_ips = local_ips;
                cx.notify();
            });

            loop {
                tokio::select! {
                    Some(event) = server_rx.recv() => {
                        let _ = this.update(cx, |state, cx| {
                            state.on_server_event(event);
                            cx.notify();
                        });
                    }
                    Some(event) = discovery_rx.recv() => {
                        let _ = this.update(cx, |state, cx| {
                            state.on_discovery_event(event);
                            cx.notify();
                        });
                    }
                    Some(_event) = internal_rx.recv() => {}
                    else => break,
                }
            }

            let _ = discovery.wait_stopped().await;
            let _ = handle.wait_stopped().await;
        })
        .detach();

        let _ = Ipv4Addr::UNSPECIFIED;
    }

    fn on_server_event(&mut self, event: ServerEventV2) {
        match event {
            ServerEventV2::Register { ip, info } => {
                self.upsert_peer(&info.alias, &info.fingerprint, &ip.to_string(), info.port, info.protocol, true);
            }
            ServerEventV2::PrepareUpload {
                session_id,
                info,
                files,
                decision_tx,
                ip,
                ..
            } => {
                self.upsert_peer(&info.alias, &info.fingerprint, &ip.to_string(), info.port, info.protocol, true);
                let accepted = PrepareUploadDecisionV2::Accept(files.keys().cloned().collect());
                let _ = decision_tx.send(accepted);
                self.incoming = Some(IncomingTransfer {
                    session_id,
                    sender: info.alias,
                    files: files.values().map(|file| (file.file_name.clone(), file.size)).collect(),
                });
            }
            ServerEventV2::PrepareUploadAborted { .. } | ServerEventV2::SessionEnd { .. } => {
                self.incoming = None;
            }
            _ => {}
        }
    }

    fn on_discovery_event(&mut self, event: DiscoveryEvent) {
        match event {
            DiscoveryEvent::Discovered { device } | DiscoveryEvent::Updated { device } => {
                if let Some(channel) = device.channel.http() {
                    self.upsert_peer(&device.alias, &device.fingerprint, &channel.host, channel.port, channel.protocol, true);
                }
            }
            DiscoveryEvent::Unreachable { device, .. } => {
                if let Some(channel) = device.channel.http() {
                    self.upsert_peer(&device.alias, &device.fingerprint, &channel.host, channel.port, channel.protocol, false);
                }
            }
            DiscoveryEvent::MulticastFailed => {
                self.error = Some("Multicast discovery stopped; restart the app to rebind it.".into());
            }
            _ => {}
        }
    }

    fn upsert_peer(&mut self, alias: &str, fingerprint: &str, host: &str, port: u16, protocol: ProtocolType, confirmed: bool) {
        if let Some(peer) = self.peers.iter_mut().find(|peer| peer.fingerprint.eq_ignore_ascii_case(fingerprint)) {
            peer.alias = alias.to_string();
            peer.host = host.to_string();
            peer.port = port;
            peer.protocol = protocol;
            peer.confirmed |= confirmed;
            return;
        }
        self.peers.push(Peer {
            alias: alias.to_string(),
            fingerprint: fingerprint.to_string(),
            host: host.to_string(),
            port,
            protocol,
            confirmed,
        });
    }

    /// The alias the Receive tab shows.
    pub fn alias(&self) -> String {
        self.storage.alias()
    }

    pub fn patch_settings(&mut self, patch: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        patch(self.storage.settings_mut());
        self.storage.save();
        cx.notify();
    }
}

/// The shared handle the views read.
pub type State = Entity<AppState>;

/// Creates the state entity for the root view.
pub fn start(cx: &mut gpui::App) -> State {
    cx.new(AppState::new)
}