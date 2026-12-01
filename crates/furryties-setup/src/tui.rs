//! `ratatui` multi-step interactive TUI installer wizard with pure state machine
//! (unit-testable without a TTY) and live pre-flight validation feedback.

use crate::bootloader::BootloaderKind;
use crate::disk::{discover_disks, BlockDevice, SwapMode};
use crate::install::{
    build_full_installation_plan, execute_installation_plan, DryRunInstallExecutor, GpuStack,
    InstallConfig, KernelFlavor, SystemInstallExecutor,
};
use crate::locale::regional_presets;
use crate::validate::{validate_install_config, ValidationReport};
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
use std::io::{stdout, Write};
use std::process::Command;
use std::time::Duration;

/// Wizard step progression for `furryties-setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardStep {
    Welcome,
    DiskAndEncryption,
    LocaleAndIdentity,
    StacksAndKernel,
    ValidationAndSummary,
}

impl WizardStep {
    pub fn index(self) -> usize {
        match self {
            Self::Welcome => 1,
            Self::DiskAndEncryption => 2,
            Self::LocaleAndIdentity => 3,
            Self::StacksAndKernel => 4,
            Self::ValidationAndSummary => 5,
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::DiskAndEncryption),
            Self::DiskAndEncryption => Some(Self::LocaleAndIdentity),
            Self::LocaleAndIdentity => Some(Self::StacksAndKernel),
            Self::StacksAndKernel => Some(Self::ValidationAndSummary),
            Self::ValidationAndSummary => None,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Welcome => Self::Welcome,
            Self::DiskAndEncryption => Self::Welcome,
            Self::LocaleAndIdentity => Self::DiskAndEncryption,
            Self::StacksAndKernel => Self::LocaleAndIdentity,
            Self::ValidationAndSummary => Self::StacksAndKernel,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Welcome => "1/5 Welcome",
            Self::DiskAndEncryption => "2/5 Target Disk & Encryption",
            Self::LocaleAndIdentity => "3/5 Region, Keymap & Identity",
            Self::StacksAndKernel => "4/5 Kernel, GPU & Software Stacks",
            Self::ValidationAndSummary => "5/5 Pre-flight Validation & Summary",
        }
    }
}

/// High-level exit outcome of the interactive setup wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardOutcome {
    Installed,
    BootLiveDesktop,
    Cancelled,
}

/// Pure testable state machine backing the `ratatui` wizard.
#[derive(Debug, Clone)]
pub struct WizardState {
    pub step: WizardStep,
    pub cfg: InstallConfig,
    pub disks: Vec<BlockDevice>,
    pub selected_disk_idx: usize,
    pub selected_region_idx: usize,
    pub dry_run: bool,
    pub live_iso_mode: bool,
    pub finished: bool,
    pub boot_live_desktop: bool,
    pub cancelled: bool,
}

impl WizardState {
    pub fn new(disks: Vec<BlockDevice>, dry_run: bool) -> Self {
        let cfg = InstallConfig::for_detected_host(&disks);
        let selected_disk_idx = disks
            .iter()
            .position(|d| d.dev_path() == cfg.target_disk)
            .unwrap_or(0);
        Self {
            step: WizardStep::Welcome,
            cfg,
            disks,
            selected_disk_idx,
            selected_region_idx: 0,
            dry_run,
            live_iso_mode: false,
            finished: false,
            boot_live_desktop: false,
            cancelled: false,
        }
    }

    pub fn validation(&self) -> ValidationReport {
        validate_install_config(&self.cfg, &self.disks)
    }

    /// Processes a single keyboard input event against the wizard state.
    pub fn handle_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.cancelled = true,
            KeyCode::Char('l') | KeyCode::Char('L') => {
                self.boot_live_desktop = true;
            }
            KeyCode::Backspace => self.step = self.step.prev(),
            KeyCode::Enter => {
                if let Some(next) = self.step.next() {
                    self.step = next;
                } else if self.validation().is_valid() {
                    self.finished = true;
                }
            }
            KeyCode::Down if self.step == WizardStep::DiskAndEncryption && !self.disks.is_empty() => {
                self.selected_disk_idx = (self.selected_disk_idx + 1) % self.disks.len();
                self.sync_selected_disk();
            }
            KeyCode::Up if self.step == WizardStep::DiskAndEncryption && !self.disks.is_empty() => {
                self.selected_disk_idx = if self.selected_disk_idx == 0 {
                    self.disks.len() - 1
                } else {
                    self.selected_disk_idx - 1
                };
                self.sync_selected_disk();
            }
            KeyCode::Char('e') if self.step == WizardStep::DiskAndEncryption => {
                self.cfg.enable_luks2 = !self.cfg.enable_luks2;
            }
            KeyCode::Char('s') if self.step == WizardStep::DiskAndEncryption => {
                self.cfg.swap_mode = match self.cfg.swap_mode {
                    SwapMode::Zram => SwapMode::BtrfsSwapfile,
                    SwapMode::BtrfsSwapfile => SwapMode::None,
                    SwapMode::None => SwapMode::Zram,
                };
            }
            KeyCode::Char('r') if self.step == WizardStep::LocaleAndIdentity => {
                let presets = regional_presets();
                self.selected_region_idx = (self.selected_region_idx + 1) % presets.len();
                let p = &presets[self.selected_region_idx];
                self.cfg.locale = p.locale.clone();
                self.cfg.keymap = p.vconsole_keymap.clone();
                self.cfg.xkb_layout = p.xkb_layout.clone();
                self.cfg.xkb_variant = p.xkb_variant.clone();
                self.cfg.timezone = p.timezone.clone();
            }
            KeyCode::Char('1') if self.step == WizardStep::StacksAndKernel => {
                self.cfg.gpu_stack = match self.cfg.gpu_stack {
                    GpuStack::NvidiaOpen => GpuStack::NvidiaDkms,
                    GpuStack::NvidiaDkms => GpuStack::AmdMesa,
                    GpuStack::AmdMesa => GpuStack::IntelMesa,
                    GpuStack::IntelMesa => GpuStack::VmVirtio,
                    GpuStack::VmVirtio => GpuStack::NvidiaOpen,
                };
                self.cfg.install_nvidia = self.cfg.gpu_stack.is_nvidia();
            }
            KeyCode::Char('2') if self.step == WizardStep::StacksAndKernel => {
                self.cfg.install_gaming = !self.cfg.install_gaming;
            }
            KeyCode::Char('3') if self.step == WizardStep::StacksAndKernel => {
                self.cfg.install_dev_ai = !self.cfg.install_dev_ai;
            }
            KeyCode::Char('k') if self.step == WizardStep::StacksAndKernel => {
                self.cfg.kernel = match self.cfg.kernel {
                    KernelFlavor::LinuxZen => KernelFlavor::Linux,
                    KernelFlavor::Linux => KernelFlavor::LinuxLts,
                    KernelFlavor::LinuxLts => KernelFlavor::LinuxZen,
                };
            }
            KeyCode::Char('b') if self.step == WizardStep::StacksAndKernel => {
                self.cfg.bootloader = match self.cfg.bootloader {
                    BootloaderKind::SystemdBoot => BootloaderKind::Grub2,
                    BootloaderKind::Grub2 => BootloaderKind::SystemdBoot,
                };
            }
            _ => {}
        }
    }

    fn sync_selected_disk(&mut self) {
        if let Some(d) = self.disks.get(self.selected_disk_idx) {
            self.cfg.target_disk = d.dev_path();
            self.cfg.ssd_optimizations = d.is_ssd_like();
        }
    }
}

pub fn run_wizard(dry_run: bool) -> Result<()> {
    run_wizard_with_options(dry_run, false).map(|_| ())
}

pub fn run_wizard_with_options(dry_run: bool, live_iso_mode: bool) -> Result<WizardOutcome> {
    let disks = discover_disks();
    let mut state = WizardState::new(disks, dry_run);
    state.live_iso_mode = live_iso_mode;

    enable_raw_mode()?;
    stdout().execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout());
    let mut terminal = Terminal::new(backend)?;

    let res: Result<()> = loop {
        if let Err(err) = terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(12),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let mode_badge = if state.dry_run { "DRY-RUN" } else { "LIVE INSTALL" };
            let header = Paragraph::new(format!(
                " FurrytiesOS Installer [{mode_badge}] — UEFI / LUKS2 / Btrfs / Swiss French ch(fr) "
            ))
            .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
            .block(Block::default().borders(Borders::ALL));
            f.render_widget(header, chunks[0]);

            match state.step {
                WizardStep::Welcome => {
                    let welcome_text = format!(
                        "Welcome to FurrytiesOS Configuration & Installation Wizard.\n\n\
                         Detected Target Disk : {}\n\
                         Detected GPU Profile : {}\n\
                         Install Mode         : {}\n\n\
                         This wizard configures GPT/EFI partitioning, optional LUKS2 Argon2id encryption,\n\
                         compressed Btrfs subvolumes (@, @home, @var_log, @var_cache, @snapshots, @swap),\n\
                         Swiss-French ch(fr) layout, and provisions all FurrytiesOS binaries, wallpapers,\n\
                         services, and desktop autologin into your installed system.\n\n\
                         [Enter] Configure & Install FurrytiesOS to Disk\n\
                         [l]     Boot Live Desktop Without Installing\n\
                         [q]     Exit to Recovery Shell",
                        state.cfg.target_disk,
                        state.cfg.gpu_stack.label(),
                        mode_badge,
                    );
                    let body = Paragraph::new(welcome_text)
                        .block(Block::default().title(state.step.title()).borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
                WizardStep::DiskAndEncryption => {
                    let mut items: Vec<ListItem> = if state.disks.is_empty() {
                        vec![ListItem::new(format!("> {} (default fallback)", state.cfg.target_disk))]
                    } else {
                        state
                            .disks
                            .iter()
                            .enumerate()
                            .map(|(i, d)| {
                                let marker = if i == state.selected_disk_idx { ">" } else { " " };
                                ListItem::new(format!(
                                    "{marker} {}  {:>6}  {:?}  {}",
                                    d.dev_path(),
                                    d.size.as_deref().unwrap_or("?"),
                                    d.transport(),
                                    d.model.as_deref().unwrap_or("")
                                ))
                            })
                            .collect()
                    };
                    items.push(ListItem::new(""));
                    items.push(ListItem::new(format!(
                        "[e] LUKS2 Full-Disk Encryption : {}",
                        if state.cfg.enable_luks2 { "ENABLED (Argon2id)" } else { "Disabled" }
                    )));
                    items.push(ListItem::new(format!(
                        "[s] Swap Strategy              : {}",
                        state.cfg.swap_mode.label()
                    )));
                    let list = List::new(items)
                        .block(Block::default().title(state.step.title()).borders(Borders::ALL));
                    f.render_widget(list, chunks[1]);
                }
                WizardStep::LocaleAndIdentity => {
                    let text = format!(
                        "Locale       : {}\n\
                         Console Map  : {}\n\
                         Wayland XKB  : {}({})\n\
                         Timezone     : {}\n\
                         Hostname     : {}\n\
                         Primary User : {}\n\n\
                         Press [r] to cycle regional preset, [Enter] to continue.",
                        state.cfg.locale,
                        state.cfg.keymap,
                        state.cfg.xkb_layout,
                        state.cfg.xkb_variant,
                        state.cfg.timezone,
                        state.cfg.hostname,
                        state.cfg.username,
                    );
                    let body = Paragraph::new(text)
                        .block(Block::default().title(state.step.title()).borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
                WizardStep::StacksAndKernel => {
                    let text = format!(
                        "[1] GPU Driver Stack : {}\n\
                         [2] Gaming Stack     : {} (Steam/Proton/MangoHud/Gamescope)\n\
                         [3] Dev-AI Stack     : {} (Docker/Ollama/Rustup/Git)\n\
                         [k] Kernel Flavor    : {}\n\
                         [b] Bootloader       : {}\n\n\
                         Press 1/2/3/k/b to configure, [Enter] for Validation & Summary.",
                        state.cfg.gpu_stack.label(),
                        state.cfg.install_gaming,
                        state.cfg.install_dev_ai,
                        state.cfg.kernel.label(),
                        state.cfg.bootloader.label(),
                    );
                    let body = Paragraph::new(text)
                        .block(Block::default().title(state.step.title()).borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
                WizardStep::ValidationAndSummary => {
                    let plan = build_full_installation_plan(&state.cfg);
                    let report = state.validation();
                    let status = if report.is_valid() {
                        format!("VALID ({} warnings)", report.warnings.len())
                    } else {
                        format!("{} ERROR(S): {}", report.errors.len(), report.errors.join("; "))
                    };
                    let text = format!(
                        "Target Disk : {} (LUKS2: {})\n\
                         Region      : {} / {}({}) / {}\n\
                         Kernel/Boot : {} / {}\n\
                         Packages    : {} selected  •  Disk steps: {}\n\
                         Validation  : {}\n\
                         Mode        : {}\n\n\
                         Press [Enter] to finish or [q] to quit.",
                        state.cfg.target_disk,
                        state.cfg.enable_luks2,
                        state.cfg.locale,
                        state.cfg.xkb_layout,
                        state.cfg.xkb_variant,
                        state.cfg.timezone,
                        state.cfg.kernel.package_name(),
                        state.cfg.bootloader.label(),
                        plan.packages.len(),
                        plan.partition_commands.len(),
                        status,
                        if state.dry_run { "DRY RUN" } else { "LIVE INSTALL" }
                    );
                    let body = Paragraph::new(text)
                        .block(Block::default().title(state.step.title()).borders(Borders::ALL));
                    f.render_widget(body, chunks[1]);
                }
            }

            let footer = Paragraph::new(
                " [Enter] Next  |  [Backspace] Back  |  [l] Boot Live Desktop Without Installing  |  [q] Quit ",
            )
            .block(Block::default().borders(Borders::ALL));
            f.render_widget(footer, chunks[2]);
        }) {
            break Err(err.into());
        }

        match event::read() {
            Ok(Event::Key(key)) => {
                state.handle_key(key.code);
                if state.cancelled || state.finished || state.boot_live_desktop {
                    break Ok(());
                }
            }
            Ok(_) => {}
            Err(err) => break Err(err.into()),
        }
    };

    disable_raw_mode()?;
    stdout().execute(LeaveAlternateScreen)?;
    res?;

    if state.boot_live_desktop {
        println!("\n[furryties-setup] Skipping installation — launching FurrytiesOS Live Desktop...");
        return Ok(WizardOutcome::BootLiveDesktop);
    }

    if state.finished && !state.cancelled {
        let plan = build_full_installation_plan(&state.cfg);
        let logs = if state.dry_run {
            let exec = DryRunInstallExecutor::default();
            execute_installation_plan(&plan, &exec)?
        } else {
            let exec = SystemInstallExecutor;
            execute_installation_plan(&plan, &exec)?
        };
        println!(
            "\nFurrytiesOS installation {} completed ({} steps executed).",
            if state.dry_run { "dry-run" } else { "live run" },
            logs.len()
        );
        for entry in &logs {
            let tag = if entry.dry_run { "[DRY-RUN]" } else { "[OK]" };
            println!("  {tag} {:?}: {}", entry.phase, entry.description);
        }

        if !state.dry_run {
            prompt_and_reboot_after_install();
        }
        return Ok(WizardOutcome::Installed);
    }

    Ok(WizardOutcome::Cancelled)
}

/// Runs a 5-second post-install countdown advising the user to eject the Live ISO if needed
/// (pressing `Enter` reboots immediately, pressing `q` cancels reboot and returns to shell).
fn prompt_and_reboot_after_install() {
    println!("\n======================================================================");
    println!(" FurrytiesOS is installed and /mnt has been cleanly unmounted.");
    println!(" Remove/eject the Live ISO media if your VM/BIOS boots optical first.");
    println!(" Rebooting into your installed FurrytiesOS desktop in 5 seconds...");
    println!(" Press [Enter] to reboot now, or [q] to stay in the Live shell.");
    println!("======================================================================");

    let mut should_reboot = true;
    let raw_enabled = enable_raw_mode().is_ok();
    for remaining in (1..=5).rev() {
        print!("\r  Rebooting in {remaining}s... ");
        let _ = stdout().flush();
        if event::poll(Duration::from_secs(1)).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                match key.code {
                    KeyCode::Enter => {
                        should_reboot = true;
                        break;
                    }
                    KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                        should_reboot = false;
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    if raw_enabled {
        let _ = disable_raw_mode();
    }
    println!();

    if should_reboot {
        println!("[furryties-setup] Rebooting into installed FurrytiesOS...");
        let status = Command::new("systemctl").arg("reboot").status();
        if !status.map(|s| s.success()).unwrap_or(false) {
            let _ = Command::new("reboot").status();
        }
    } else {
        println!("[furryties-setup] Auto-reboot cancelled. Run 'sudo systemctl reboot' when ready.");
    }
}
