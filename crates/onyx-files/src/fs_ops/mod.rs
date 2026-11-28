//! Filesystem operations subsystem: listing, transfers, FreeDesktop Trash,
//! TAR/ZIP archive inspector, and Unix permissions.

pub mod archive;
pub mod listing;
pub mod permissions;
pub mod transfer;
pub mod trash;

pub use listing::{
    format_human_size, list_dir, list_dir_with_options, natural_cmp, sort_entries, EntryKind,
    FileCategory, FileEntry, ListOptions, SortField, SortOrder,
};
pub use transfer::{
    copy_file, delete_path, execute_transfer, plan_transfers, rename_path, resolve_auto_rename,
    ConflictPolicy, OperationJournal, PlannedTransfer, TransferKind, TransferReport, UndoAction,
};
pub use trash::{TrashBin, TrashedItem};
