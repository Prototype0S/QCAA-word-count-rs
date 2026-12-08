//! Desktop shell. State and view code lives in modules so it can be tested
//! without a window; `run` is the only Tauri-aware entry point.

pub mod session;
pub mod view;

use session::AppState;

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            session::list_directory,
            session::open_document,
            session::close_document,
            session::set_span,
            session::set_block,
            session::set_table,
            session::set_note,
            session::set_citation,
            session::set_captions,
            session::set_data_tables,
            session::use_suggestions,
            session::undo,
            session::redo,
            session::save_state,
            session::export_report,
            session::export_decisions,
            session::reveal,
            session::open_report,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start QCAA Word Count");
}
