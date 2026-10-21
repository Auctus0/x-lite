use crate::db::catalog::{
    load_catalog, load_foreign_keys, load_indexes, load_table_info, DatabaseCatalog,
    ForeignKeyInfo, IndexInfo, TableInfo,
};
use crate::db::edit::{
    backup_database, delete_rows, insert_row, run_maintenance, update_cell, ChangeResult,
    RowSelection,
};
use crate::db::query::{count_rows, load_page, CountResult, Filter, Page, SortSpec};
use crate::db::schema::{execute_ddl, rebuild_table};
use crate::db::sql::{execute_script, explain_script, ScriptOutput};
use crate::db::value::SqlValue;
use rusqlite::{Connection, InterruptHandle, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum DbCommand {
    Open {
        request: u64,
        path: PathBuf,
        read_only: bool,
    },
    Close {
        request: u64,
    },
    LoadCatalog {
        request: u64,
    },
    LoadTableInfo {
        request: u64,
        table: String,
    },
    LoadStructure {
        request: u64,
        table: String,
    },
    LoadPage {
        request: u64,
        table: String,
        offset: usize,
        limit: usize,
        filters: Vec<Filter>,
        sort: Option<SortSpec>,
    },
    Count {
        request: u64,
        table: String,
        filters: Vec<Filter>,
    },
    Execute {
        request: u64,
        sql: String,
        max_rows: usize,
    },
    Explain {
        request: u64,
        sql: String,
    },
    UpdateCell {
        request: u64,
        table: String,
        row: RowSelection,
        column: String,
        value: SqlValue,
    },
    InsertRow {
        request: u64,
        table: String,
        values: Vec<(String, SqlValue)>,
    },
    DeleteRows {
        request: u64,
        table: String,
        rows: Vec<RowSelection>,
    },
    Ddl {
        request: u64,
        sql: String,
    },
    RebuildTable {
        request: u64,
        table: String,
        definition: String,
        columns: Vec<String>,
    },
    Backup {
        request: u64,
        destination: PathBuf,
    },
    Maintenance {
        request: u64,
        statement: String,
    },
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum DbEvent {
    Opened {
        request: u64,
        catalog: DatabaseCatalog,
    },
    Closed {
        request: u64,
    },
    Catalog {
        request: u64,
        catalog: DatabaseCatalog,
    },
    TableInfo {
        request: u64,
        info: TableInfo,
    },
    Structure {
        request: u64,
        info: TableInfo,
        indexes: Vec<IndexInfo>,
        foreign_keys: Vec<ForeignKeyInfo>,
    },
    Page {
        request: u64,
        info: TableInfo,
        page: Page,
    },
    Count {
        request: u64,
        result: CountResult,
    },
    Query {
        request: u64,
        output: ScriptOutput,
    },
    Changed {
        request: u64,
        result: ChangeResult,
    },
    Ddl {
        request: u64,
        sql: String,
        catalog: DatabaseCatalog,
    },
    Rebuilt {
        request: u64,
        table: String,
        backup: PathBuf,
        catalog: DatabaseCatalog,
    },
    Backup {
        request: u64,
        path: PathBuf,
    },
    Maintenance {
        request: u64,
        statement: String,
    },
    Error {
        request: u64,
        message: String,
    },
}

pub struct Worker {
    commands: Sender<DbCommand>,
    events: Receiver<DbEvent>,
    interrupt: Arc<Mutex<Option<InterruptHandle>>>,
    next_request: u64,
}

impl Worker {
    pub fn spawn() -> Self {
        let (command_sender, command_receiver) = channel::<DbCommand>();
        let (event_sender, event_receiver) = channel::<DbEvent>();
        let interrupt = Arc::new(Mutex::new(None::<InterruptHandle>));
        let thread_interrupt = Arc::clone(&interrupt);

        std::thread::Builder::new()
            .name("x-lite-db".to_owned())
            .spawn(move || worker_loop(command_receiver, event_sender, thread_interrupt))
            .expect("database worker thread");

        Self {
            commands: command_sender,
            events: event_receiver,
            interrupt,
            next_request: 1,
        }
    }

    pub fn next_request(&mut self) -> u64 {
        let request = self.next_request;
        self.next_request = self.next_request.wrapping_add(1).max(1);
        request
    }

    pub fn send(&self, command: DbCommand) {
        let _ = self.commands.send(command);
    }

    pub fn try_recv(&self) -> Option<DbEvent> {
        self.events.try_recv().ok()
    }

    pub fn interrupt(&self) {
        if let Ok(guard) = self.interrupt.lock() {
            if let Some(handle) = guard.as_ref() {
                handle.interrupt();
            }
        }
    }

    pub fn open(&mut self, path: PathBuf, read_only: bool) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Open {
            request,
            path,
            read_only,
        });
        request
    }

    pub fn load_catalog(&mut self) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::LoadCatalog { request });
        request
    }

    pub fn load_table_info(&mut self, table: String) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::LoadTableInfo { request, table });
        request
    }

    pub fn load_structure(&mut self, table: String) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::LoadStructure { request, table });
        request
    }

    pub fn load_page(
        &mut self,
        table: String,
        offset: usize,
        limit: usize,
        filters: Vec<Filter>,
        sort: Option<SortSpec>,
    ) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::LoadPage {
            request,
            table,
            offset,
            limit,
            filters,
            sort,
        });
        request
    }

    pub fn count(&mut self, table: String, filters: Vec<Filter>) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Count {
            request,
            table,
            filters,
        });
        request
    }

    pub fn execute(&mut self, sql: String, max_rows: usize) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Execute {
            request,
            sql,
            max_rows,
        });
        request
    }

    pub fn explain(&mut self, sql: String) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Explain { request, sql });
        request
    }

    pub fn update_cell(
        &mut self,
        table: String,
        row: RowSelection,
        column: String,
        value: SqlValue,
    ) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::UpdateCell {
            request,
            table,
            row,
            column,
            value,
        });
        request
    }

    pub fn insert_row(&mut self, table: String, values: Vec<(String, SqlValue)>) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::InsertRow {
            request,
            table,
            values,
        });
        request
    }

    pub fn delete_rows(&mut self, table: String, rows: Vec<RowSelection>) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::DeleteRows {
            request,
            table,
            rows,
        });
        request
    }

    pub fn ddl(&mut self, sql: String) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Ddl { request, sql });
        request
    }

    pub fn rebuild_table(
        &mut self,
        table: String,
        definition: String,
        columns: Vec<String>,
    ) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::RebuildTable {
            request,
            table,
            definition,
            columns,
        });
        request
    }

    pub fn backup(&mut self, destination: PathBuf) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Backup {
            request,
            destination,
        });
        request
    }

    pub fn maintenance(&mut self, statement: String) -> u64 {
        let request = self.next_request();
        self.send(DbCommand::Maintenance { request, statement });
        request
    }

    pub fn shutdown(&self) {
        let _ = self.commands.send(DbCommand::Shutdown);
    }
}

struct Session {
    connection: Connection,
    path: PathBuf,
}

fn worker_loop(
    commands: Receiver<DbCommand>,
    events: Sender<DbEvent>,
    interrupt: Arc<Mutex<Option<InterruptHandle>>>,
) {
    let mut session: Option<Session> = None;

    while let Ok(command) = commands.recv() {
        match command {
            DbCommand::Open {
                request,
                path,
                read_only,
            } => match open_session(&path, read_only) {
                Ok(new_session) => {
                    if let Ok(mut guard) = interrupt.lock() {
                        *guard = Some(new_session.connection.get_interrupt_handle());
                    }
                    session = Some(new_session);
                    let catalog = session
                        .as_ref()
                        .map(|session| load_catalog(&session.connection, session.path.clone()));
                    match catalog {
                        Some(Ok(catalog)) => send(&events, DbEvent::Opened { request, catalog }),
                        Some(Err(error)) => send(
                            &events,
                            DbEvent::Error {
                                request,
                                message: error.to_string(),
                            },
                        ),
                        None => {}
                    }
                }
                Err(error) => {
                    session = None;
                    if let Ok(mut guard) = interrupt.lock() {
                        *guard = None;
                    }
                    send(
                        &events,
                        DbEvent::Error {
                            request,
                            message: error,
                        },
                    );
                }
            },
            DbCommand::Close { request } => {
                session = None;
                if let Ok(mut guard) = interrupt.lock() {
                    *guard = None;
                }
                send(&events, DbEvent::Closed { request });
            }
            DbCommand::LoadCatalog { request } => {
                with_session(&session, request, &events, |session| {
                    load_catalog(&session.connection, session.path.clone())
                        .map(|catalog| DbEvent::Catalog { request, catalog })
                        .map_err(|error| error.to_string())
                });
            }
            DbCommand::LoadTableInfo { request, table } => {
                with_session(&session, request, &events, |session| {
                    load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))
                        .map(|info| DbEvent::TableInfo { request, info })
                });
            }
            DbCommand::LoadStructure { request, table } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let indexes = load_indexes(&session.connection, &table)
                        .map_err(|error| error.to_string())?;
                    let foreign_keys = load_foreign_keys(&session.connection, &table)
                        .map_err(|error| error.to_string())?;
                    Ok(DbEvent::Structure {
                        request,
                        info,
                        indexes,
                        foreign_keys,
                    })
                });
            }
            DbCommand::LoadPage {
                request,
                table,
                offset,
                limit,
                filters,
                sort,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let page = load_page(
                        &session.connection,
                        &info,
                        offset,
                        limit,
                        &filters,
                        sort.as_ref(),
                    )?;
                    Ok(DbEvent::Page {
                        request,
                        info,
                        page,
                    })
                });
            }
            DbCommand::Count {
                request,
                table,
                filters,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let result = count_rows(&session.connection, &info, &filters)?;
                    Ok(DbEvent::Count { request, result })
                });
            }
            DbCommand::Execute {
                request,
                sql,
                max_rows,
            } => {
                with_session(&session, request, &events, |session| {
                    execute_script(&session.connection, &sql, max_rows)
                        .map(|output| DbEvent::Query { request, output })
                });
            }
            DbCommand::Explain { request, sql } => {
                with_session(&session, request, &events, |session| {
                    explain_script(&session.connection, &sql)
                        .map(|output| DbEvent::Query { request, output })
                });
            }
            DbCommand::UpdateCell {
                request,
                table,
                row,
                column,
                value,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let result = update_cell(&session.connection, &info, &row, &column, value)?;
                    Ok(DbEvent::Changed { request, result })
                });
            }
            DbCommand::InsertRow {
                request,
                table,
                values,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let result = insert_row(&session.connection, &info, &values)?;
                    Ok(DbEvent::Changed { request, result })
                });
            }
            DbCommand::DeleteRows {
                request,
                table,
                rows,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let result = delete_rows(&session.connection, &info, &rows)?;
                    Ok(DbEvent::Changed { request, result })
                });
            }
            DbCommand::Ddl { request, sql } => {
                with_session(&session, request, &events, |session| {
                    execute_ddl(&session.connection, &sql)?;
                    let catalog = load_catalog(&session.connection, session.path.clone())
                        .map_err(|error| error.to_string())?;
                    Ok(DbEvent::Ddl {
                        request,
                        sql,
                        catalog,
                    })
                });
            }
            DbCommand::RebuildTable {
                request,
                table,
                definition,
                columns,
            } => {
                with_session(&session, request, &events, |session| {
                    let info = load_table_info(&session.connection, &table)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| format!("Tablo bulunamadı: {table}"))?;
                    let directory = session
                        .path
                        .parent()
                        .filter(|path| !path.as_os_str().is_empty())
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| PathBuf::from("."));
                    let (_, backup) = rebuild_table(
                        &session.connection,
                        &info,
                        &definition,
                        &columns,
                        &directory,
                    )?;
                    let catalog = load_catalog(&session.connection, session.path.clone())
                        .map_err(|error| error.to_string())?;
                    Ok(DbEvent::Rebuilt {
                        request,
                        table,
                        backup,
                        catalog,
                    })
                });
            }
            DbCommand::Backup {
                request,
                destination,
            } => {
                with_session(&session, request, &events, |session| {
                    backup_database(&session.connection, &destination)
                        .map(|path| DbEvent::Backup { request, path })
                });
            }
            DbCommand::Maintenance { request, statement } => {
                with_session(&session, request, &events, |session| {
                    run_maintenance(&session.connection, &statement)
                        .map(|_| DbEvent::Maintenance { request, statement })
                });
            }
            DbCommand::Shutdown => break,
        }
    }
}

fn open_session(path: &Path, read_only: bool) -> Result<Session, String> {
    let mut flags = OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if read_only {
        flags.insert(OpenFlags::SQLITE_OPEN_READ_ONLY);
    } else {
        flags.insert(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE);
    }

    let connection = Connection::open_with_flags(path, flags).map_err(|error| error.to_string())?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|error| error.to_string())?;
    if read_only {
        connection
            .execute_batch("PRAGMA query_only = ON;")
            .map_err(|error| error.to_string())?;
    }

    Ok(Session {
        connection,
        path: path.to_path_buf(),
    })
}

fn with_session<F>(session: &Option<Session>, request: u64, events: &Sender<DbEvent>, operation: F)
where
    F: FnOnce(&Session) -> Result<DbEvent, String>,
{
    match session {
        Some(session) => match operation(session) {
            Ok(event) => send(events, event),
            Err(message) => send(events, DbEvent::Error { request, message }),
        },
        None => send(
            events,
            DbEvent::Error {
                request,
                message: "Açık bir veritabanı yok.".to_owned(),
            },
        ),
    }
}

fn send(events: &Sender<DbEvent>, event: DbEvent) {
    let _ = events.send(event);
}
