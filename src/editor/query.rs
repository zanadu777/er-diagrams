use super::*;
use crate::diagram::models::DatabaseSource;
use futures_util::TryStreamExt;
use std::sync::mpsc;

const MAX_ROWS: usize = 10_000;
const MAX_CELL_BYTES: usize = 16_384;
const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
const MAX_SETS: usize = 100;
const MAX_COLUMNS: usize = 512;

#[derive(Default)]
pub(super) struct QueryState {
    tabs: Vec<QueryTab>,
    next_id: u64,
}

struct QueryTab {
    id: u64,
    source: DatabaseSource,
    sql: String,
    editor: super::query_editor::State,
    sender: Option<mpsc::Sender<String>>,
    receiver: Option<mpsc::Receiver<QueryResult>>,
    running: bool,
    result: Option<QueryResult>,
    messages: bool,
}

#[derive(Default)]
struct QueryResult {
    sets: Vec<ResultSet>,
    message: String,
    failed: bool,
    truncated: bool,
}

#[derive(Default)]
struct ResultSet {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    truncated: bool,
}

#[derive(Default)]
struct ResultBudget {
    rows: usize,
    bytes: usize,
}

impl ResultBudget {
    fn reserve(&mut self, size: usize, row: bool) -> bool {
        if (row && self.rows >= MAX_ROWS) || self.bytes.saturating_add(size) > MAX_RESULT_BYTES {
            return false;
        }
        self.bytes += size;
        self.rows += usize::from(row);
        true
    }
}

impl QueryState {
    pub(super) fn open(&mut self, source: DatabaseSource) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.push(QueryTab {
            id,
            source,
            sql: String::new(),
            editor: super::query_editor::State::default(),
            sender: None,
            receiver: None,
            running: false,
            result: None,
            messages: false,
        });
        id
    }

    pub(super) fn tabs(&self) -> impl Iterator<Item = (u64, String)> + '_ {
        self.tabs
            .iter()
            .map(|tab| (tab.id, format!("Query {}", tab.id)))
    }

    pub(super) fn clear(&mut self) {
        self.tabs.clear();
    }

    pub(super) fn is_running(&self) -> bool {
        self.tabs.iter().any(|tab| tab.running)
    }

    pub(super) fn has_work(&self) -> bool {
        self.tabs
            .iter()
            .any(|tab| !tab.sql.is_empty() || tab.sender.is_some())
    }

    pub(super) fn poll(&mut self) {
        for tab in &mut self.tabs {
            if !tab.running {
                continue;
            }
            if let Some(receiver) = &tab.receiver {
                match receiver.try_recv() {
                    Ok(result) => {
                        tab.running = false;
                        tab.messages = result.failed || result.sets.is_empty();
                        if result.failed {
                            tab.sender = None;
                            tab.receiver = None;
                        }
                        tab.result = Some(result);
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        tab.running = false;
                        tab.sender = None;
                        tab.receiver = None;
                        tab.result = Some(QueryResult {
                            message:
                                "Query session disconnected; execution outcome may be unknown."
                                    .into(),
                            failed: true,
                            ..Default::default()
                        });
                        tab.messages = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
    }
}

fn truncate_cell(value: &str) -> String {
    if value.len() <= MAX_CELL_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_CELL_BYTES - " [truncated]".len();
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [truncated]", &value[..end])
}

fn display_cell(row: &tiberius::Row, index: usize) -> Result<String, String> {
    use tiberius::ColumnData;
    let data = row.cells().nth(index).ok_or("Missing result column.")?.1;
    macro_rules! text {
        ($v:expr) => {
            $v.as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "NULL".into())
        };
    }
    let value = match data {
        ColumnData::U8(v) => text!(v),
        ColumnData::I16(v) => text!(v),
        ColumnData::I32(v) => text!(v),
        ColumnData::I64(v) => text!(v),
        ColumnData::F32(v) => text!(v),
        ColumnData::F64(v) => text!(v),
        ColumnData::Bit(v) => v
            .map(|v| if v { "1" } else { "0" }.to_owned())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::String(v) => v
            .as_ref()
            .map(|v| truncate_cell(v))
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Guid(v) => text!(v),
        ColumnData::Numeric(v) => text!(v),
        ColumnData::Xml(v) => text!(v),
        ColumnData::Binary(v) => v
            .as_ref()
            .map(|bytes| {
                let mut out = String::from("0x");
                for byte in bytes.iter().take(MAX_CELL_BYTES / 2) {
                    use std::fmt::Write;
                    let _ = write!(out, "{byte:02X}");
                }
                if bytes.len() > MAX_CELL_BYTES / 2 {
                    out.push_str(" [truncated]");
                }
                out
            })
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => row
            .try_get::<chrono::NaiveDateTime, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Date(_) => row
            .try_get::<chrono::NaiveDate, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Time(_) => row
            .try_get::<chrono::NaiveTime, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::DateTimeOffset(_) => row
            .try_get::<chrono::DateTime<chrono::FixedOffset>, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
    };
    Ok(truncate_cell(&value))
}

async fn run_sql(
    client: &mut tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>,
    sql: &str,
) -> QueryResult {
    let mut result = QueryResult::default();
    let outcome: Result<(), String> = async {
        let mut stream = client.simple_query(sql).await.map_err(|e| e.to_string())?;
        let mut budget = ResultBudget::default();
        let mut current_set = None;
        while let Some(item) = stream.try_next().await.map_err(|e| e.to_string())? {
            match item {
                tiberius::QueryItem::Metadata(meta) => {
                    current_set = None;
                    let columns = meta.columns();
                    let size = columns
                        .iter()
                        .map(|c| c.name().len().min(MAX_CELL_BYTES) + std::mem::size_of::<String>())
                        .sum::<usize>();
                    if result.sets.len() >= MAX_SETS
                        || columns.len() > MAX_COLUMNS
                        || !budget.reserve(size, false)
                    {
                        result.truncated = true;
                        continue;
                    }
                    result.sets.push(ResultSet {
                        columns: columns.iter().map(|c| truncate_cell(c.name())).collect(),
                        ..Default::default()
                    });
                    current_set = Some(result.sets.len() - 1);
                }
                tiberius::QueryItem::Row(row) => {
                    let Some(index) = current_set else {
                        result.truncated = true;
                        continue;
                    };
                    let set = &mut result.sets[index];
                    if budget.rows >= MAX_ROWS || budget.bytes >= MAX_RESULT_BYTES {
                        set.truncated = true;
                        result.truncated = true;
                        continue;
                    }
                    let values = (0..row.len())
                        .map(|i| display_cell(&row, i))
                        .collect::<Result<Vec<_>, _>>()?;
                    let size = values
                        .iter()
                        .map(|v| v.len() + std::mem::size_of::<String>())
                        .sum::<usize>()
                        + std::mem::size_of::<Vec<String>>();
                    if !budget.reserve(size, true) {
                        set.truncated = true;
                        result.truncated = true;
                        continue;
                    }
                    set.rows.push(values);
                }
            }
        }
        Ok(())
    }
    .await;
    result.message = match outcome {
        Ok(()) => format!(
            "Query completed. {} row(s) displayed.{} SQL Server informational messages and affected-row counts are not available.",
            result.sets.iter().map(|s| s.rows.len()).sum::<usize>(),
            if result.truncated {
                " Results were limited."
            } else {
                ""
            }
        ),
        Err(error) => {
            result.failed = true;
            format!(
                "Query failed: {error}\nEarlier statements may have completed. The connection will be closed; any open transaction will be rolled back by SQL Server."
            )
        }
    };
    result
}

fn spawn_session(
    profile: crate::vault::Profile,
    ctx: egui::Context,
) -> (mpsc::Sender<String>, mpsc::Receiver<QueryResult>) {
    let (commands, command_rx) = mpsc::channel::<String>();
    let (results, result_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = results.send(QueryResult {
                    message: format!("Could not start SQL runtime: {error}"),
                    failed: true,
                    ..Default::default()
                });
                ctx.request_repaint();
                return;
            }
        };
        let mut client = match runtime.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(60),
                crate::import::sql_server::connect(&profile),
            )
            .await
        }) {
            Ok(Ok(client)) => client,
            error => {
                let detail = match error {
                    Ok(Err(e)) => e,
                    Err(_) => "Connection timed out.".into(),
                    _ => unreachable!(),
                };
                let _ = results.send(QueryResult {
                    message: format!("Could not connect: {detail}"),
                    failed: true,
                    ..Default::default()
                });
                ctx.request_repaint();
                return;
            }
        };
        drop(profile);
        while let Ok(sql) = command_rx.recv() {
            let result = runtime.block_on(run_sql(&mut client, &sql));
            let failed = result.failed;
            if results.send(result).is_err() {
                break;
            }
            ctx.request_repaint();
            if failed {
                break;
            }
        }
    });
    (commands, result_rx)
}

impl Editor {
    pub(super) fn close_query(&mut self, id: u64) {
        let Some(index) = self.queries.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let tab = &self.queries.tabs[index];
        if tab.running {
            self.error =
                Some("Wait for the running query to finish before closing its tab.".into());
            return;
        }
        if (!tab.sql.is_empty() || tab.sender.is_some())
            && rfd::MessageDialog::new()
                .set_title("Close query")
                .set_description("Close this query? Its SQL text will be lost, and closing the connection rolls back any open transaction.")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() != rfd::MessageDialogResult::Yes
        {
            return;
        }
        self.queries.tabs.remove(index);
        if self.active_tab == DesignTab::Query(id) {
            self.active_tab = DesignTab::Logical;
        }
    }

    pub(super) fn show_query(&mut self, root: &mut egui::Ui, id: u64) {
        let Some(index) = self.queries.tabs.iter().position(|tab| tab.id == id) else {
            self.active_tab = DesignTab::Logical;
            return;
        };
        let mut execute = false;
        egui::CentralPanel::default().show(root, |ui| {
            let tab = &mut self.queries.tabs[index];
            ui.horizontal(|ui| {
                if ui.add_enabled(!tab.running, egui::Button::new("Execute (F5)")).clicked() { execute = true; }
                if tab.running { ui.spinner(); ui.label("Executing..."); }
                if let DatabaseSource::SqlServer { host, port, database, .. } = &tab.source {
                    ui.label(format!("{host}:{port} / {database}"));
                }

            });
            ui.small("SQL runs with the connection's permissions. GO batch separators are not supported.");
            let height = (ui.available_height() * 0.53).max(100.0);
            super::query_editor::show(ui, id, &mut tab.sql, &mut tab.editor, height);
            ui.separator();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut tab.messages, false, "Results");
                ui.selectable_value(&mut tab.messages, true, "Messages");
            });
            if let Some(result) = &tab.result {
                if result.truncated {
                    ui.label("Results limited: up to 10,000 rows, 100 result sets, 512 columns per set and 8 MiB displayed.");
                }
                if tab.messages || result.sets.is_empty() {
                    ui.label(&result.message);
                } else {
                    egui::ScrollArea::both().id_salt(("query_results", id)).show(ui, |ui| {
                        for (i, set) in result.sets.iter().enumerate() {
                            ui.label(format!("Result {}{}", i + 1, if set.truncated { " (display limit reached)" } else { "" }));
                            egui::Grid::new(("query_set", id, i)).striped(true).show(ui, |ui| {
                                ui.strong("#");
                                for column in &set.columns { ui.strong(column); }
                                ui.end_row();
                                for (index, row) in set.rows.iter().enumerate() {
                                    ui.label((index + 1).to_string());
                                    for value in row { ui.label(value); }
                                    ui.end_row();
                                }
                            });
                        }
                    });
                }
            }
        });
        if root.ctx().input(|i| i.key_pressed(egui::Key::F5)) {
            execute = true;
        }
        if execute {
            let tab = &self.queries.tabs[index];
            if tab.running {
                return;
            }
            if tab.sql.trim().is_empty() {
                self.error = Some("Enter a SQL query to execute.".into());
                return;
            }
            let profile = if tab.sender.is_none() {
                let source = tab.source.clone();
                match self.explorer_connection(&source) {
                    Ok(profile) => Some(profile),
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                }
            } else {
                None
            };
            let tab = &mut self.queries.tabs[index];
            if let Some(profile) = profile {
                let (sender, receiver) = spawn_session(profile, root.ctx().clone());
                tab.sender = Some(sender);
                tab.receiver = Some(receiver);
            }
            match tab.sender.as_ref().unwrap().send(tab.sql.clone()) {
                Ok(()) => {
                    tab.running = true;
                    tab.result = None;
                }
                Err(_) => {
                    tab.sender = None;
                    tab.receiver = None;
                    self.error = Some("Query session disconnected. Try executing again.".into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> DatabaseSource {
        DatabaseSource::SqlServer {
            profile_name: "test".into(),
            host: "localhost".into(),
            port: "1433".into(),
            database: "example".into(),
            windows_auth: true,
            ca_file: String::new(),
            trust_server_certificate: false,
        }
    }

    #[test]
    fn tabs_keep_independent_text_and_poll_all_sessions() {
        let mut state = QueryState::default();
        let first = state.open(source());
        let second = state.open(source());
        assert_ne!(first, second);
        state.tabs[0].sql = "SELECT 1".into();
        state.tabs[1].sql = "SELECT 2".into();
        let (tx, rx) = mpsc::channel();
        state.tabs[0].receiver = Some(rx);
        state.tabs[0].running = true;
        tx.send(QueryResult {
            message: "Query failed: test".into(),
            failed: true,
            ..Default::default()
        })
        .unwrap();
        state.poll();
        assert!(!state.is_running());
        assert!(state.tabs[0].messages);
        assert_eq!(
            state.tabs[0].result.as_ref().unwrap().message,
            "Query failed: test"
        );
        assert_eq!(state.tabs[1].sql, "SELECT 2");
        assert!(state.has_work());
    }

    #[test]
    fn disconnected_session_reports_unknown_outcome() {
        let mut state = QueryState::default();
        state.open(source());
        let (tx, rx) = mpsc::channel();
        state.tabs[0].receiver = Some(rx);
        state.tabs[0].running = true;
        drop(tx);
        state.poll();
        assert!(!state.is_running());
        assert!(
            state.tabs[0]
                .result
                .as_ref()
                .unwrap()
                .message
                .contains("outcome may be unknown")
        );
    }

    #[test]
    fn connection_failure_is_reported_by_worker() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            drop(socket);
        });
        let mut profile = crate::vault::Profile::default();
        profile.host = "127.0.0.1".into();
        profile.port = port.to_string();
        profile.database = "example".into();
        profile.username = "test".into();
        profile.password = "not-a-real-password".into();
        profile.windows_auth = false;
        let (sender, receiver) = spawn_session(profile, egui::Context::default());
        sender.send("SELECT 1".into()).unwrap();
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert!(result.failed);
        assert!(result.message.starts_with("Could not connect:"));
        server.join().unwrap();
    }

    #[test]
    fn running_query_prevents_diagram_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("diagram.json");
        crate::storage::save_diagram(&path, &Diagram::new()).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.queries.open(source());
        let (_tx, rx) = mpsc::channel();
        editor.queries.tabs[0].receiver = Some(rx);
        editor.queries.tabs[0].running = true;
        assert!(
            editor
                .open_diagram(&path)
                .unwrap_err()
                .contains("running SQL")
        );
        assert_eq!(editor.queries.tabs.len(), 1);
    }

    #[test]
    fn closing_query_preserves_other_tab_and_blocks_running_queries() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let first = editor.queries.open(source());
        let second = editor.queries.open(source());
        editor.active_tab = DesignTab::Query(second);
        editor.close_query(first);
        assert!(editor.active_tab == DesignTab::Query(second));
        assert_eq!(editor.queries.tabs.len(), 1);
        editor.queries.tabs[0].running = true;
        editor.close_query(second);
        assert_eq!(editor.queries.tabs.len(), 1);
        assert!(editor.error.as_ref().unwrap().contains("running query"));
    }

    #[test]
    fn cells_are_truncated_at_utf8_boundaries() {
        let value = "é".repeat(MAX_CELL_BYTES);
        let truncated = truncate_cell(&value);
        assert!(truncated.len() <= MAX_CELL_BYTES);
        assert!(truncated.ends_with(" [truncated]"));
        assert_eq!(truncate_cell("small"), "small");
    }

    #[test]
    fn result_budget_enforces_row_and_byte_limits() {
        let mut budget = ResultBudget::default();
        assert!(budget.reserve(MAX_RESULT_BYTES - 1, false));
        assert!(!budget.reserve(2, true));
        assert_eq!(budget.rows, 0);
        assert!(budget.reserve(1, true));
        assert!(!budget.reserve(1, true));
        let mut rows = ResultBudget::default();
        for _ in 0..MAX_ROWS {
            assert!(rows.reserve(1, true));
        }
        assert!(!rows.reserve(0, true));
    }
}
