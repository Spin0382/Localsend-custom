//! Application state: the settings plus everything the views render.
//!
//! All networking runs on a dedicated tokio runtime owned by
//! [`crate::network::run_commands`]: the core crate spawns tokio tasks
//! internally, which the GPUI executor cannot do. The two sides meet in two
//! channels: [`NetCommand`]s go to the network, [`NetworkEvent`]s come back.
//! The snapshots the views render (devices, pending request, receive state)
//! live in [`Shared`] and are copied here on every event and tick.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, EventEmitter, PathPromptOptions};
use tokio::sync::mpsc;

use crate::network::{
    Answer, Device, NetCommand, NetworkEvent, Payload, PendingRequest, ReceiveSnapshot,
    SendSnapshot, Shared, files_payload, receive_snapshot, run_commands, text_payload,
};
use crate::storage::{Settings, Storage};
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

        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<NetworkEvent>();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<NetCommand>();
        let shared = Shared::default();
        runtime().spawn(run_commands(cmd_rx, event_tx, shared.clone()));
        let _ = cmd_tx.send(NetCommand::Start(storage.clone()));

        let mut state = Self {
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
        self.pending = self.shared.pending.lock().unwrap().clone();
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
                self.receive_cancelled = cancelled;
                self.refresh_snapshots();
                self.remember_receive(&session_id);
                self.send_cmd(NetCommand::FinishReceive(session_id));
                self.receive = None;
                self.receive_cancelled = false;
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
        self.selected_bytes = self.selected.iter().map(|path| tree_size(path)).sum();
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

    /// Applies a settings change, persists it and restarts the network with
    /// the new snapshot (port, PIN, encryption, destination and the other
    /// server settings are fixed at start, like in the Flutter app).
    pub fn patch_settings(&mut self, patch: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        patch(self.storage.settings_mut());
        self.storage.save();
        self.send_cmd(NetCommand::Restart(self.storage.clone()));
        self.pending = None;
        cx.notify();
    }

    /// Accepts every file of the pending request.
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
