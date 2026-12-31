use crate::shortcuts::{Action, Shortcuts};
use anyhow::{Context, Result, bail, ensure};
use eframe::egui;
use opencuts_core::Project;
use opencuts_media::{
    Tools,
    preview::{Pipe, RATE, SIZE, timestamp},
};
use rodio::{OutputStream, Sink, buffer::SamplesBuffer};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

/// Audio routed to the editor monitor. The project keeps the bus edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MonitorAudio {
    #[default]
    Mute,
    Mix,
    Stream(usize),
}

struct Session {
    cancel: Sender<()>,
    images: Receiver<Result<(u64, Vec<u8>)>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
    }
}
fn block(pipe: &Pipe, stop: &Receiver<()>) -> Result<Option<Vec<u8>>> {
    loop {
        if stop.try_recv().is_ok() {
            return Ok(None);
        }
        match pipe.blocks.recv_timeout(Duration::from_millis(10)) {
            Ok(res) => return res.map(Some),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) => (),
        }
    }
}
struct Audio {
    pipe: Pipe,
    sink: Sink,
    _device: OutputStream,
}
impl Audio {
    fn open(tools: &Tools, p: &Project, mode: MonitorAudio) -> Result<Self> {
        let pipe = match mode {
            MonitorAudio::Mute => bail!("Monitor audio is muted"),
            MonitorAudio::Mix => tools.monitor_mix(p)?,
            MonitorAudio::Stream(track) => tools.monitor(p, track)?,
        };
        let (device, handle) =
            OutputStream::try_default().context("Audio output unavailable. Choose Mute")?;
        let sink = Sink::try_new(&handle)?;
        sink.pause();
        Ok(Self {
            pipe,
            sink,
            _device: device,
        })
    }
    fn append(&self, stop: &Receiver<()>) -> Result<()> {
        if let Some(bytes) = block(&self.pipe, stop)? {
            let samples: Vec<_> = bytes
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            self.sink.append(SamplesBuffer::new(2, 48000, samples));
        }
        Ok(())
    }
}
impl Session {
    fn start(
        p: Project,
        start: u64,
        play: bool,
        audio_mode: MonitorAudio,
        ctx: egui::Context,
    ) -> Self {
        let (cancel, stop) = mpsc::channel();
        let (tx, images) = mpsc::sync_channel(2);
        thread::spawn(move || {
            let decode = || -> Result<()> {
                let tools = Tools::discover()?;
                let end = p.duration();
                let sequence = if play {
                    p.interval(start, end)?
                } else {
                    p.interval(start, (start + timestamp(1)).min(end))?
                };
                let video = tools.preview(&sequence, !play)?;
                let mut audio = None;
                let audio_available = match audio_mode {
                    MonitorAudio::Mute => false,
                    MonitorAudio::Mix => sequence.clips.iter().any(|c| !c.audio.is_empty()),
                    MonitorAudio::Stream(index) => {
                        sequence.clips.iter().any(|c| c.audio.len() > index)
                    }
                };
                if play && audio_available {
                    let a = Audio::open(&tools, &sequence, audio_mode)?;
                    for _ in 0..3 {
                        a.append(&stop)?;
                    }
                    audio = Some(a);
                }
                let mut clock = None;
                let mut n = 0;
                while let Some(bytes) = block(&video, &stop)? {
                    ensure!(
                        bytes.len() == SIZE[0] * SIZE[1] * 3,
                        "Incomplete preview frame"
                    );
                    let time = timestamp(n);
                    if time >= end - start {
                        break;
                    }
                    let first = clock.get_or_insert_with(Instant::now);
                    if let Some(a) = &audio
                        && a.sink.len() < 3
                    {
                        a.append(&stop)?;
                    }
                    while first.elapsed().as_nanos() < time as u128 {
                        if stop.recv_timeout(Duration::from_millis(2)).is_ok() {
                            return Ok(());
                        }
                    }
                    if first.elapsed().as_nanos() < timestamp(n + 1) as u128 || n == 0 {
                        if tx.send(Ok((start + time, bytes))).is_err() {
                            return Ok(());
                        }
                        ctx.request_repaint();
                    }
                    if !play {
                        return Ok(());
                    }
                    if n == 0
                        && let Some(a) = &audio
                    {
                        a.sink.play();
                    }
                    n += 1;
                }
                ensure!(n > 0, "No frame here. Seek earlier or relink the source.");
                if let Some(a) = &audio {
                    while !a.sink.empty() && stop.recv_timeout(Duration::from_millis(4)).is_err() {}
                }
                Ok(())
            };
            if let Err(e) = decode() {
                let _ = tx.send(Err(e));
            }
            drop(tx);
            ctx.request_repaint();
        });
        Self { cancel, images }
    }
}

#[derive(Default)]
pub struct Monitor {
    pub position: u64,
    pub audio: MonitorAudio,
    playing: bool,
    session: Option<Session>,
    texture: Option<egui::TextureHandle>,
    request: Option<Instant>,
    error: String,
}
impl Monitor {
    pub fn snapshot(&self) -> Option<egui::TextureHandle> {
        self.texture.clone()
    }
    pub fn running(&self) -> bool {
        self.playing
    }
    pub fn seek(&mut self, ns: u64) {
        self.position = ns;
        self.session = None;
        self.playing = false;
        self.request = Some(Instant::now() + Duration::from_millis(55));
        self.error.clear();
    }
    pub fn reset(&mut self, ns: u64) {
        self.texture = None;
        self.seek(ns);
    }
    fn toggle(&mut self, duration: u64) {
        if self.playing {
            self.session = None;
            self.playing = false;
            return;
        }
        if self.position.saturating_add(timestamp(1)) >= duration {
            self.position = 0;
        }
        self.playing = true;
        self.request = Some(Instant::now());
    }
    fn refresh(&mut self, ctx: &egui::Context, p: &Project) {
        if let Some(at) = self.request {
            if Instant::now() >= at {
                self.request = None;
                self.session = Some(Session::start(
                    p.clone(),
                    self.position,
                    self.playing,
                    self.audio,
                    ctx.clone(),
                ));
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        if let Some(session) = &self.session {
            match session.images.try_recv() {
                Ok(Ok((time, bytes))) => {
                    self.position = time;
                    let image = egui::ColorImage::from_rgb(SIZE, &bytes);
                    if let Some(t) = &mut self.texture {
                        t.set(image, egui::TextureOptions::LINEAR);
                    } else {
                        self.texture =
                            Some(ctx.load_texture("Program", image, egui::TextureOptions::LINEAR));
                    }
                    ctx.request_repaint();
                }
                Ok(Err(e)) => {
                    self.error = format!("{e:#}");
                    self.playing = false;
                    self.session = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.playing = false;
                    self.session = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(15)),
            }
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        p: &Project,
        selected: &mut usize,
        shortcuts: &Shortcuts,
    ) {
        use crate::skin::*;
        ui.horizontal(|ui| {
            title(ui, "미리보기");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                muted(ui, "16:9   ·   30 fps");
            });
        });
        let duration = p.duration();
        if duration == 0 {
            self.session = None;
            self.texture = None;
            self.request = None;
            self.playing = false;
            self.position = 0;
        } else {
            self.position = self.position.min(duration - 1);
            if self.texture.is_none()
                && self.request.is_none()
                && self.session.is_none()
                && self.error.is_empty()
            {
                self.seek(self.position);
            }
            self.refresh(ui.ctx(), p);
        }
        let height =
            (ui.available_height() - if self.error.is_empty() { 46. } else { 90. }).max(60.);
        let (r, canvas_response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::click(),
        );
        if canvas_response.clicked() {
            if duration == 0 {
                ui.ctx()
                    .data_mut(|d| d.insert_temp("import_media".into(), true));
            } else {
                self.toggle(duration);
            }
        }
        let width = r.width().min(r.height() * 16. / 9.);
        let canvas = egui::Rect::from_center_size(r.center(), egui::vec2(width, width * 9. / 16.));
        ui.painter()
            .rect_filled(r, 6., egui::Color32::from_rgb(13, 15, 19));
        ui.painter().rect_filled(canvas, 1., egui::Color32::BLACK);
        if let Some(tex) = &self.texture {
            ui.painter().image(
                tex.id(),
                canvas,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        } else if duration == 0 {
            let mid = r.center() - egui::vec2(0., 19.);
            let paint = ui.painter();
            for (x, y) in [(-1., -1.), (-1., 1.), (1., 1.), (1., -1.)] {
                let origin = mid + egui::vec2(x * 27., y * 18.);
                for delta in [egui::vec2(-x * 11., 0.), egui::vec2(0., -y * 11.)] {
                    paint.line_segment([origin, origin + delta], egui::Stroke::new(2.0_f32, MUTED));
                }
            }
            paint.add(egui::Shape::convex_polygon(
                vec![
                    mid + egui::vec2(-5., -8.),
                    mid + egui::vec2(9., 0.),
                    mid + egui::vec2(-5., 8.),
                ],
                MINT,
                egui::Stroke::NONE,
            ));
            ui.painter().text(
                r.center() + egui::vec2(0., 24.),
                egui::Align2::CENTER_CENTER,
                "클릭하여 영상 가져오기",
                egui::FontId::proportional(15.),
                MUTED,
            );
        } else if self.error.is_empty() {
            ui.put(
                egui::Rect::from_center_size(r.center(), egui::vec2(26., 26.)),
                egui::Spinner::new().color(MINT),
            );
        }
        let keys = !ui.ctx().wants_keyboard_input() && duration > 0 && ui.is_enabled();
        let wide = ui.available_width() > 465.;
        ui.horizontal(|ui| {
            let center = ui.max_rect().center().x;
            ui.label(
                egui::RichText::new(clock(self.position))
                    .monospace()
                    .color(MINT),
            );
            if wide {
                muted(ui, format!("/  {}", clock(duration)));
            }
            ui.add_space((center - ui.next_widget_position().x - 52.).max(0.));
            let prev = symbol(
                ui,
                "back",
                &format!(
                    "이전 1프레임 {} · 5프레임 {}",
                    shortcuts.binding(Action::PreviousFrame).display(),
                    shortcuts.binding(Action::PreviousFiveFrames).display()
                ),
                duration > 0,
            );
            if symbol(
                ui,
                if self.playing { "pause" } else { "play" },
                &format!(
                    "재생 / 일시 정지   {}",
                    shortcuts.binding(Action::PlayPause).display()
                ),
                duration > 0,
            ) || keys && ui.input(|i| shortcuts.matches(Action::PlayPause, i))
            {
                self.toggle(duration);
            }
            let next = symbol(
                ui,
                "next",
                &format!(
                    "다음 1프레임 {} · 5프레임 {}",
                    shortcuts.binding(Action::NextFrame).display(),
                    shortcuts.binding(Action::NextFiveFrames).display()
                ),
                duration > 0,
            );
            for (clicked, action, forward, step) in [
                (prev, Action::PreviousFrame, false, 1),
                (next, Action::NextFrame, true, 1),
                (false, Action::PreviousFiveFrames, false, 5),
                (false, Action::NextFiveFrames, true, 5),
            ] {
                if clicked || keys && ui.input(|i| shortcuts.matches(action, i)) {
                    let frame = (self.position as u128 * RATE as u128 / 1_000_000_000) as u64;
                    let step = if forward {
                        frame.saturating_add(step as u64)
                    } else {
                        frame.saturating_sub(step as u64)
                    };
                    self.seek(timestamp(step).min(timestamp(
                        ((duration - 1) as u128 * RATE as u128 / 1_000_000_000) as u64,
                    )));
                }
            }
            let count = p
                .clips
                .iter()
                .map(|c| c.audio.len())
                .max()
                .unwrap_or_default();
            if matches!(self.audio, MonitorAudio::Stream(track) if track >= count) {
                self.audio = MonitorAudio::Mute;
            }
            if count > 0 {
                let old = self.audio;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("sound")
                        .width(88.)
                        .selected_text(match self.audio {
                            MonitorAudio::Mute => "음소거".into(),
                            MonitorAudio::Mix => "전체 믹스".into(),
                            MonitorAudio::Stream(track) => format!("오디오 {}", track + 1),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.audio, MonitorAudio::Mute, "음소거");
                            ui.selectable_value(&mut self.audio, MonitorAudio::Mix, "전체 믹스");
                            for i in 0..count {
                                if let Some(name) = p.clips.iter().find_map(|c| c.audio.get(i)) {
                                    ui.selectable_value(
                                        &mut self.audio,
                                        MonitorAudio::Stream(i),
                                        format!("{}  {name}", i + 1),
                                    );
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "전체 믹스는 Mute/Solo를 적용한 스트림을 합칩니다. OBS 전체 믹스와 개별 스트림을 함께 켜면 소리가 중복될 수 있습니다.",
                        );
                });
                if old != self.audio && self.playing {
                    self.session = None;
                    self.request = Some(Instant::now());
                }
            }
        });
        if self.playing
            && let Some((i, _)) = p.locate(self.position)
        {
            *selected = i;
        }
        if !self.error.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("monitor_error")
                .max_height(42.)
                .show(ui, |ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
                });
        }
    }
}
