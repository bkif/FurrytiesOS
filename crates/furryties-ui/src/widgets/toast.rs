//! Liquid Glass notification toast stack with spring slide-in/out animations,
//! severity accents, hover timer pause, progress bar countdown, and swipe dismiss.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Visual & semantic severity for a [`ToastItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastSeverity {
    Info,
    Success,
    Warning,
    Error,
}

/// Active notification toast inside [`ToastStack`].
#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub severity: ToastSeverity,
    pub duration_secs: f32,
    pub elapsed_secs: f32,
    pub action_label: Option<String>,
    pub hovered: bool,
    pub dismissing: bool,
    slide_spring: Spring1D,
    y_spring: Spring1D,
}

impl ToastItem {
    pub fn new(
        id: u64,
        title: impl Into<String>,
        body: impl Into<String>,
        severity: ToastSeverity,
        duration_secs: f32,
    ) -> Self {
        let mut slide = Spring1D::new(1.0, SpringConfig::FLUID);
        slide.set_target(0.0);
        Self {
            id,
            title: title.into(),
            body: body.into(),
            severity,
            duration_secs: duration_secs.max(0.5),
            elapsed_secs: 0.0,
            action_label: None,
            hovered: false,
            dismissing: false,
            slide_spring: slide,
            y_spring: Spring1D::new(0.0, SpringConfig::FLUID),
        }
    }

    pub fn remaining_fraction(&self) -> f32 {
        (1.0 - self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0)
    }
}

/// Top-right or bottom-right stacking toast notification controller.
#[derive(Debug, Clone)]
pub struct ToastStack {
    pub id: u64,
    pub max_visible: usize,
    pub toast_width: f32,
    pub toast_height: f32,
    pub gap: f32,
    toasts: Vec<ToastItem>,
    next_id: u64,
}

impl ToastStack {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            max_visible: 5,
            toast_width: 340.0,
            toast_height: 76.0,
            gap: 10.0,
            toasts: Vec::new(),
            next_id: 1,
        }
    }

    pub fn push(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        severity: ToastSeverity,
        duration_secs: f32,
    ) -> u64 {
        let tid = self.next_id;
        self.next_id += 1;
        let item = ToastItem::new(tid, title, body, severity, duration_secs);
        self.toasts.insert(0, item);
        // Mark oldest beyond max_visible as dismissing
        for (i, t) in self.toasts.iter_mut().enumerate() {
            if i >= self.max_visible {
                t.dismissing = true;
                t.slide_spring.set_target(1.2);
            }
        }
        tid
    }

    pub fn dismiss(&mut self, toast_id: u64) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == toast_id) {
            t.dismissing = true;
            t.slide_spring.set_target(1.2);
        }
    }

    pub fn active_count(&self) -> usize {
        self.toasts.iter().filter(|t| !t.dismissing).count()
    }

    pub fn items(&self) -> &[ToastItem] {
        &self.toasts
    }

    pub fn items_mut(&mut self) -> &mut [ToastItem] {
        &mut self.toasts
    }
}

impl StatefulWidget for ToastStack {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        let mut cursor_y = 0.0f32;
        for toast in &mut self.toasts {
            if !toast.hovered && !toast.dismissing {
                toast.elapsed_secs += dt;
                if toast.elapsed_secs >= toast.duration_secs {
                    toast.dismissing = true;
                    toast.slide_spring.set_target(1.2);
                }
            }
            toast.y_spring.set_target(cursor_y);
            toast.y_spring.step(dt);
            toast.slide_spring.step(dt);
            if !toast.dismissing {
                cursor_y += self.toast_height + self.gap;
            }
        }

        self.toasts
            .retain(|t| !(t.dismissing && t.slide_spring.value > 1.05));
    }

    fn paint(&self, viewport: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let margin = 16.0;
        let base_x = viewport.x + viewport.width - self.toast_width - margin;
        let base_y = viewport.y + margin;

        for (idx, toast) in self.toasts.iter().enumerate() {
            let offset_x = toast.slide_spring.value * (self.toast_width + margin * 2.0);
            let rect = Rect::new(
                base_x + offset_x,
                base_y + toast.y_spring.value,
                self.toast_width,
                self.toast_height,
            );
            let z_item = z + idx as f32 * 0.1;
            batch.push_glass(rect, CornerRadii::uniform(14.0), ctx.theme.glass, z_item);

            let accent_hex = match toast.severity {
                ToastSeverity::Info => ctx.theme.primary.as_str(),
                ToastSeverity::Success => ctx
                    .theme
                    .extra
                    .get("success")
                    .map(String::as_str)
                    .unwrap_or(&ctx.theme.tertiary),
                ToastSeverity::Warning => ctx
                    .theme
                    .extra
                    .get("warning")
                    .map(String::as_str)
                    .unwrap_or(&ctx.theme.secondary),
                ToastSeverity::Error => ctx.theme.error.as_str(),
            };
            let accent = ColorRGBA::from_hex(accent_hex, 0.95);

            // Left vertical severity indicator strip
            let strip = Rect::new(rect.x + 4.0, rect.y + 10.0, 4.0, rect.height - 20.0);
            batch.push_quad(strip, CornerRadii::PILL, accent, 0.0, z_item + 0.05);

            // Bottom countdown progress bar
            let prog_w = (rect.width - 24.0) * toast.remaining_fraction();
            let prog = Rect::new(rect.x + 12.0, rect.y + rect.height - 5.0, prog_w, 2.0);
            batch.push_quad(prog, CornerRadii::PILL, accent, 0.0, z_item + 0.05);
        }
    }
}
