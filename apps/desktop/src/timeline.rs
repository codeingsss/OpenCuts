use eframe::egui;
use opencuts_core::Project;

/// Lay out one second per 96 logical pixels and paint visible intervals.
pub fn draw(ui: &mut egui::Ui, p: &Project, selected: &mut usize) {
    ui.label("Video 1");
    egui::ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for (i, c) in p.clips.iter().enumerate() {
                let width = (c.end - c.start) as f32 * 96e-9;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 64.), egui::Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let color = if i == *selected {
                    egui::Color32::from_rgb(20, 121, 113)
                } else {
                    egui::Color32::from_rgb(48, 75, 108)
                };
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 4., color);
                painter.text(
                    rect.left_center() + egui::vec2(6., 0.),
                    egui::Align2::LEFT_CENTER,
                    format!("{}  {:.3}s", i + 1, width / 96.),
                    egui::FontId::proportional(14.),
                    egui::Color32::WHITE,
                );
                if response.clicked() {
                    *selected = i;
                }
            }
        });
    });
}
