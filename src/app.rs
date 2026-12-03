//! Main window: header, performance cards, process table, details and dialogs.

use crate::fmt;
use crate::i18n::Lang;
use crate::monitor::{Cmd, ProcRow, Snapshot};
use crate::settings::{Settings, SortCol, ThemeChoice};
use crate::theme::{self, ACCENT_CPU, ACCENT_DISK, ACCENT_GPU, ACCENT_MEM, ACCENT_NET, with_alpha};
use crate::winutil::{self, KillError, Prio};
use egui::{Align, Color32, Layout, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const HIST_LEN: usize = 90;

#[derive(Clone, PartialEq, Eq, Debug)]
enum Key {
    Pid(u32),
    Group(String),
}

struct ViewRow {
    key: Key,
    label: String,
    count: usize,
    pids: Vec<u32>,
    /// Index into `Snapshot::rows` of one representative process.
    rep: usize,
    cpu: f32,
    mem: u64,
    disk: f64,
    gpu: f32,
}

struct Confirm {
    pids: Vec<u32>,
    label: String,
    count: usize,
    tree: bool,
}

enum Action {
    Select(Key),
    Ask { pids: Vec<u32>, label: String, count: usize, tree: bool },
    OpenLocation(String),
    Copy(String),
    SetPriority(u32, Prio),
}

#[derive(Default)]
struct History {
    cpu: VecDeque<f32>,
    mem: VecDeque<f32>,
    gpu: VecDeque<f32>,
    disk: VecDeque<f32>,
    net: VecDeque<f32>,
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HIST_LEN {
        q.pop_front();
    }
    q.push_back(v);
}

pub struct App {
    ctx: egui::Context,
    s: Settings,
    rx: Receiver<Snapshot>,
    ctl: Sender<Cmd>,
    snap: Snapshot,
    hist: History,
    view: Vec<ViewRow>,
    query: String,
    selected: Option<Key>,
    confirm: Option<Confirm>,
    status: Option<(String, Instant, bool)>,
    show_settings: bool,
    focus_search: bool,
    elevated: bool,
    minimized: bool,
    refresh_at: Option<Instant>,
    scroll_to: Option<usize>,
    sel_prio: Option<(u32, Option<Prio>)>,
    got_data: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        let s = Settings::load();
        cc.egui_ctx.set_theme(match s.theme {
            ThemeChoice::System => egui::ThemePreference::System,
            ThemeChoice::Dark => egui::ThemePreference::Dark,
            ThemeChoice::Light => egui::ThemePreference::Light,
        });
        if s.on_top {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        let ctl = crate::monitor::spawn(s.interval_ms, tx, move || ctx.request_repaint());
        App {
            ctx: cc.egui_ctx.clone(),
            s,
            rx,
            ctl,
            snap: Snapshot::default(),
            hist: History::default(),
            view: Vec::new(),
            query: String::new(),
            selected: None,
            confirm: None,
            status: None,
            show_settings: false,
            focus_search: false,
            elevated: winutil::is_elevated(),
            minimized: false,
            refresh_at: None,
            scroll_to: None,
            sel_prio: None,
            got_data: false,
        }
    }

    fn t(&self) -> &'static crate::i18n::Strings {
        self.s.lang.s()
    }

    fn say(&mut self, msg: String, error: bool) {
        self.status = Some((msg, Instant::now(), error));
    }

    fn ingest(&mut self, snap: Snapshot) {
        push(&mut self.hist.cpu, snap.cpu / 100.0);
        if snap.mem_total > 0 {
            push(&mut self.hist.mem, snap.mem_used as f32 / snap.mem_total as f32);
        }
        push(&mut self.hist.gpu, snap.gpu.util / 100.0);
        push(&mut self.hist.disk, (snap.disk_read + snap.disk_write) as f32);
        push(&mut self.hist.net, (snap.net_down + snap.net_up) as f32);
        self.snap = snap;
        self.got_data = true;
        self.rebuild_view();
    }

    fn rebuild_view(&mut self) {
        let q = self.query.trim().to_lowercase();
        let rows = &self.snap.rows;
        let matches = |r: &ProcRow| {
            q.is_empty()
                || r.name.to_lowercase().contains(&q)
                || r.pid.to_string() == q
                || r.exe.to_lowercase().contains(&q)
        };
        let mut view: Vec<ViewRow> = Vec::new();
        if self.s.group {
            let mut idx: HashMap<String, usize> = HashMap::new();
            for (i, r) in rows.iter().enumerate() {
                if !matches(r) {
                    continue;
                }
                let k = r.name.to_lowercase();
                match idx.get(&k) {
                    Some(&vi) => {
                        let v = &mut view[vi];
                        v.count += 1;
                        v.pids.push(r.pid);
                        v.cpu += r.cpu;
                        v.mem += r.mem;
                        v.disk += r.disk_read + r.disk_write;
                        v.gpu = (v.gpu + r.gpu).min(100.0);
                    }
                    None => {
                        idx.insert(k, view.len());
                        view.push(ViewRow {
                            key: Key::Pid(r.pid),
                            label: r.name.to_string(),
                            count: 1,
                            pids: vec![r.pid],
                            rep: i,
                            cpu: r.cpu,
                            mem: r.mem,
                            disk: r.disk_read + r.disk_write,
                            gpu: r.gpu,
                        });
                    }
                }
            }
            for v in view.iter_mut() {
                if v.count > 1 {
                    v.key = Key::Group(v.label.to_lowercase());
                }
            }
        } else {
            for (i, r) in rows.iter().enumerate() {
                if matches(r) {
                    view.push(ViewRow {
                        key: Key::Pid(r.pid),
                        label: r.name.to_string(),
                        count: 1,
                        pids: vec![r.pid],
                        rep: i,
                        cpu: r.cpu,
                        mem: r.mem,
                        disk: r.disk_read + r.disk_write,
                        gpu: r.gpu,
                    });
                }
            }
        }
        let desc = self.s.sort_desc;
        let pid_of = |v: &ViewRow| rows[v.rep].pid;
        view.sort_by(|a, b| {
            let o = match self.s.sort_col {
                SortCol::Name => a.label.to_lowercase().cmp(&b.label.to_lowercase()),
                SortCol::Pid => pid_of(a).cmp(&pid_of(b)),
                SortCol::Cpu => a.cpu.total_cmp(&b.cpu),
                SortCol::Mem => a.mem.cmp(&b.mem),
                SortCol::Disk => a.disk.total_cmp(&b.disk),
                SortCol::Gpu => a.gpu.total_cmp(&b.gpu),
            };
            let o = if desc { o.reverse() } else { o };
            o.then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
        });
        self.view = view;
        if let Some(sel) = &self.selected {
            if !self.view.iter().any(|v| &v.key == sel) {
                // A group of one turns into a plain PID key (and back): re-resolve by name or pid.
                let found = match sel {
                    Key::Pid(p) => self.view.iter().find(|v| v.pids.contains(p)).map(|v| v.key.clone()),
                    Key::Group(n) => self.view.iter().find(|v| v.label.to_lowercase() == *n).map(|v| v.key.clone()),
                };
                self.selected = found;
            }
        }
    }

    fn selected_index(&self) -> Option<usize> {
        let sel = self.selected.as_ref()?;
        self.view.iter().position(|v| &v.key == sel)
    }

    fn save_and_apply_interval(&mut self) {
        self.s.save();
        let _ = self.ctl.send(Cmd::SetInterval(self.s.interval_ms));
    }

    fn do_kill(&mut self, c: Confirm) {
        let mut ok = 0usize;
        let mut denied = 0usize;
        let mut other = 0usize;
        let mut targets: Vec<u32> = Vec::new();
        if c.tree {
            for p in &c.pids {
                for t in winutil::tree_pids(&self.snap.rows, *p) {
                    if !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
        } else {
            targets = c.pids.clone();
        }
        for pid in targets {
            match winutil::kill(pid) {
                Ok(()) => ok += 1,
                Err(KillError::AccessDenied) => denied += 1,
                Err(KillError::Other) => other += 1,
            }
        }
        let t = self.t();
        if denied > 0 {
            self.say(format!("{}: {}", c.label, t.access_denied), true);
        } else if other > 0 && ok == 0 {
            self.say(format!("{}: {}", c.label, t.ended_fail), true);
        } else {
            self.say(format!("{} {}", c.label, t.ended_ok), false);
        }
        self.refresh_at = Some(Instant::now() + Duration::from_millis(350));
    }

    fn ask_end(&mut self, pids: Vec<u32>, label: String, count: usize, tree: bool) {
        let t = self.t();
        if let Some(r) = self.snap.rows.iter().find(|r| pids.contains(&r.pid) && winutil::is_protected(r)) {
            let msg = format!("{} {}", r.name, t.protected);
            self.say(msg, true);
            return;
        }
        if tree {
            // Make sure no descendant is a protected system process either.
            for p in &pids {
                for d in winutil::tree_pids(&self.snap.rows, *p) {
                    if let Some(r) = self.snap.rows.iter().find(|r| r.pid == d) {
                        if winutil::is_protected(r) {
                            let msg = format!("{} {}", r.name, t.protected);
                            self.say(msg, true);
                            return;
                        }
                    }
                }
            }
        }
        self.confirm = Some(Confirm { pids, label, count, tree });
    }

    fn apply(&mut self, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Select(k) => self.selected = Some(k),
                Action::Ask { pids, label, count, tree } => self.ask_end(pids, label, count, tree),
                Action::OpenLocation(p) => winutil::open_location(&p),
                Action::Copy(text) => {
                    self.ctx.copy_text(text);
                    let msg = self.t().copied.to_string();
                    self.say(msg, false);
                }
                Action::SetPriority(pid, p) => {
                    let t = self.t();
                    if winutil::set_priority(pid, p) {
                        self.sel_prio = Some((pid, Some(p)));
                        self.say(t.prio_set.to_string(), false);
                    } else {
                        self.say(t.prio_fail.to_string(), true);
                    }
                }
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut latest = None;
        while let Ok(s) = self.rx.try_recv() {
            latest = Some(s);
        }
        if let Some(s) = latest {
            self.ingest(s);
        }
        let min = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if min != self.minimized {
            self.minimized = min;
            let _ = self.ctl.send(Cmd::Pause(min));
        }
        if let Some(at) = self.refresh_at {
            if Instant::now() >= at {
                self.refresh_at = None;
                let _ = self.ctl.send(Cmd::RefreshNow);
            } else {
                ctx.request_repaint_after(at - Instant::now());
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ui.visuals().dark_mode;
        let pal = theme::palette(dark);

        // Keyboard shortcuts.
        let (ctrl_f, esc, del, down, up) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
            )
        });
        if ctrl_f {
            self.focus_search = true;
        }
        let typing = ctx.egui_wants_keyboard_input();
        if self.confirm.is_none() {
            if esc && !typing {
                self.selected = None;
            }
            if del && !typing {
                if let Some(i) = self.selected_index() {
                    let v = &self.view[i];
                    let (pids, label, count) = (v.pids.clone(), v.label.clone(), v.count);
                    self.ask_end(pids, label, count, false);
                }
            }
            if (down || up) && !typing && !self.view.is_empty() {
                let cur = self.selected_index();
                let next = match (cur, down) {
                    (None, _) => 0,
                    (Some(i), true) => (i + 1).min(self.view.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.selected = Some(self.view[next].key.clone());
                self.scroll_to = Some(next);
            }
        }

        // Header.
        let mut settings_changed = false;
        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(pal.panel).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0, pal.line)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let t = self.t();
                    let search = egui::TextEdit::singleline(&mut self.query)
                        .hint_text(t.search_hint)
                        .desired_width(ui.available_width().min(420.0).max(180.0));
                    let r = ui.add_sized([ui.available_width().min(420.0).max(180.0), 28.0], search);
                    if self.focus_search {
                        r.request_focus();
                        self.focus_search = false;
                    }
                    if r.changed() {
                        self.rebuild_view();
                    }
                    if r.has_focus() && esc {
                        self.query.clear();
                        self.rebuild_view();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t.settings).clicked() {
                            self.show_settings = !self.show_settings;
                        }
                        if ui.checkbox(&mut self.s.group, t.group_by_name).changed() {
                            settings_changed = true;
                        }
                        if !self.elevated {
                            ui.label(RichText::new(t.not_admin).small().color(pal.muted)).on_hover_text(t.admin_hint);
                        }
                    });
                });
            });
        if settings_changed {
            self.s.save();
            self.rebuild_view();
        }

        // Status bar.
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(pal.panel).inner_margin(egui::Margin::symmetric(14, 6)).stroke(Stroke::new(1.0, pal.line)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let t = self.t();
                    let total = self.snap.rows.len();
                    let shown: usize = self.view.iter().map(|v| v.count).sum();
                    let mut left = format!("{total} {}", t.processes);
                    if shown != total {
                        left = format!("{shown} / {left}");
                    }
                    ui.label(RichText::new(left).small().color(pal.muted));
                    if self.minimized {
                        ui.label(RichText::new(t.paused_hint).small().color(pal.muted));
                    }
                    if let Some((msg, at, err)) = &self.status {
                        if at.elapsed() < Duration::from_secs(7) {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let c = if *err { theme::DANGER } else { pal.accent };
                                ui.label(RichText::new(msg).small().color(c));
                            });
                            ctx.request_repaint_after(Duration::from_secs(1));
                        } else {
                            self.status = None;
                        }
                    }
                });
            });

        // Details of the selected row.
        if let Some(i) = self.selected_index() {
            egui::Panel::bottom("details")
                .frame(egui::Frame::new().fill(pal.panel).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0, pal.line)))
                .show(ui, |ui| self.details(ui, i, &pal));
        }

        // Cards + table.
        let mut actions: Vec<Action> = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin::symmetric(14, 12)))
            .show(ui, |ui| {
                self.cards(ui, &pal);
                ui.add_space(10.0);
                if !self.got_data {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.spinner());
                } else {
                    self.table(ui, &pal, &mut actions);
                }
            });
        self.apply(actions);

        self.confirm_dialog(&ctx, &pal);
        self.settings_window(&ctx);
    }
}

impl App {
    fn details(&mut self, ui: &mut egui::Ui, i: usize, pal: &theme::Palette) {
        let t = self.t();
        let v = &self.view[i];
        let r = &self.snap.rows[v.rep];
        let pid = r.pid;
        if self.sel_prio.map(|(p, _)| p) != Some(pid) {
            self.sel_prio = Some((pid, winutil::get_priority(pid)));
        }
        let parent = r
            .parent
            .and_then(|p| self.snap.rows.iter().find(|x| x.pid == p))
            .map(|x| format!("{} ({})", x.name, x.pid))
            .unwrap_or_else(|| t.unknown.to_string());
        let prio_label = |p: Option<Prio>| match p {
            Some(Prio::Idle) => t.prio_idle,
            Some(Prio::BelowNormal) => t.prio_below,
            Some(Prio::Normal) => t.prio_normal,
            Some(Prio::AboveNormal) => t.prio_above,
            Some(Prio::High) => t.prio_high,
            None => "-",
        };
        let prio = self.sel_prio.and_then(|(_, p)| p);
        let group = v.count > 1;
        let (pids, label, count, key_pid) = (v.pids.clone(), v.label.clone(), v.count, r.pid);
        let mut vram = 0u64;
        let mut read = 0u64;
        let mut write = 0u64;
        for p in &v.pids {
            if let Some(x) = self.snap.rows.iter().find(|x| x.pid == *p) {
                vram += x.vram;
                read += x.disk_read_total;
                write += x.disk_write_total;
            }
        }
        let exe = if r.exe.is_empty() { t.unknown.to_string() } else { r.exe.to_string() };
        let cmd = if r.cmd.is_empty() { t.unknown.to_string() } else { r.cmd.to_string() };
        let run_time = r.run_time;
        let mut do_end = false;
        let mut do_tree = false;
        ui.horizontal(|ui| {
            let title = if group { format!("{label}  ({count} {})", t.instances) } else { format!("{label}  (PID {key_pid})") };
            ui.label(RichText::new(title).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let end_label = if group { t.end_group } else { t.end_task };
                if ui.add(egui::Button::new(RichText::new(end_label).color(Color32::WHITE)).fill(theme::DANGER)).clicked() {
                    do_end = true;
                }
                if !group && ui.button(t.end_tree).clicked() {
                    do_tree = true;
                }
            });
        });
        ui.add(egui::Label::new(RichText::new(format!("{}: {}", t.path, exe)).color(pal.muted)).truncate());
        ui.add(egui::Label::new(RichText::new(format!("{}: {}", t.command_line, cmd)).small().monospace().color(pal.muted)).truncate());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let stat = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(format!("{k}: ")).color(pal.muted).small());
                ui.label(RichText::new(v).small());
            };
            stat(ui, t.parent, parent);
            stat(ui, t.running_for, fmt::duration(run_time));
            stat(ui, t.disk_total, format!("{} {} / {} {}", fmt::bytes(read), t.read_per_s, fmt::bytes(write), t.write_per_s));
            if vram > 0 {
                stat(ui, t.vram, fmt::bytes(vram));
            }
            if !group {
                stat(ui, t.priority, prio_label(prio).to_string());
            }
        });
        if do_end || do_tree {
            self.ask_end(pids, label, count, do_tree);
        }
    }

    fn cards(&self, ui: &mut egui::Ui, pal: &theme::Palette) {
        let t = self.t();
        let s = &self.snap;
        let gap = 10.0;
        let w = ((ui.available_width() - gap * 4.0) / 5.0).max(120.0);
        let mem_pct = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 * 100.0 } else { 0.0 };
        let disk_total = s.disk_read + s.disk_write;
        let gpu_value = if s.gpu.available { format!("{:.0}%", s.gpu.util) } else { "-".to_string() };
        let gpu_sub = if s.gpu.vram_total > 0 {
            format!("{} / {}", fmt::bytes(s.gpu.vram_used), fmt::bytes(s.gpu.vram_total))
        } else {
            String::new()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            card(ui, w, pal, t.card_cpu, &format!("{:.0}%", s.cpu), &format!("{} {}", s.cores, t.cores), ACCENT_CPU, &self.hist.cpu, 1.0);
            card(
                ui,
                w,
                pal,
                t.card_mem,
                &fmt::bytes(s.mem_used),
                &format!("{} {}  ({:.0}%)", t.used_of, fmt::bytes(s.mem_total), mem_pct),
                ACCENT_MEM,
                &self.hist.mem,
                1.0,
            );
            let gpu_title = if s.gpu.name.is_empty() { t.card_gpu.to_string() } else { format!("{}  {}", t.card_gpu, short_gpu(&s.gpu.name)) };
            card(ui, w, pal, &gpu_title, &gpu_value, &gpu_sub, ACCENT_GPU, &self.hist.gpu, 1.0);
            let disk_max = self.hist.disk.iter().cloned().fold(20.0 * 1024.0 * 1024.0, f32::max);
            card(
                ui,
                w,
                pal,
                t.card_disk,
                &fmt::rate(disk_total),
                &format!("{} {}  {} {}", short_rate(s.disk_read), t.read_per_s, short_rate(s.disk_write), t.write_per_s),
                ACCENT_DISK,
                &self.hist.disk,
                disk_max,
            );
            let net_max = self.hist.net.iter().cloned().fold(256.0 * 1024.0, f32::max);
            card(
                ui,
                w,
                pal,
                t.card_net,
                &fmt::rate(s.net_down),
                &format!("{} {}  {} {}", short_rate(s.net_down), t.down, short_rate(s.net_up), t.up),
                ACCENT_NET,
                &self.hist.net,
                net_max,
            );
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, pal: &theme::Palette, actions: &mut Vec<Action>) {
        use egui_extras::{Column, TableBuilder};
        let t = self.t();
        let row_h = 25.0;
        let view = &self.view;
        let snap = &self.snap;
        let selected = self.selected.clone();
        let scroll_to = self.scroll_to.take();
        let mem_total = snap.mem_total.max(1) as f32;
        let mut new_sort: Option<SortCol> = None;
        let (sort_col, sort_desc) = (self.s.sort_col, self.s.sort_desc);

        if view.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(t.no_results).color(pal.muted)));
            return;
        }

        let mut table = TableBuilder::new(ui)
            .striped(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(180.0).clip(true))
            .column(Column::exact(70.0))
            .column(Column::exact(78.0))
            .column(Column::exact(100.0))
            .column(Column::exact(100.0))
            .column(Column::exact(78.0))
            .min_scrolled_height(0.0);
        if let Some(i) = scroll_to {
            table = table.scroll_to_row(i, None);
        }

        let header_cell = |ui: &mut egui::Ui, text: &str, col: SortCol, right: bool, new_sort: &mut Option<SortCol>| {
            let arrow = if sort_col == col { if sort_desc { " \u{25BC}" } else { " \u{25B2}" } } else { "" };
            let rich = RichText::new(format!("{text}{arrow}")).color(if sort_col == col { pal.text } else { pal.muted }).strong();
            let add = |ui: &mut egui::Ui| {
                let r = ui.add(egui::Label::new(rich).sense(Sense::click()));
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() {
                    *new_sort = Some(col);
                }
            };
            if right {
                ui.with_layout(Layout::right_to_left(Align::Center), add);
            } else {
                add(ui);
            }
        };

        table
            .header(26.0, |mut h| {
                h.col(|ui| header_cell(ui, t.col_name, SortCol::Name, false, &mut new_sort));
                h.col(|ui| header_cell(ui, t.col_pid, SortCol::Pid, true, &mut new_sort));
                h.col(|ui| header_cell(ui, t.col_cpu, SortCol::Cpu, true, &mut new_sort));
                h.col(|ui| header_cell(ui, t.col_mem, SortCol::Mem, true, &mut new_sort));
                h.col(|ui| header_cell(ui, t.col_disk, SortCol::Disk, true, &mut new_sort));
                h.col(|ui| header_cell(ui, t.col_gpu, SortCol::Gpu, true, &mut new_sort));
            })
            .body(|body| {
                body.rows(row_h, view.len(), |mut row| {
                    let v = &view[row.index()];
                    let r = &snap.rows[v.rep];
                    let is_sel = selected.as_ref() == Some(&v.key);
                    row.set_selected(is_sel);

                    let heat = |ui: &egui::Ui, val: f32, c: Color32| {
                        let a = (val.clamp(0.0, 1.0).sqrt() * 95.0) as u8;
                        if a > 3 {
                            ui.painter().rect_filled(ui.max_rect(), 0.0, with_alpha(c, a));
                        }
                    };
                    let num = |ui: &mut egui::Ui, text: String| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(6.0);
                            ui.label(text);
                        });
                    };

                    row.col(|ui| {
                        let name = if v.count > 1 { format!("{}  ({})", v.label, v.count) } else { v.label.clone() };
                        let resp = ui.add(egui::Label::new(name).truncate());
                        if !r.exe.is_empty() {
                            resp.on_hover_text(r.exe.as_ref());
                        }
                    });
                    row.col(|ui| {
                        num(ui, if v.count > 1 { String::new() } else { r.pid.to_string() });
                    });
                    row.col(|ui| {
                        heat(ui, v.cpu / 50.0, ACCENT_CPU);
                        num(ui, fmt::percent_cell(v.cpu));
                    });
                    row.col(|ui| {
                        heat(ui, v.mem as f32 / mem_total * 4.0, ACCENT_MEM);
                        num(ui, if v.mem == 0 { String::new() } else { fmt::bytes(v.mem) });
                    });
                    row.col(|ui| {
                        heat(ui, (v.disk / (40.0 * 1024.0 * 1024.0)) as f32, ACCENT_DISK);
                        num(ui, fmt::rate_cell(v.disk));
                    });
                    row.col(|ui| {
                        heat(ui, v.gpu / 50.0, ACCENT_GPU);
                        num(ui, fmt::percent_cell(v.gpu));
                    });

                    let resp = row.response();
                    if resp.clicked() || resp.secondary_clicked() {
                        actions.push(Action::Select(v.key.clone()));
                    }
                    resp.context_menu(|ui| {
                        let exe = r.exe.to_string();
                        if v.count > 1 {
                            if ui.button(format!("{} ({})", t.end_group, v.count)).clicked() {
                                actions.push(Action::Ask { pids: v.pids.clone(), label: v.label.clone(), count: v.count, tree: false });
                                ui.close();
                            }
                        } else {
                            if ui.button(t.end_task).clicked() {
                                actions.push(Action::Ask { pids: vec![r.pid], label: v.label.clone(), count: 1, tree: false });
                                ui.close();
                            }
                            if ui.button(t.end_tree).clicked() {
                                actions.push(Action::Ask { pids: vec![r.pid], label: v.label.clone(), count: 1, tree: true });
                                ui.close();
                            }
                            ui.menu_button(t.priority, |ui| {
                                for p in Prio::ALL {
                                    let name = match p {
                                        Prio::Idle => t.prio_idle,
                                        Prio::BelowNormal => t.prio_below,
                                        Prio::Normal => t.prio_normal,
                                        Prio::AboveNormal => t.prio_above,
                                        Prio::High => t.prio_high,
                                    };
                                    if ui.button(name).clicked() {
                                        actions.push(Action::SetPriority(r.pid, p));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if !exe.is_empty() {
                            if ui.button(t.open_location).clicked() {
                                actions.push(Action::OpenLocation(exe.clone()));
                                ui.close();
                            }
                            if ui.button(t.copy_path).clicked() {
                                actions.push(Action::Copy(exe));
                                ui.close();
                            }
                        }
                        if v.count == 1 && ui.button(t.copy_pid).clicked() {
                            actions.push(Action::Copy(r.pid.to_string()));
                            ui.close();
                        }
                    });
                });
            });

        if let Some(c) = new_sort {
            if self.s.sort_col == c {
                self.s.sort_desc = !self.s.sort_desc;
            } else {
                self.s.sort_col = c;
                self.s.sort_desc = c != SortCol::Name && c != SortCol::Pid;
            }
            self.s.save();
            self.rebuild_view();
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, pal: &theme::Palette) {
        let Some(c) = &self.confirm else { return };
        let t = self.t();
        let (label, count, tree) = (c.label.clone(), c.count, c.tree);
        let mut choice: Option<bool> = None;
        #[allow(deprecated)]
        let modal_id = egui::Id::new("confirm_end");
        let modal = egui::Modal::new(modal_id).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t.confirm_title);
            ui.add_space(8.0);
            let mut line = if count > 1 {
                format!("{} {} ({})", t.confirm_end_many, label, count)
            } else {
                format!("{} {}", t.confirm_end_one, label)
            };
            if tree {
                line = format!("{line} {}", t.confirm_tree);
            }
            ui.label(format!("{line}?"));
            ui.label(RichText::new(t.confirm_unsaved).color(pal.muted));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new(t.end_task).color(Color32::WHITE)).fill(theme::DANGER)).clicked() {
                    choice = Some(true);
                }
                if ui.button(t.cancel).clicked() {
                    choice = Some(false);
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && choice.is_none() {
            choice = Some(true);
        }
        match choice {
            Some(true) => {
                if let Some(c) = self.confirm.take() {
                    self.do_kill(c);
                }
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let t = self.t();
        let mut open = true;
        let mut changed = false;
        let mut interval_changed = false;
        let mut top_changed = false;
        let mut theme_changed = false;
        egui::Window::new(t.settings)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, 56.0])
            .show(ctx, |ui| {
                egui::Grid::new("settings_grid").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(t.refresh_rate);
                    ui.horizontal(|ui| {
                        for (ms, name) in [(500u64, "0.5 s"), (1000, "1 s"), (2000, "2 s"), (5000, "5 s")] {
                            if ui.selectable_label(self.s.interval_ms == ms, name).clicked() {
                                self.s.interval_ms = ms;
                                interval_changed = true;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(t.theme);
                    ui.horizontal(|ui| {
                        for (c, name) in [(ThemeChoice::System, t.theme_system), (ThemeChoice::Dark, t.theme_dark), (ThemeChoice::Light, t.theme_light)] {
                            if ui.selectable_label(self.s.theme == c, name).clicked() {
                                self.s.theme = c;
                                theme_changed = true;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(t.language);
                    ui.horizontal(|ui| {
                        for (l, name) in [(Lang::Pt, "Português"), (Lang::En, "English")] {
                            if ui.selectable_label(self.s.lang == l, name).clicked() {
                                self.s.lang = l;
                                changed = true;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    if ui.checkbox(&mut self.s.on_top, t.always_on_top).changed() {
                        top_changed = true;
                    }
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).small().weak());
            });
        if !open {
            self.show_settings = false;
        }
        if interval_changed {
            self.save_and_apply_interval();
        }
        if theme_changed {
            ctx.set_theme(match self.s.theme {
                ThemeChoice::System => egui::ThemePreference::System,
                ThemeChoice::Dark => egui::ThemePreference::Dark,
                ThemeChoice::Light => egui::ThemePreference::Light,
            });
            self.s.save();
        }
        if top_changed {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.s.on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
            self.s.save();
        }
        if changed {
            self.s.save();
        }
    }
}

fn short_rate(b: f64) -> String {
    let mb = b / (1024.0 * 1024.0);
    if mb >= 10.0 {
        format!("{:.0}", mb) + " MB/s"
    } else if mb >= 0.1 {
        format!("{:.1}", mb) + " MB/s"
    } else {
        format!("{:.0} KB/s", b / 1024.0)
    }
}

fn short_gpu(name: &str) -> String {
    name.replace("NVIDIA ", "").replace("GeForce ", "").replace("AMD ", "").replace("Radeon ", "").replace("Intel(R) ", "")
}

/// One performance card: title, big value, subtitle and a bar-style history chart.
#[allow(clippy::too_many_arguments)]
fn card(ui: &mut egui::Ui, width: f32, pal: &theme::Palette, title: &str, value: &str, sub: &str, color: Color32, data: &VecDeque<f32>, max: f32) {
    let h = 112.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0, pal.card);

    // History bars along the bottom, clipped to the rounded card.
    let chart = egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.bottom() - 36.0), egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0));
    if data.len() > 1 {
        let step = chart.width() / (HIST_LEN as f32 - 1.0);
        let start_x = chart.right() - step * (data.len() as f32 - 1.0);
        for (i, v) in data.iter().enumerate() {
            let x = start_x + step * i as f32;
            let hh = (v / max.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0) * chart.height();
            if hh < 0.6 {
                continue;
            }
            let bar = egui::Rect::from_min_max(egui::pos2(x - step * 0.5, chart.bottom() - hh), egui::pos2(x + step * 0.5 + 0.5, chart.bottom()));
            p.rect_filled(bar.intersect(chart), 0.0, with_alpha(color, 70));
            p.line_segment([egui::pos2(bar.left(), bar.top()), egui::pos2(bar.right(), bar.top())], Stroke::new(1.5, color));
        }
    }
    // Bottom corners stay rounded: repaint the outline on top.
    p.rect_stroke(rect, 10.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);

    let pad = 12.0;
    p.text(rect.left_top() + Vec2::new(pad, 10.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(12.0), pal.muted);
    p.text(rect.left_top() + Vec2::new(pad, 26.0), egui::Align2::LEFT_TOP, value, egui::FontId::proportional(22.0), pal.text);
    p.text(rect.left_top() + Vec2::new(pad, 54.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(11.5), pal.muted);
}
