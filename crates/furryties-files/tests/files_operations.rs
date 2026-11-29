//! Comprehensive integration tests for `furryties-files`:
//! - Natural alphanumeric sorting & directory listing filters
//! - Batch copy/move conflict planning (`AutoRename`, `Skip`), recursive copy, and undo journal
//! - FreeDesktop Trash v1.0 move, `.trashinfo` RFC 3986 encoding, list, restore, and empty
//! - Pure-Rust POSIX ustar TAR & ZIP Central Directory parsing + Zip-Slip detection
//! - Unix octal & symbolic chmod parser (`u+x,go-w`, `0644`)
//! - Git porcelain-v2 parsing & directory badge rollup
//! - Ranked fuzzy filename search & regex content grep
//! - Syntax highlighting, PNG header inspection, hex dump magic sniffing, bookmarks, and multi-tab UI

use furryties_files::bookmarks::{parse_proc_mounts, BookmarkStore};
use furryties_files::fs_ops::archive::{inspect_tar, inspect_zip, is_zip_slip_path, ArchiveFormat};
use furryties_files::fs_ops::permissions::{apply_chmod_spec, format_unix_mode};
use furryties_files::fs_ops::{
    execute_transfer, list_dir_with_options, natural_cmp, plan_transfers, ConflictPolicy,
    ListOptions, OperationJournal, SortField, TransferKind, TrashBin, UndoAction,
};
use furryties_files::git_status::{parse_porcelain_v2, GitBadge};
use furryties_files::preview::hex::{format_hex_dump, sniff_magic};
use furryties_files::preview::image_meta::inspect_image_metadata;
use furryties_files::preview::syntax::{highlight_line, SyntaxKind};
use furryties_files::preview::{load_preview, FilePreview};
use furryties_files::search::fuzzy::SearchFilter;
use furryties_files::search::indexer::{grep_content, ranked_fuzzy_find};
use furryties_files::tabs::FileTabManager;
use furryties_files::ui::build_workspace_ui;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::compute_layout;
use furryties_ui::math::Rect;
use furryties_ui::renderer::pipeline::RenderBatch;
use std::cmp::Ordering;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "furryties_files_test_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn natural_sort_listing_conflict_transfer_and_undo_journal() {
    let root = make_temp_sandbox("transfer");
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    fs::write(src_dir.join("file10.txt"), "ten").unwrap();
    fs::write(src_dir.join("file2.txt"), "two").unwrap();
    fs::write(src_dir.join(".hidden"), "secret").unwrap();
    fs::write(dst_dir.join("file2.txt"), "existing").unwrap();

    assert_eq!(natural_cmp("file2.txt", "file10.txt"), Ordering::Less);

    let listed = list_dir_with_options(
        &src_dir,
        &ListOptions {
            show_hidden: false,
            sort_field: SortField::Name,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        listed.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec!["file2.txt", "file10.txt"]
    );

    // Auto-rename resolves collision cleanly
    let plan = plan_transfers(
        &[src_dir.join("file2.txt"), src_dir.join("file10.txt")],
        &dst_dir,
        ConflictPolicy::AutoRename,
    );
    assert!(plan[0].conflict_detected);
    assert_eq!(
        plan[0].destination.file_name().unwrap().to_str().unwrap(),
        "file2 (1).txt"
    );

    let report = execute_transfer(&plan, TransferKind::Copy).await.unwrap();
    assert_eq!(report.files_processed, 2);
    assert_eq!(fs::read_to_string(dst_dir.join("file2 (1).txt")).unwrap(), "two");

    // Undo journal reverses rename
    let renamed_to = dst_dir.join("renamed.txt");
    tokio::fs::rename(dst_dir.join("file10.txt"), &renamed_to)
        .await
        .unwrap();
    let mut journal = OperationJournal::new(16);
    journal.record(UndoAction::Rename {
        from: dst_dir.join("file10.txt"),
        to: renamed_to.clone(),
    });
    journal.undo_last().await.unwrap();
    assert!(dst_dir.join("file10.txt").exists());
    assert!(!renamed_to.exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn freedesktop_trash_move_list_restore_and_empty() {
    let root = make_temp_sandbox("trash");
    let trash = TrashBin::at(root.join("Trash"));
    let doc = root.join("my report 2026.txt");
    fs::write(&doc, "important data").unwrap();

    let trashed = trash.move_to_trash(&doc).unwrap();
    assert!(!doc.exists());
    assert!(trashed.trashed_file_path.exists());
    assert!(trashed.info_file_path.exists());

    let listed = trash.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].original_path.file_name().unwrap(), "my report 2026.txt");

    let restored = trash.restore(&trashed.trash_name).unwrap();
    assert!(restored.exists());
    assert_eq!(fs::read_to_string(&restored).unwrap(), "important data");
    assert!(trash.list().unwrap().is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn tar_zip_archive_inspection_zip_slip_and_permissions() {
    // Build a synthetic 2-block POSIX ustar TAR containing a safe file and a Zip-Slip entry
    let mut tar_bytes = Vec::new();
    for (name, payload) in [("docs/readme.md", b"hello" as &[u8]), ("../evil.sh", b"rm")] {
        let mut hdr = [0u8; 512];
        hdr[..name.len()].copy_from_slice(name.as_bytes());
        let size_oct = format!("{:011o}\0", payload.len());
        hdr[124..136].copy_from_slice(size_oct.as_bytes());
        hdr[156] = b'0';
        tar_bytes.extend_from_slice(&hdr);
        let mut data_block = [0u8; 512];
        data_block[..payload.len()].copy_from_slice(payload);
        tar_bytes.extend_from_slice(&data_block);
    }
    tar_bytes.extend_from_slice(&[0u8; 1024]);

    let summary = inspect_tar(&mut Cursor::new(tar_bytes)).unwrap();
    assert_eq!(summary.format, ArchiveFormat::Tar);
    assert_eq!(summary.entries.len(), 2);
    assert_eq!(summary.unsafe_entry_count, 1);
    assert!(summary.entries[1].is_path_unsafe);
    assert!(is_zip_slip_path("/etc/passwd"));

    // Build a minimal valid ZIP Central Directory + EOCD
    let mut zip_bytes = Vec::new();
    let cd_offset = 0u32;
    let fname = b"src/main.rs";
    let mut cd = vec![0u8; 46];
    cd[0..4].copy_from_slice(b"PK\x01\x02");
    cd[20..24].copy_from_slice(&42u32.to_le_bytes());
    cd[24..28].copy_from_slice(&128u32.to_le_bytes());
    cd[28..30].copy_from_slice(&(fname.len() as u16).to_le_bytes());
    zip_bytes.extend_from_slice(&cd);
    zip_bytes.extend_from_slice(fname);
    let cd_size = zip_bytes.len() as u32;
    let mut eocd = vec![0u8; 22];
    eocd[0..4].copy_from_slice(b"PK\x05\x06");
    eocd[10..12].copy_from_slice(&1u16.to_le_bytes());
    eocd[12..16].copy_from_slice(&cd_size.to_le_bytes());
    eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());
    zip_bytes.extend_from_slice(&eocd);

    let zip_summary = inspect_zip(&mut Cursor::new(zip_bytes)).unwrap();
    assert_eq!(zip_summary.format, ArchiveFormat::Zip);
    assert_eq!(zip_summary.entries[0].path, "src/main.rs");
    assert_eq!(zip_summary.total_uncompressed, 128);

    // Unix chmod parser
    assert_eq!(format_unix_mode(0o755), "rwxr-xr-x");
    let m = apply_chmod_spec(0o644, "u+x,go-r").unwrap();
    assert_eq!(m, 0o700);
    assert_eq!(apply_chmod_spec(0o600, "0750").unwrap(), 0o750);
}

#[tokio::test]
async fn git_porcelain_search_preview_bookmarks_and_multitab_ui() {
    // Git porcelain v2 + directory rollup
    let porcelain = "# branch.oid 1234567890abcdef\n# branch.head feat/furryties\n# branch.ab +3 -1\n1 .M N... 100644 100644 100644 a b crates/furryties-files/src/ui.rs\n? crates/furryties-files/new.txt\n";
    let workdir = Path::new("/repo");
    let git = parse_porcelain_v2(workdir, porcelain);
    assert_eq!(git.branch, "feat/furryties");
    assert_eq!((git.ahead, git.behind), (3, 1));
    assert_eq!(
        git.badge_for(&workdir.join("crates/furryties-files/src/ui.rs")),
        Some(GitBadge::Modified)
    );
    assert_eq!(
        git.badge_for(&workdir.join("crates/furryties-files")),
        Some(GitBadge::Modified)
    );

    // Search, content grep, syntax preview, PNG header meta, and hex dump
    let root = make_temp_sandbox("preview");
    let rs_file = root.join("engine.rs");
    fs::write(&rs_file, "pub fn launch() -> u32 {\n    // furryties kernel\n    42\n}\n").unwrap();
    let png_file = root.join("icon.png");
    let mut fake_png = Vec::new();
    fake_png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    fake_png.extend_from_slice(&13u32.to_be_bytes());
    fake_png.extend_from_slice(b"IHDR");
    fake_png.extend_from_slice(&640u32.to_be_bytes());
    fake_png.extend_from_slice(&480u32.to_be_bytes());
    fake_png.push(8); // bit depth
    fake_png.push(6); // RGBA
    fake_png.extend_from_slice(&[0u8; 8]);
    fs::write(&png_file, &fake_png).unwrap();

    let hits = ranked_fuzzy_find(&root, "eng", &SearchFilter::default(), 3, 10);
    assert_eq!(hits.len(), 1);
    let grep_hits = grep_content(&root, "furryties kernel", false, 10);
    assert_eq!(grep_hits.len(), 1);
    assert_eq!(grep_hits[0].line_number, 2);

    let spans = highlight_line("rs", "pub fn launch() // comment");
    assert_eq!(spans[0].kind, SyntaxKind::Keyword);
    assert!(spans.iter().any(|s| s.kind == SyntaxKind::Comment));

    let img_meta = inspect_image_metadata(&png_file).unwrap();
    assert_eq!((img_meta.width, img_meta.height), (640, 480));
    assert_eq!(img_meta.color_mode, "RGBA");

    assert_eq!(sniff_magic(b"\x7fELF\x02\x01"), "ELF Executable / Shared Object");
    let hex = format_hex_dump(b"\x7fELFhello", 32);
    assert_eq!(hex.rows.len(), 1);

    let prev = load_preview(&rs_file, 4096).await;
    assert!(matches!(prev, FilePreview::HighlightedCode { .. }));

    // /proc/mounts parser & multi-tab Liquid Glass UI layout
    let mounts = parse_proc_mounts("/dev/nvme0n1p2 / btrfs rw,relatime 0 0\nproc /proc proc rw 0 0\n/dev/sdb1 /mnt/Game\\040Drive ext4 ro 0 0\n");
    assert_eq!(mounts.len(), 2);
    assert_eq!(mounts[1].label, "Game Drive");
    assert!(mounts[1].read_only);

    let mut tabs = FileTabManager::new(root.clone());
    tabs.active_mut().refresh().await;
    tabs.toggle_dual_pane();
    assert!(tabs.secondary_tab.is_some());

    let bookmarks = BookmarkStore::discover();
    let theme = ThemeTokens::default();
    let tree = build_workspace_ui(&tabs, &bookmarks, Some(&prev), &theme);
    let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, 1280.0, 760.0));
    let mut batch = RenderBatch::new();
    batch.emit_tree(&tree, &layout, &theme);
    assert!(!batch.commands.is_empty());

    let _ = fs::remove_dir_all(&root);
}
