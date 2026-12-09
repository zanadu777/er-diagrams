use super::query::{MAX_RESULT_BYTES, MAX_ROWS};
use super::query_backend::QueryBackend;
use eframe::egui;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionState {
    None,
    Open,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Ready,
    Executing,
}

#[derive(Default)]
pub struct QuerySession {
    pub sender: Option<mpsc::Sender<String>>,
    pub receiver: Option<mpsc::Receiver<SessionEvent>>,
    pub running: bool,
    pub connecting: bool,
    pub result: Option<QueryResult>,
}

impl QuerySession {
    pub fn start(
        &mut self,
        backend: Box<dyn QueryBackend>,
        ctx: egui::Context,
    ) -> Result<(), String> {
        if self.connection_state() != ConnectionState::Disconnected {
            return Err("The query session is already connected or connecting.".into());
        }
        let (sender, receiver) = spawn(backend, ctx);
        self.sender = Some(sender);
        self.receiver = Some(receiver);
        self.connecting = true;
        self.result = None;
        Ok(())
    }

    pub fn execute(&mut self, sql: String) -> Result<(), String> {
        if self.running {
            return Err("A query is already running in this session.".into());
        }
        let sent = self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(sql).is_ok());
        if !sent {
            self.sender = None;
            self.receiver = None;
            self.connecting = false;
            return Err("Query session disconnected. Try executing again.".into());
        }
        self.running = true;
        self.result = None;
        Ok(())
    }

    pub fn connection_state(&self) -> ConnectionState {
        if self.running {
            ConnectionState::Executing
        } else if self.connecting {
            ConnectionState::Connecting
        } else if self.sender.is_some() {
            ConnectionState::Ready
        } else {
            ConnectionState::Disconnected
        }
    }

    pub fn transaction_state(&self) -> TransactionState {
        if self.sender.is_none() {
            return TransactionState::None;
        }
        match &self.result {
            Some(result) if result.transaction_open == Some(true) => TransactionState::Open,
            Some(result) if result.transaction_open.is_none() => TransactionState::Unknown,
            _ => TransactionState::None,
        }
    }

    pub fn poll(&mut self) -> bool {
        if !self.running && !self.connecting {
            return false;
        }
        loop {
            let Some(receiver) = &self.receiver else {
                return false;
            };
            match receiver.try_recv() {
                Ok(SessionEvent::Connected) => self.connecting = false,
                Ok(SessionEvent::Result(result)) => {
                    self.running = false;
                    self.connecting = false;
                    if result.failed {
                        self.sender = None;
                        self.receiver = None;
                    }
                    self.result = Some(result);
                    return true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.running = false;
                    self.connecting = false;
                    self.sender = None;
                    self.receiver = None;
                    self.result = Some(QueryResult {
                        message: "Query session disconnected; execution outcome may be unknown."
                            .into(),
                        failed: true,
                        ..Default::default()
                    });
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
            }
        }
    }
}

pub fn spawn(
    mut backend: Box<dyn QueryBackend>,
    ctx: egui::Context,
) -> (mpsc::Sender<String>, mpsc::Receiver<SessionEvent>) {
    let (commands, command_rx) = mpsc::channel::<String>();
    let (results, result_rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let Err(error) = backend.connect() {
            let _ = results.send(SessionEvent::Result(QueryResult {
                message: format!("Could not connect: {error}"),
                failed: true,
                ..Default::default()
            }));
            ctx.request_repaint();
            backend.close();
            return;
        }
        if results.send(SessionEvent::Connected).is_err() {
            backend.close();
            return;
        }
        ctx.request_repaint();
        while let Ok(sql) = command_rx.recv() {
            let result = backend.execute(&sql);
            let failed = result.failed;
            if results.send(SessionEvent::Result(result)).is_err() {
                break;
            }
            ctx.request_repaint();
            if failed {
                break;
            }
        }
        backend.close();
    });
    (commands, result_rx)
}

pub enum SessionEvent {
    Connected,
    Result(QueryResult),
}

#[derive(Default)]
pub struct QueryResult {
    pub sets: Vec<ResultSet>,
    pub message: String,
    pub failed: bool,
    pub truncated: bool,
    pub transaction_open: Option<bool>,
    pub transaction_check_error: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

#[derive(Default)]
pub struct ResultBudget {
    pub rows: usize,
    pub bytes: usize,
}

impl ResultBudget {
    pub fn reserve(&mut self, size: usize, row: bool) -> bool {
        if (row && self.rows >= MAX_ROWS) || self.bytes.saturating_add(size) > MAX_RESULT_BYTES {
            return false;
        }
        self.bytes += size;
        self.rows += usize::from(row);
        true
    }
}
