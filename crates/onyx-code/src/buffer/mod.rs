//! Text buffer subsystem: chunked rope/piece-table storage, branching undo/redo
//! history, multi-cursor selections, bracket matching, and auto-indentation.

pub mod cursor;
pub mod history;
pub mod rope;

pub use cursor::{CursorSet, Motion, Selection};
pub use history::{EditGroup, EditNode, TextEdit, UndoTree};
pub use rope::{LineEnding, TextBuffer};
