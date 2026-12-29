use eframe::egui;
use opencuts_core::Project;
use opencuts_media::{FORMATS, Settings};
use std::path::PathBuf;

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub encoders: Vec<String>,
    settings: Settings,
    format: usize,
}
fn choice(ui: &mut egui::Ui, label: &str, value: &mut String, options: &[&str]) {
    egui::ComboBox::from_label(label)
        .selected_text(value.as_str())
        .show_ui(ui, |ui| {
            for &option in options {
                ui.selectable_value(value, option.to_owned(), option);
            }
        });
}

impl Panel {
    pub fn show(&mut self, ctx: &egui::Context, p: &Project) -> Option<(Settings, PathBuf)> {
        let mut job = None;
        let mut close = false;
        egui::Window::new("Export settings")
            .open(&mut self.open)
            .default_width(490.)
            .vscroll(true)
            .show(ctx, |ui| {
                let s = &mut self.settings;
                ui.horizontal_wrapped(|ui| {
                    for (i, ext) in FORMATS.iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.format, i, ext.to_uppercase())
                            .changed()
                        {
                            s.mode = "Auto".into();
                            s.pixel = match *ext {
                                "gif" => "rgb8",
                                _ => "yuv420p",
                            }
                            .into();
                            if matches!(*ext, "wav" | "flac" | "mp3") {
                                s.tracks.truncate(1);
                            }
                        }
                    }
                });
                let ext = FORMATS[self.format];
                let candidates = Settings::candidates(ext);
                if !candidates.is_empty() {
                    let available: Vec<_> = candidates
                        .iter()
                        .copied()
                        .filter(|name| self.encoders.iter().any(|v| v == name))
                        .collect();
                    if available.is_empty() {
                        ui.label("Encoder unavailable. Check OPENCUTS_BIN or choose MP4.");
                        return;
                    }
                    if !available.contains(&s.encoder.as_str()) {
                        s.encoder = available[0].into();
                    }
                    let previous = s.encoder.clone();
                    choice(ui, "Encoder", &mut s.encoder, &available);
                    if s.encoder != previous {
                        s.mode = "Auto".into();
                        s.pixel = match s.encoder.as_str() {
                            "png" => "rgba",
                            "qtrle" => "argb",
                            "prores_ks" => "yuva444p10le",
                            "gif" => "rgb8",
                            _ => "yuv420p",
                        }
                        .into();
                    }
                    ui.label("Hardware entries require a compatible device and driver.");
                    ui.horizontal_wrapped(|ui| {
                        for (w, h) in [
                            (1280, 720),
                            (1920, 1080),
                            (2560, 1440),
                            (3840, 2160),
                            (7680, 4320),
                            (15360, 8640),
                        ] {
                            if ui.small_button(format!("{h}p")).clicked() {
                                s.width = w;
                                s.height = h;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Width");
                        ui.add(egui::DragValue::new(&mut s.width));
                        ui.label("Height");
                        ui.add(egui::DragValue::new(&mut s.height));
                        if ui.button("Swap").clicked() {
                            std::mem::swap(&mut s.width, &mut s.height);
                        }
                        ui.label("FPS");
                        ui.add(egui::TextEdit::singleline(&mut s.fps).desired_width(100.));
                    });
                    ui.horizontal_wrapped(|ui| {
                        for f in ["24", "30000/1001", "30", "60", "120", "144", "240"] {
                            if ui.small_button(f).clicked() {
                                s.fps = f.into();
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Pixel format");
                        ui.add(egui::TextEdit::singleline(&mut s.pixel).desired_width(100.));
                        for v in ["yuv420p", "yuv420p10le", "yuva444p10le", "rgba", "argb"] {
                            if ui.small_button(v).clicked() {
                                s.pixel = v.into();
                            }
                        }
                    });
                    ui.label("Alpha: MOV + png / rgba or qtrle / argb");
                    choice(
                        ui,
                        "Color conversion",
                        &mut s.color,
                        &["Source", "BT.709", "BT.2020 PQ", "BT.2020 HLG"],
                    );
                    if s.color != "Source" {
                        choice(
                            ui,
                            "Input color override",
                            &mut s.input_color,
                            &["Auto", "BT.709", "BT.2020 PQ", "BT.2020 HLG"],
                        );
                        ui.label("Use an override only for known untagged or mistagged sources.");
                    }
                    choice(
                        ui,
                        "Rate control",
                        &mut s.mode,
                        &["Auto", "CBR", "VBR", "CQ"],
                    );
                    if s.mode == "CQ" {
                        ui.add(egui::DragValue::new(&mut s.quality).prefix("CRF "));
                    }
                    if matches!(s.mode.as_str(), "CBR" | "VBR") {
                        ui.add(egui::DragValue::new(&mut s.bitrate).suffix(" kb/s video"));
                    }
                }
                if ext != "gif" {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Stereo");
                        ui.add(egui::DragValue::new(&mut s.sample_rate).suffix(" Hz"));
                        if !matches!(ext, "wav" | "flac") {
                            ui.add(
                                egui::DragValue::new(&mut s.audio_kbps).suffix(" kb/s per stream"),
                            );
                        }
                    });
                    ui.label("Separate streams by source order. Uncheck all for silent video.");
                    let count = p.clips.iter().map(|c| c.audio.len()).max().unwrap_or(0);
                    s.tracks.retain(|i| *i < count.max(1));
                    for i in 0..count.max(1) {
                        let mut enabled = s.tracks.contains(&i);
                        let name = p
                            .clips
                            .iter()
                            .find_map(|c| c.audio.get(i))
                            .map_or("Silence", String::as_str);
                        if ui
                            .checkbox(&mut enabled, format!("{}  {name}", i + 1))
                            .changed()
                        {
                            s.tracks.retain(|v| *v != i);
                            if enabled {
                                s.tracks.push(i);
                                s.tracks.sort_unstable();
                            }
                        }
                    }
                }
                ui.separator();
                let duration = p.clips.iter().map(|c| c.end - c.start).sum::<u64>();
                let mut partial = s.interval.is_some();
                if ui
                    .checkbox(&mut partial, "Render timeline range (seconds)")
                    .changed()
                {
                    s.interval = partial.then_some([0, duration]);
                }
                if let Some([start, end]) = &mut s.interval {
                    ui.horizontal(|ui| {
                        for time in [start, end] {
                            let mut seconds = *time as f64 / 1e9;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut seconds)
                                        .speed(0.01)
                                        .max_decimals(9),
                                )
                                .changed()
                            {
                                *time = (seconds * 1e9).round() as u64;
                            }
                        }
                        ui.label(format!("of {:.3}s", duration as f64 / 1e9));
                    });
                }
                if s.interval
                    .is_some_and(|[start, end]| start >= end || end > duration)
                {
                    ui.label("Choose a valid range within the sequence.");
                    return;
                }
                match s.validate(ext) {
                    Err(e) => {
                        ui.colored_label(egui::Color32::LIGHT_RED, e.to_string());
                    }
                    Ok(()) => {
                        if ui.button("Choose destination and export").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Output", &[ext])
                                .set_file_name(format!("render.{ext}"))
                                .save_file()
                        {
                            job = Some((s.clone(), path.with_extension(ext)));
                            close = true;
                        }
                    }
                }
            });
        if close {
            self.open = false;
        }
        job
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draw_all_export_tabs() {
        let ctx = egui::Context::default();
        let mut panel = Panel {
            open: true,
            encoders: FORMATS
                .iter()
                .flat_map(|ext| Settings::candidates(ext))
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };
        for (index, ext) in FORMATS.iter().enumerate() {
            panel.format = index;
            if *ext == "gif" {
                panel.settings.pixel = "rgb8".into();
            }
            for _ in 0..2 {
                let frame = ctx.run(egui::RawInput::default(), |ctx| {
                    assert!(panel.show(ctx, &Project::default()).is_none());
                });
                assert!(!frame.shapes.is_empty());
            }
            assert!(panel.settings.validate(ext).is_ok(), "{ext}");
        }
    }
}
