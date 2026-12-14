//! Application state: the settings plus everything the views render.
//!
//! All networking runs on a dedicated tokio runtime owned by
//! [`crate::network::run_commands`]: the core crate spawns tokio tasks
//! internally, which the GPUI executor cannot do. The two sides meet in two
//! channels: [`NetCommand`]s go to the network, [`NetworkEvent`]s come back.
//! The snapshots the views render (devices, pending request, receive state)
//! live in [`Shared`] and are copied here on every event and tick.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, EventEmitter, PathPromptOptions};
use tokio::sync::mpsc;

use crate::network::{
    Answer, Device, NetCommand, NetworkEvent, Payload, PendingRequest, ReceiveSnapshot,
    SendSnapshot, Shared, WebChoice, WebPending, files_payload, receive_snapshot, run_commands,
    text_payload,
};
use crate::storage::{Favorite, Settings, Storage};
use crate::text_field::TextField;

/// The tokio runtime all networking runs on. Created once; GPUI tasks must
/// never poll a core future directly, because the core spawns tokio tasks.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

/// The web share as the UI sees it (the network owns the real choice).
#[derive(Clone, Default)]
pub enum WebModeUi {
    #[default]
    Disabled,
    Upload {
        pin: Option<String>,
    },
    /// (file name, size) per offered file.
    Download {
        files: Vec<(String, String, u64)>,
    },
}

/// Everything the views read.
pub struct AppState {
    pub storage: Storage,
    pub running: bool,
    pub port: u16,
    pub local_ips: Vec<String>,
    pub devices: Vec<Device>,
    pub pending: Option<PendingRequest>,
    pub receive: Option<ReceiveSnapshot>,
    pub sending: Option<SendSnapshot>,
    /// The last message request: (sender alias, text).
    pub last_message: Option<(String, String)>,
    pub selected: Vec<PathBuf>,
    pub selected_bytes: u64,
    /// Recent log lines, newest last, capped.
    pub log: Vec<String>,
    pub error: Option<String>,
    pub scanning: bool,
    pub text_field: TextField,
    /// Settings form fields (created once, applied on demand).
    pub alias_field: TextField,
    pub port_field: TextField,
    pub pin_field: TextField,
    pub multicast_field: TextField,
    pub device_model_field: TextField,
    pub timeout_field: TextField,
    pub rename_field: TextField,
    pub manual_field: TextField,
    pub manual_port_field: TextField,
    pub pattern_field: TextField,
    /// Whether the Receive tab info box is shown.
    pub show_info: bool,
    /// One-off notice shown on the Receive tab (e.g. cancelled by the sender).
    pub notice: Option<String>,
    /// Browser download requests for the web share.
    pub web_pending: Vec<WebPending>,
    pub web_mode: WebModeUi,
    /// PIN for the web share when required.
    pub web_pin: Option<String>,
    /// Device found by a manual-address probe.
    pub manual_device: Option<Device>,
    /// Files chosen for the pending receive; `None` until the first prompt.
    pub receive_selection: Option<HashSet<String>>,
    /// Renames for the pending receive, by file id.
    pub receive_renames: HashMap<String, String>,
    /// File id currently being renamed, if any.
    pub editing_file: Option<String>,
    /// Folder chosen for the pending receive session.
    pub receive_destination: Option<PathBuf>,
    tracked_pending: Option<String>,
    /// Multiple-mode send queue: targets waiting after the current send.
    pub send_queue: Vec<Device>,
    queue_paths: Vec<PathBuf>,
    /// Two-step confirmation for clearing the history.
    pub confirm_clear_history: bool,
    /// Verify page: show the fingerprint as text instead of icons.
    pub verify_text_mode: bool,

    cmd_tx: mpsc::UnboundedSender<NetCommand>,
    shared: Shared,
    receive_cancelled: bool,
}

impl EventEmitter<()> for AppState {}

impl AppState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let storage = match Storage::load() {
            Ok(storage) => storage,
            Err(err) => {
                eprintln!("Could not load the settings: {err:#}");
                crate::storage::fallback()
            }
        };
        let text_field = TextField::new(cx, "Message", String::new());
        let initial = storage.settings().clone();
        let alias_field =
            TextField::new(cx, "Device name", initial.alias.clone().unwrap_or_default());
        let port_field = TextField::new(cx, "Port", initial.port.to_string());
        let pin_field = TextField::new(cx, "PIN", initial.pin.clone().unwrap_or_default());
        let mut pin_field = pin_field;
        pin_field.obscure = true;
        let multicast_field = TextField::new(
            cx,
            "Multicast group",
            initial.multicast_group.clone().unwrap_or_default(),
        );
        let device_model_field = TextField::new(
            cx,
            "Device model",
            initial.device_model.clone().unwrap_or_default(),
        );
        let timeout_field =
            TextField::new(cx, "Timeout (ms)", initial.discovery_timeout_ms.to_string());
        let rename_field = TextField::new(cx, "File name", String::new());
        let manual_field = TextField::new(cx, "IP address or #id", String::new());
        let manual_port_field = TextField::new(cx, "Port", "53317".into());
        let pattern_field = TextField::new(cx, "192.168.1.*", String::new());

        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<NetworkEvent>();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<NetCommand>();
        let shared = Shared::default();
        runtime().spawn(run_commands(cmd_rx, event_tx, shared.clone()));
        let _ = cmd_tx.send(NetCommand::Start(storage.clone()));

        let state = Self {
            storage,
            running: false,
            port: 0,
            local_ips: Vec::new(),
            devices: Vec::new(),
            pending: None,
            receive: None,
            sending: None,
            last_message: None,
            selected: Vec::new(),
            selected_bytes: 0,
            log: Vec::new(),
            error: None,
            scanning: true,
            text_field,
            alias_field,
            port_field,
            pin_field,
            multicast_field,
            device_model_field,
            timeout_field,
            rename_field,
            manual_field,
            manual_port_field,
            pattern_field,
            show_info: false,
            notice: None,
            web_pending: Vec::new(),
            web_mode: WebModeUi::Disabled,
            web_pin: None,
            manual_device: None,
            receive_selection: None,
            receive_renames: HashMap::new(),
            editing_file: None,
            receive_destination: None,
            tracked_pending: None,
            send_queue: Vec::new(),
            queue_paths: Vec::new(),
            confirm_clear_history: false,
            verify_text_mode: false,
            cmd_tx,
            shared,
            receive_cancelled: false,
        };

        // Drain network events and refresh the shared snapshots at 5 Hz.
        cx.spawn(async move |this, cx| {
            loop {
                let mut drained = false;
                while let Ok(event) = event_rx.try_recv() {
                    drained = true;
                    let _ = this.update(cx, |state, cx| {
                        state.on_network_event(event);
                        cx.notify();
                    });
                }
                let alive = this
                    .update(cx, |state, cx| {
                        state.refresh_snapshots();
                        // Always re-render: the tick also carries progress
                        // and text edits, which notify other entities.
                        let _ = drained;
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
            }
        })
        .detach();

        state
    }

    fn send_cmd(&self, cmd: NetCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    fn refresh_snapshots(&mut self) {
        self.devices = self.shared.devices.lock().unwrap().clone();
        self.web_pending = self.shared.web_pending.lock().unwrap().clone();
        self.pending = self.shared.pending.lock().unwrap().clone();
        if let Some(pending) = &self.pending {
            if self.tracked_pending.as_deref() != Some(pending.session_id.as_str()) {
                self.tracked_pending = Some(pending.session_id.clone());
                self.receive_selection =
                    Some(pending.files.iter().map(|(id, _)| id.clone()).collect());
                self.receive_renames.clear();
                self.editing_file = None;
            }
        } else {
            self.tracked_pending = None;
            self.receive_selection = None;
            self.receive_renames.clear();
            self.editing_file = None;
            if self.receive_destination.is_some() {
                self.receive_destination = None;
                self.send_cmd(NetCommand::SetReceiveDestination(None));
            }
        }
        self.receive = self
            .shared
            .receive
            .lock()
            .unwrap()
            .as_ref()
            .map(|state| receive_snapshot(state, self.receive_cancelled));
    }

    fn log_line(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > 200 {
            let excess = self.log.len() - 200;
            self.log.drain(..excess);
        }
    }

    fn on_network_event(&mut self, event: NetworkEvent) {
        match event {
            NetworkEvent::Devices => self.refresh_snapshots(),
            NetworkEvent::DiscoveryFinished => self.scanning = false,
            NetworkEvent::Receiving {
                running,
                port,
                local_ips,
            } => {
                self.running = running;
                if running {
                    self.port = port;
                    self.local_ips = local_ips;
                    self.error = None;
                }
            }
            NetworkEvent::Pending(pending) => {
                self.pending = pending;
                self.refresh_snapshots();
            }
            NetworkEvent::ReceiveStarted { .. } | NetworkEvent::ReceiveProgress => {
                self.refresh_snapshots();
            }
            NetworkEvent::ReceiveEnded {
                session_id,
                cancelled,
            } => {
                if cancelled {
                    self.notice = Some("The sender cancelled the transfer".into());
                }
                self.receive_cancelled = cancelled;
                self.refresh_snapshots();
                self.remember_receive(&session_id);
                self.send_cmd(NetCommand::FinishReceive(session_id));
                self.receive = None;
                self.receive_cancelled = false;
            }
            NetworkEvent::Paired(fingerprint) => {
                // Pairing is persisted here, on the app's own storage.
                self.storage.add_paired(&fingerprint);
            }
            NetworkEvent::ManualDevice(device) => {
                self.manual_device = Some(device);
            }
            NetworkEvent::Message { alias, text } => {
                self.log_line(format!("{alias}: {text}"));
                self.last_message = Some((alias, text));
            }
            NetworkEvent::SendSessionStarted { .. } => {}
            NetworkEvent::SendProgress(sent) => {
                if let Some(sending) = &mut self.sending {
                    sending.sent = sent;
                }
            }
            NetworkEvent::SendEnded { success, lines } => {
                self.sending = None;
                self.send_next_queued();
                for line in lines {
                    self.log_line(line);
                }
                if !success {
                    self.log_line("Send failed".into());
                }
            }
            NetworkEvent::Log(line) => {
                if let Some(rest) = line.strip_prefix("Server stopped") {
                    self.error = Some(format!("Server stopped{rest}"));
                    self.running = false;
                } else {
                    self.log_line(line);
                }
            }
        }
    }

    /// Copies a finished receive into the history (if enabled), from the
    /// snapshot the loop still holds for this session.
    fn remember_receive(&mut self, session_id: &str) {
        if !self.storage.settings().save_to_history {
            return;
        }
        let Some(snapshot) = &self.receive else {
            return;
        };
        if snapshot.session_id != session_id || snapshot.cancelled {
            return;
        }
        let entries = snapshot
            .done_paths
            .iter()
            .map(
                |(file_name, file_type, path, file_size)| crate::storage::HistoryEntry {
                    file_name: file_name.clone(),
                    file_type: file_type.clone(),
                    path: path.display().to_string(),
                    file_size: *file_size,
                    sender_alias: snapshot.alias.clone(),
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or_default(),
                },
            )
            .collect::<Vec<_>>();
        if !entries.is_empty() {
            self.storage.push_history(entries);
        }
    }

    /// The alias the Receive tab shows.
    pub fn alias(&self) -> String {
        self.storage.alias()
    }

    // ---- user actions ----------------------------------------------------

    /// Answers the pending request. `Answer::Accept` with no ids accepts
    /// everything offered.
    pub fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.pending = None;
        self.send_cmd(NetCommand::Answer(answer));
        cx.notify();
    }

    pub fn cancel_receive(&mut self, cx: &mut Context<Self>) {
        self.send_cmd(NetCommand::CancelReceive);
        cx.notify();
    }

    pub fn cancel_send(&mut self, cx: &mut Context<Self>) {
        self.send_cmd(NetCommand::CancelSend);
        cx.notify();
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        self.scanning = true;
        self.send_cmd(NetCommand::Refresh);
        cx.notify();
    }

    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        self.pick_paths(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some("Select files".into()),
            },
            cx,
        );
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        self.pick_paths(
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: true,
                prompt: Some("Select folder".into()),
            },
            cx,
        );
    }

    fn pick_paths(&mut self, options: PathPromptOptions, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |state, cx| {
                    for path in paths {
                        if !state.selected.contains(&path) {
                            state.selected.push(path);
                        }
                    }
                    state.recalc_selected();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn recalc_selected(&mut self) {
        self.selected_bytes = self.selected.iter().map(tree_size).sum();
    }

    pub fn clear_selected(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.selected_bytes = 0;
        cx.notify();
    }

    /// Sends the selected files and folders to `device`.
    pub fn send_to(&mut self, device: Device, cx: &mut Context<Self>) {
        if !device.stateful.confirmed {
            // Announcements are unauthenticated: an unconfirmed device is
            // never offered as a transfer target.
            self.log_line(format!("{} has not answered yet", device.alias));
            cx.notify();
            return;
        }
        if self.storage.settings().send_mode == crate::storage::SendMode::Multiple {
            self.toggle_queued(device, cx);
            return;
        }
        if self.selected.is_empty() {
            self.log_line("Select files first".into());
            cx.notify();
            return;
        }
        if self.sending.is_some() {
            self.log_line("A send is already in progress".into());
            cx.notify();
            return;
        }
        let (payload, total) = files_payload(self.storage.register_dto(), &self.selected);
        if payload.files.is_empty() {
            self.log_line("Nothing to send".into());
            cx.notify();
            return;
        }
        self.sending = Some(SendSnapshot {
            alias: device.alias.clone(),
            sent: 0,
            total,
        });
        self.send_cmd(NetCommand::Send {
            storage: self.storage.clone(),
            device: device.stateful,
            payload,
        });
        cx.notify();
    }

    /// Sends the message text to `device` (as a message when it fits).
    pub fn send_text_to(&mut self, device: Device, cx: &mut Context<Self>) {
        if !device.stateful.confirmed {
            self.log_line(format!("{} has not answered yet", device.alias));
            cx.notify();
            return;
        }
        let text = self.text_field.value(cx);
        if text.trim().is_empty() {
            self.log_line("Type a message first".into());
            cx.notify();
            return;
        }
        if self.sending.is_some() {
            self.log_line("A send is already in progress".into());
            cx.notify();
            return;
        }
        let (payload, total): (Payload, u64) = text_payload(self.storage.register_dto(), &text);
        self.sending = Some(SendSnapshot {
            alias: device.alias.clone(),
            sent: 0,
            total,
        });
        self.send_cmd(NetCommand::Send {
            storage: self.storage.clone(),
            device: device.stateful,
            payload,
        });
        cx.notify();
    }

    pub fn pick_destination(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save received files to".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |state, cx| {
                    state.patch_settings(|s| s.destination = Some(path), cx);
                });
            }
        })
        .detach();
    }

    pub fn clear_destination(&mut self, cx: &mut Context<Self>) {
        self.patch_settings(|s| s.destination = None, cx);
    }

    /// Applies a settings change and persists it. Only fields fixed at
    /// server/discovery start (port, PIN, encryption, alias, ...) restart
    /// the network with the new snapshot; the rest are read live by the app.
    pub fn patch_settings(&mut self, patch: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let before = self.storage.settings().clone();
        patch(self.storage.settings_mut());
        self.storage.save();
        let after = self.storage.settings();
        let restart = before.port != after.port
            || before.pin != after.pin
            || before.encryption != after.encryption
            || before.multicast_group != after.multicast_group
            || before.verify_checksums != after.verify_checksums
            || before.quick_save != after.quick_save
            || before.destination != after.destination
            || before.network_whitelist != after.network_whitelist
            || before.network_blacklist != after.network_blacklist
            || before.device_model != after.device_model
            || before.discovery_timeout_ms != after.discovery_timeout_ms
            || before.share_via_link_auto_accept != after.share_via_link_auto_accept
            || before.alias != after.alias;
        if restart {
            self.send_cmd(NetCommand::Restart(self.storage.clone()));
            self.pending = None;
        }
        cx.notify();
    }

    /// Accepts every file of the pending request.

    // ---- pages and misc actions -----------------------------------------

    pub fn toggle_info(&mut self, cx: &mut Context<Self>) {
        self.show_info = !self.show_info;
        cx.notify();
    }

    pub fn clear_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    pub fn clear_message(&mut self, cx: &mut Context<Self>) {
        self.last_message = None;
        cx.notify();
    }

    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            if !self.selected.contains(&path) {
                self.selected.push(path);
            }
        }
        self.recalc_selected();
        cx.notify();
    }

    pub fn remove_selected(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        self.selected.retain(|p| p != path);
        self.recalc_selected();
        cx.notify();
    }

    pub fn open_path(&self, path: &std::path::Path) {
        open_with_system(path);
    }

    pub fn paste_into_message(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard()
            && let Some(text) = item.text()
        {
            self.text_field.set(text, cx);
        }
        cx.notify();
    }

    pub fn copy_text(&self, text: &str) {
        // `cx` is not available here; views call `copy_to_clipboard` instead.
        let _ = text;
    }

    // ---- favorites and history ------------------------------------------

    pub fn toggle_favorite(&mut self, device: &Device, cx: &mut Context<Self>) {
        if self.storage.is_favorite(&device.fingerprint) {
            self.storage.remove_favorite(&device.fingerprint);
            self.log_line(format!("Removed {} from favorites", device.alias));
        } else {
            self.storage.add_favorite(Favorite {
                fingerprint: device.fingerprint.clone(),
                alias: device.alias.clone(),
                ip: Some(device.address.clone()).filter(|a| !a.is_empty()),
                port: device.port,
                https: device.https,
            });
            self.log_line(format!("Added {} to favorites", device.alias));
        }
        cx.notify();
    }

    pub fn remove_favorite(&mut self, fingerprint: &str, cx: &mut Context<Self>) {
        self.storage.remove_favorite(fingerprint);
        self.send_cmd(NetCommand::Refresh);
        cx.notify();
    }

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.storage.clear_history();
        cx.notify();
    }

    pub fn remove_history_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        self.storage.remove_history_entry(index);
        cx.notify();
    }

    // ---- manual address ---------------------------------------------------

    pub fn discover_manual(&mut self, cx: &mut Context<Self>) {
        let raw = self.manual_field.value(cx).trim().to_string();
        let port: u16 = self
            .manual_port_field
            .value(cx)
            .trim()
            .parse()
            .unwrap_or_else(|_| self.storage.settings().port);
        if raw.is_empty() {
            self.log_line("Enter an IP address or #id first".into());
            cx.notify();
            return;
        }
        let hosts = manual_hosts(&raw, &self.local_ips);
        self.manual_device = None;
        self.log_line(format!("Probing {raw}…"));
        self.send_cmd(NetCommand::DiscoverManual {
            hosts,
            port,
            https: self.storage.settings().encryption,
        });
        cx.notify();
    }

    // ---- web share ----------------------------------------------------------

    pub fn start_web_upload(&mut self, cx: &mut Context<Self>) {
        let pin = self.web_pin.clone();
        self.web_mode = WebModeUi::Upload { pin: pin.clone() };
        self.send_cmd(NetCommand::SetWeb(WebChoice::Upload { pin }));
        cx.notify();
    }

    pub fn start_web_download(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.log_line("Select files to share by link first".into());
            cx.notify();
            return;
        }
        let (payload, _total) = files_payload(self.storage.register_dto(), &self.selected);
        self.web_mode = WebModeUi::Download {
            files: payload
                .files
                .values()
                .map(|file| (file.file_name.clone(), file.file_type.clone(), file.size))
                .collect(),
        };
        self.send_cmd(NetCommand::SetWeb(WebChoice::Download {
            files: payload.files,
            sources: payload.sources,
            pin: self.web_pin.clone(),
        }));
        cx.notify();
    }

    pub fn clear_web(&mut self, cx: &mut Context<Self>) {
        self.web_mode = WebModeUi::Disabled;
        self.send_cmd(NetCommand::SetWeb(WebChoice::Disabled));
        cx.notify();
    }

    pub fn answer_web(&mut self, session_id: String, accept: bool, cx: &mut Context<Self>) {
        self.send_cmd(NetCommand::AnswerWeb { session_id, accept });
        cx.notify();
    }

    pub fn generate_web_pin(&mut self, cx: &mut Context<Self>) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        self.web_pin = Some(format!("{:06}", nanos % 1_000_000));
        cx.notify();
    }

    pub fn set_web_pin(&mut self, pin: Option<String>, cx: &mut Context<Self>) {
        self.web_pin = pin;
        // Re-apply the current web mode with the new PIN.
        match &self.web_mode {
            WebModeUi::Upload { .. } => self.start_web_upload(cx),
            WebModeUi::Download { .. } => self.start_web_download(cx),
            WebModeUi::Disabled => cx.notify(),
        }
    }

    // ---- server controls ------------------------------------------------------

    pub fn stop_server(&mut self, cx: &mut Context<Self>) {
        self.send_cmd(NetCommand::StopServer);
        cx.notify();
    }

    pub fn start_server_cmd(&mut self, cx: &mut Context<Self>) {
        self.send_cmd(NetCommand::StartServer);
        cx.notify();
    }

    // ---- settings fields --------------------------------------------------------

    pub fn apply_alias(&mut self, cx: &mut Context<Self>) {
        let value = self.alias_field.value(cx);
        let trimmed = value.trim().to_string();
        self.patch_settings(
            |s| {
                s.alias = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            },
            cx,
        );
    }

    pub fn randomize_alias(&mut self, cx: &mut Context<Self>) {
        let name = crate::storage::random_alias();
        self.alias_field.set(name.clone(), cx);
        self.patch_settings(|s| s.alias = Some(name), cx);
    }

    pub fn system_alias(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = system_host_name() {
            self.alias_field.set(name.clone(), cx);
            self.patch_settings(|s| s.alias = Some(name), cx);
        }
    }

    pub fn apply_port(&mut self, cx: &mut Context<Self>) {
        match self.port_field.value(cx).trim().parse::<u16>() {
            Ok(port) if port > 0 => self.patch_settings(|s| s.port = port, cx),
            _ => {
                self.log_line("Port must be between 1 and 65535".into());
                cx.notify();
            }
        }
    }

    pub fn apply_pin(&mut self, cx: &mut Context<Self>) {
        let value = self.pin_field.value(cx);
        let trimmed = value.trim().to_string();
        self.patch_settings(
            |s| {
                s.pin = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            },
            cx,
        );
    }

    pub fn apply_multicast(&mut self, cx: &mut Context<Self>) {
        let value = self.multicast_field.value(cx);
        let trimmed = value.trim().to_string();
        self.patch_settings(
            |s| {
                s.multicast_group = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            },
            cx,
        );
    }

    pub fn apply_device_model(&mut self, cx: &mut Context<Self>) {
        let value = self.device_model_field.value(cx);
        let trimmed = value.trim().to_string();
        self.patch_settings(
            |s| {
                s.device_model = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            },
            cx,
        );
    }

    pub fn apply_timeout(&mut self, cx: &mut Context<Self>) {
        match self.timeout_field.value(cx).trim().parse::<u64>() {
            Ok(ms) if ms >= 50 => self.patch_settings(|s| s.discovery_timeout_ms = ms, cx),
            _ => {
                self.log_line("Timeout must be at least 50 ms".into());
                cx.notify();
            }
        }
    }

    pub fn add_network_pattern(&mut self, whitelist: bool, cx: &mut Context<Self>) {
        let pattern = self.pattern_field.value(cx).trim().to_string();
        if pattern.is_empty() {
            cx.notify();
            return;
        }
        self.pattern_field.set(String::new(), cx);
        self.patch_settings(
            |s| {
                let list = if whitelist {
                    &mut s.network_whitelist
                } else {
                    &mut s.network_blacklist
                };
                if !list.contains(&pattern) {
                    list.push(pattern);
                }
            },
            cx,
        );
    }

    pub fn remove_network_pattern(
        &mut self,
        whitelist: bool,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.patch_settings(
            |s| {
                let list = if whitelist {
                    &mut s.network_whitelist
                } else {
                    &mut s.network_blacklist
                };
                if index < list.len() {
                    list.remove(index);
                }
            },
            cx,
        );
    }

    // ---- pending receive selection --------------------------------------------

    pub fn toggle_receive_file(&mut self, id: &str, cx: &mut Context<Self>) {
        let selection = self.receive_selection.get_or_insert_with(HashSet::new);
        if !selection.remove(id) {
            selection.insert(id.to_string());
        }
        cx.notify();
    }

    pub fn set_all_receive(&mut self, all: bool, cx: &mut Context<Self>) {
        if let Some(pending) = &self.pending {
            self.receive_selection = Some(if all {
                pending.files.iter().map(|(id, _)| id.clone()).collect()
            } else {
                HashSet::new()
            });
        }
        cx.notify();
    }

    pub fn start_rename(&mut self, id: &str, current: &str, cx: &mut Context<Self>) {
        self.editing_file = Some(id.to_string());
        self.rename_field.set(current.to_string(), cx);
        cx.notify();
    }

    pub fn apply_rename(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_file.take() else {
            cx.notify();
            return;
        };
        let name = self.rename_field.value(cx).trim().to_string();
        if !name.is_empty() && !name.contains('/') && !name.contains('\\') {
            self.receive_renames.insert(id, name);
        }
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.editing_file = None;
        cx.notify();
    }

    /// Accepts the selected files, with their renames when any.
    pub fn accept_selected(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        let selected = self
            .receive_selection
            .clone()
            .unwrap_or_else(|| pending.files.iter().map(|(id, _)| id.clone()).collect());
        let answer = if self.receive_renames.is_empty() {
            Answer::Accept(selected)
        } else {
            Answer::AcceptRenamed(
                self.receive_renames
                    .iter()
                    .filter(|(id, _)| selected.contains(*id))
                    .map(|(id, name)| (id.clone(), name.clone()))
                    .collect(),
            )
        };
        self.answer(answer, cx);
    }

    pub fn pick_receive_destination(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save received files to".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |state, cx| {
                    state.receive_destination = Some(path.clone());
                    state.send_cmd(NetCommand::SetReceiveDestination(Some(path)));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // ---- multiple-mode queue -----------------------------------------------------

    pub fn toggle_queued(&mut self, device: Device, cx: &mut Context<Self>) {
        if self
            .send_queue
            .iter()
            .any(|d| d.fingerprint == device.fingerprint)
        {
            self.send_queue
                .retain(|d| d.fingerprint != device.fingerprint);
        } else {
            self.send_queue.push(device);
        }
        cx.notify();
    }

    pub fn start_queue_send(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.log_line("Select files first".into());
            cx.notify();
            return;
        }
        self.queue_paths = self.selected.clone();
        self.send_next_queued();
        cx.notify();
    }

    fn send_next_queued(&mut self) {
        if self.sending.is_some() || self.send_queue.is_empty() {
            return;
        }
        let device = self.send_queue.remove(0);
        let (payload, total) = files_payload(self.storage.register_dto(), &self.queue_paths);
        if payload.files.is_empty() {
            self.send_next_queued();
            return;
        }
        self.sending = Some(SendSnapshot {
            alias: device.alias.clone(),
            sent: 0,
            total,
        });
        self.send_cmd(NetCommand::Send {
            storage: self.storage.clone(),
            device: device.stateful,
            payload,
        });
    }

    pub fn accept_all(&self) -> Answer {
        Answer::Accept(HashSet::new())
    }
}

/// Size of one picked path: the file itself, or the whole tree for a folder.
fn tree_size(path: &PathBuf) -> u64 {
    let Ok(metadata) = std::fs::metadata(path) else {
        return 0;
    };
    if metadata.is_file() {
        return metadata.len();
    }
    let mut total = 0u64;
    let mut stack = vec![path.clone()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                stack.push(entry.path());
            } else if metadata.is_file() {
                total += metadata.len();
            }
        }
    }
    total
}

/// The shared handle the views read.
pub type State = Entity<AppState>;

/// Creates the state entity for the root view.
pub fn start(cx: &mut gpui::App) -> State {
    cx.new(AppState::new)
}

/// Expands a manual address into probe hosts: a `#id` (or bare number) tries
/// that last octet on every local IPv4 subnet; anything else is used as a
/// host (scheme, path and port suffix stripped).
fn manual_hosts(raw: &str, local_ips: &[String]) -> Vec<String> {
    let trimmed = raw.trim().trim_start_matches('#');
    if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let mut hosts = Vec::new();
        for ip in local_ips {
            if let Ok(v4) = ip.parse::<std::net::Ipv4Addr>() {
                let mut octets = v4.octets();
                octets[3] = trimmed.parse().unwrap_or(0);
                hosts.push(std::net::Ipv4Addr::from(octets).to_string());
            }
        }
        if hosts.is_empty() {
            hosts.push(raw.to_string());
        }
        return hosts;
    }
    let host = raw
        .trim()
        .strip_prefix("https://")
        .or_else(|| raw.trim().strip_prefix("http://"))
        .unwrap_or(raw.trim());
    let host = host.split('/').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    vec![host.to_string()]
}

fn system_host_name() -> Option<String> {
    if let Ok(name) = std::env::var("HOSTNAME")
        && !name.trim().is_empty()
    {
        return Some(name.trim().to_string());
    }
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Opens a path (or URL) with the system handler.
pub fn open_with_system(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    let command = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let command = std::process::Command::new("open").arg(path).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let command = std::process::Command::new("xdg-open").arg(path).spawn();
    let _ = command;
}
