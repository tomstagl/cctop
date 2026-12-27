//! Terminal UI: panels, layout and the application state they render.

pub mod panel;
pub mod state;

pub use panel::{Handled, Panel, PanelId};
pub use state::State;
pub mod advisor_page;
pub mod agents_page;
pub mod agents_view;
pub mod coach_page;
pub mod coach_view;
pub mod dashboard;
pub mod events_page;
pub mod files_page;
pub mod fmt;
pub mod ledger_view;
pub mod overview_page;
pub mod overview_view;
pub mod panels;
pub mod picker;
pub mod prefix_view;
pub mod quiet;
pub mod sources_view;
pub mod timeline;
pub mod tools_page;
#[cfg(test)]
mod wide;
pub mod widgets;
