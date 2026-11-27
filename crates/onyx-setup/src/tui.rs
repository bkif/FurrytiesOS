//! `ratatui` multi-step interactive TUI installer wizard.

use crate::disk::{build_partition_plan, discover_disks, BlockDevice};
use crate::install::{resolve_packages, InstallConfig};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph};
use ratatui::Terminal;
use std::io::stdout;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardStep {
    Welcome,
    DiskSelect,
    Stacks,
    Summary,
}

pub fn run_wizard(dry_run: bool) -> Result<()> {
    let mut cfg = InstallConfig::default();
    let disks: Vec<BlockDevice> = discover_disks();
    let mut step = WizardStep::Welcome;

    enable_raw_mode()?;
    stdout().execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout());
    let mut terminal = Terminal::new(backend)?;

    let res = loop {
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let header = Paragraph::new(" Onyx OS Installer (UEFI / Btrfs / Swiss French ch-fr) ")
                .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(header, chunks[0]);

            match step {
                WizardStep::Welcome => {
                    let body = Paragraph::new(
                        "Welcome to Onyx OS.\n\nPress [Enter] to continue, [q] to exit.",
                    )
                    .block(Block::default().title("1/4 Welcome").borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
                WizardStep::DiskSelect => {
                    let items: Vec<ListItem> = if disks.is_empty() {
                        vec![ListItem::new(format!("{} (default)", cfg.target_disk))]
                    } else {
                        disks
                            .iter()
                            .map(|d| {
                                ListItem::new(format!(
                                    "/dev/{}  {}  {}",
                                    d.name,
                                    d.size.as_deref().unwrap_or("?"),
                                    d.model.as_deref().unwrap_or("")
                                ))
                            })
                            .collect()
                    };
                    let list = List::new(items)
                        .block(Block::default().title("2/4 Target Disk").borders(Borders::ALL));
                    f.render_widget(list, chunks[1]);
                }
                WizardStep::Stacks => {
                    let text = format!(
                        "[1] NVIDIA RTX Drivers : {}\n\
                         [2] Gaming Stack (Steam/Proton/MangoHud) : {}\n\
                         [3] Dev-AI Stack (Docker/Ollama/VS Code) : {}\n\n\
                         Press 1/2/3 to toggle, [Enter] for Summary.",
                        cfg.install_nvidia, cfg.install_gaming, cfg.install_dev_ai
                    );
                    let body = Paragraph::new(text)
                        .block(Block::default().title("3/4 Software Stacks").borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
                WizardStep::Summary => {
                    let pkgs = resolve_packages(&cfg);
                    let plan = build_partition_plan(&cfg.target_disk);
                    let text = format!(
                        "Target Disk : {}\nLocale/Key  : {} / {}\nPackages    : {} selected\nPartition   : {} steps\nMode        : {}\n\nPress [Enter] to finish or [q] to quit.",
                        cfg.target_disk,
                        cfg.locale,
                        cfg.keymap,
                        pkgs.len(),
                        plan.len(),
                        if dry_run { "DRY RUN" } else { "LIVE INSTALL" }
                    );
                    let body = Paragraph::new(text)
                        .block(Block::default().title("4/4 Summary").borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
            }

            let footer = Paragraph::new(" [Enter] Next  |  [Backspace] Back  |  [q] Quit ")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(footer, chunks[2]);
        })?;

        if let Event::Key(key) = event::read()? {
            match key.code {
                KeyCode::Char('q') => break Ok(()),
                KeyCode::Char('1') if step == WizardStep::Stacks => {
                    cfg.install_nvidia = !cfg.install_nvidia;
                }
                KeyCode::Char('2') if step == WizardStep::Stacks => {
                    cfg.install_gaming = !cfg.install_gaming;
                }
                KeyCode::Char('3') if step == WizardStep::Stacks => {
                    cfg.install_dev_ai = !cfg.install_dev_ai;
                }
                KeyCode::Backspace => {
                    step = match step {
                        WizardStep::Welcome => WizardStep::Welcome,
                        WizardStep::DiskSelect => WizardStep::Welcome,
                        WizardStep::Stacks => WizardStep::DiskSelect,
                        WizardStep::Summary => WizardStep::Stacks,
                    };
                }
                KeyCode::Enter => {
                    step = match step {
                        WizardStep::Welcome => WizardStep::DiskSelect,
                        WizardStep::DiskSelect => WizardStep::Stacks,
                        WizardStep::Stacks => WizardStep::Summary,
                        WizardStep::Summary => break Ok(()),
                    };
                }
                _ => {}
            }
        }
    };

    disable_raw_mode()?;
    stdout().execute(LeaveAlternateScreen)?;
    res
}
