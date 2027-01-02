use eframe::egui;
use opencuts_core::Project;
use opencuts_media::{FORMATS, Settings};
use std::path::PathBuf;

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub still: Option<egui::TextureHandle>,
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
        egui::Window::new("내보내기")
            .open(&mut self.open)
            .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .default_width((ctx.screen_rect().width()-90.).clamp(700.,960.))
            .show(ctx, |ui|{
                let s=&mut self.settings;
                let height=(ctx.screen_rect().height()-180.).clamp(345.,630.);
                let body_width=ui.available_width();
                ui.allocate_ui_with_layout(egui::vec2(body_width,height),egui::Layout::left_to_right(egui::Align::Min),|ui|{
                let left=(ui.available_width()*0.39).min(365.);
                ui.allocate_ui_with_layout(egui::vec2(left,height),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.set_width(left);
                    crate::skin::title(ui,"출력 요약");
                    ui.add_space(7.);
                    let (canvas,_)=ui.allocate_exact_size(egui::vec2(left,left*9./16.),egui::Sense::hover());
                    ui.painter().rect_filled(canvas,6.,egui::Color32::BLACK);
                    if let Some(image)=&self.still{
                    ui.painter().image(image.id(),canvas,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);
                    }
                    let ext=FORMATS[self.format];
                    let length=s.interval.map_or_else(||p.duration(),|[a,b]|b.saturating_sub(a));
                    ui.add_space(8.);
                    for (label,value) in [("형식",ext.to_uppercase()),("구간",format!("{:.3} s",length as f64/1e9))]{
                      ui.horizontal(|ui|{crate::skin::muted(ui,label);ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(value);});});
                    }
                    if !p.captions.is_empty() && !Settings::candidates(ext).is_empty() {
                        ui.horizontal(|ui| {
                            crate::skin::muted(ui, "자막");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(if s.burn_captions { "영상에 합성" } else { "제외" });
                            });
                        });
                    }
                    if !Settings::candidates(ext).is_empty(){
                     ui.separator();
                     ui.label(egui::RichText::new(format!("{} × {}",s.width,s.height)).size(22.).color(crate::skin::MINT));
                     crate::skin::muted(ui,format!("{} fps   ·   {}",s.fps,s.encoder));
                    }
                });
                ui.add_space(9.);
                let size=egui::vec2(ui.available_width(),height);
                ui.allocate_ui_with_layout(size,egui::Layout::top_down(egui::Align::Min),|ui|{
                ui.set_width(size.x);
                egui::ScrollArea::vertical().id_salt("export_options").max_height(height).auto_shrink([false,false]).show(ui,|ui|{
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
                ui.separator();
                crate::skin::title(ui,if Settings::candidates(ext).is_empty(){"오디오 설정"}else{"영상 설정"});
                let candidates = Settings::candidates(ext);
                if !candidates.is_empty() {
                    if !p.captions.is_empty() {
                        ui.checkbox(&mut s.burn_captions, "자막을 영상에 합성");
                    }
                    let available: Vec<_> = candidates
                        .iter()
                        .copied()
                        .filter(|name| self.encoders.iter().any(|v| v == name))
                        .collect();
                    if available.is_empty() {
                        ui.label("인코더를 찾을 수 없습니다. 코덱 폴더를 확인하거나 MP4를 선택하세요.");
                        return;
                    }
                    if !available.contains(&s.encoder.as_str()) {
                        s.encoder = available[0].into();
                    }
                    let previous = s.encoder.clone();
                    choice(ui, "비디오 인코더", &mut s.encoder, &available);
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
                    ui.label("하드웨어 가속은 장치와 드라이버에 따라 달라집니다.");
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
                        ui.label("가로");
                        ui.add(egui::DragValue::new(&mut s.width));
                        ui.label("세로");
                        ui.add(egui::DragValue::new(&mut s.height));
                        if ui.button("가로·세로 전환").clicked() {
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
                        ui.label("픽셀 형식");
                        ui.add(egui::TextEdit::singleline(&mut s.pixel).desired_width(100.));
                        for v in ["yuv420p", "yuv420p10le", "yuva444p10le", "rgba", "argb"] {
                            if ui.small_button(v).clicked() {
                                s.pixel = v.into();
                            }
                        }
                    });
                    ui.label("투명 배경   MOV · png / rgba 또는 qtrle / argb");
                    choice(
                        ui,
                        "출력 색 공간",
                        &mut s.color,
                        &["Source", "BT.709", "BT.2020 PQ", "BT.2020 HLG"],
                    );
                    if s.color != "Source" {
                        choice(
                            ui,
                            "입력 색 공간 지정",
                            &mut s.input_color,
                            &["Auto", "BT.709", "BT.2020 PQ", "BT.2020 HLG"],
                        );
                        ui.label("원본의 색 정보가 없거나 잘못되었을 때 지정하세요.");
                    }
                    choice(
                        ui,
                        "비트레이트 제어",
                        &mut s.mode,
                        &["Auto", "CBR", "VBR", "CQ"],
                    );
                    if s.mode == "CQ" {
                        ui.add(egui::DragValue::new(&mut s.quality).prefix("CRF "));
                    }
                    if matches!(s.mode.as_str(), "CBR" | "VBR") {
                        ui.add(egui::DragValue::new(&mut s.bitrate).suffix(" kb/s 영상"));
                    }
                }
                if ext != "gif" {
                    if !candidates.is_empty(){crate::skin::title(ui,"오디오 설정");}
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("스테레오");
                        ui.add(egui::DragValue::new(&mut s.sample_rate).suffix(" Hz"));
                        if !matches!(ext, "wav" | "flac") {
                            ui.add(
                                egui::DragValue::new(&mut s.audio_kbps).suffix(" kb/s 트랙당"),
                            );
                        }
                    });
                    ui.label("선택한 오디오를 별도 트랙으로 저장합니다. 모두 해제하면 무음으로 출력합니다.");
                    let count = p.clips.iter().map(|c| c.audio.len()).max().unwrap_or(0);
                    s.tracks.retain(|i| *i < count.max(1));
                    for i in 0..count.max(1) {
                        let mut enabled = s.tracks.contains(&i);
                        let name = p
                            .clips
                            .iter()
                            .find_map(|c| c.audio.get(i))
                            .map_or("무음", String::as_str);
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
                let duration = p.duration();
                let mut partial = s.interval.is_some();
                if ui
                    .checkbox(&mut partial, "지정한 구간만 내보내기 (초)")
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
                        ui.label(format!("/ {:.3} s", duration as f64 / 1e9));
                    });
                }
                });
                });
                });
                ui.separator();
                let ext=FORMATS[self.format];
                let duration=p.duration();
                if s.interval.is_some_and(|[a,b]|a>=b||b>duration){ui.label("타임라인 안에서 구간을 지정하세요.");return;}
                if !Settings::candidates(ext).is_empty() && !self.encoders.contains(&s.encoder){ui.label("인코더 준비 중");return;}
                match s.validate(ext) {
                    Err(e) => {
                        ui.colored_label(egui::Color32::LIGHT_RED, e.to_string());
                    }
                    Ok(()) => {
                        if ui.add_sized([ui.available_width(),36.],crate::skin::primary("위치 선택 후 내보내기")).clicked()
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
