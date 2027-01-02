use crate::shortcuts::{Action, Shortcuts};
use crate::{
    bin::{Bin, name},
    monitor::{Monitor, MonitorAudio},
    skin::*,
};
use eframe::egui::{
    self, Align2, Color32 as C, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2,
};
use opencuts_core::{AudioTrackState, Caption, Command, MediaKind, Project, TrackState};
use std::{cmp::Reverse, collections::BinaryHeap};

/// Assign sorted, half-open caption intervals to the fewest non-overlapping rows.
fn caption_rows(captions: &[Caption]) -> (Vec<usize>, usize) {
    let mut active = BinaryHeap::<Reverse<(u64, usize)>>::new();
    let mut free = BinaryHeap::<Reverse<usize>>::new();
    let mut rows = Vec::with_capacity(captions.len());
    let mut count = 0;
    for caption in captions {
        while active
            .peek()
            .is_some_and(|Reverse((end, _))| *end <= caption.at)
        {
            if let Some(Reverse((_, row))) = active.pop() {
                free.push(Reverse(row));
            }
        }
        let row = if let Some(Reverse(row)) = free.pop() {
            row
        } else {
            let row = count;
            count += 1;
            row
        };
        rows.push(row);
        active.push(Reverse((caption.end, row)));
    }
    (rows, count)
}
#[derive(Clone, Copy)]
enum Drag {
    In(usize),
    Out(usize),
    Move(usize),
    Roll {
        left: usize,
        right: usize,
    },
    Slip(usize),
    Slide {
        left: usize,
        middle: usize,
        right: usize,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaptionDrag {
    Move,
    In,
    Out,
}
pub struct Timeline {
    drag: Option<Drag>,
    caption_drag: Option<(u64, CaptionDrag, f32)>,
    marquee: Option<Pos2>,
    marquee_base: Vec<usize>,
    selection_anchor: Option<usize>,
    selection_press: Option<usize>,
    reveal_selection: Option<usize>,
    pub(crate) selected_marker: Option<u64>,
    pub(crate) selected_caption: Option<u64>,
    marker_drag: Option<u64>,
    anchor: f32,
    zoom: f32,
    tracks: usize,
    snap: bool,
    rolling: bool,
    slipping: bool,
    sliding: bool,
    slide_blocked: bool,
    locked_drag: Option<u8>,
    fit: bool,
}
impl Default for Timeline {
    fn default() -> Self {
        Self {
            drag: None,
            caption_drag: None,
            marquee: None,
            marquee_base: Vec::new(),
            selection_anchor: None,
            selection_press: None,
            reveal_selection: None,
            selected_marker: None,
            selected_caption: None,
            marker_drag: None,
            anchor: 0.,
            zoom: 96.,
            tracks: 2,
            snap: true,
            rolling: false,
            slipping: false,
            sliding: false,
            slide_blocked: false,
            locked_drag: None,
            fit: true,
        }
    }
}
impl Timeline {
    /// Select the adjacent clip in the active video lane by timeline time.
    /// With no active selection, choose a clip around the playhead across lanes.
    pub(crate) fn select_neighbor(
        &mut self,
        project: &Project,
        selected: &mut usize,
        selection: &mut Vec<usize>,
        playhead: u64,
        forward: bool,
    ) {
        self.select_neighbor_with_mode(project, selected, selection, playhead, forward, false);
    }

    /// Extend the keyboard selection from its anchor to the adjacent clip.
    pub(crate) fn extend_to_neighbor(
        &mut self,
        project: &Project,
        selected: &mut usize,
        selection: &mut Vec<usize>,
        playhead: u64,
        forward: bool,
    ) {
        self.select_neighbor_with_mode(project, selected, selection, playhead, forward, true);
    }

    fn select_neighbor_with_mode(
        &mut self,
        project: &Project,
        selected: &mut usize,
        selection: &mut Vec<usize>,
        playhead: u64,
        forward: bool,
        extend: bool,
    ) {
        let starts = project.clip_starts();
        let active = selection
            .contains(selected)
            .then(|| project.clips.get(*selected))
            .flatten();
        let mut ordered: Vec<_> = project
            .clips
            .iter()
            .enumerate()
            .filter(|(_, clip)| active.is_none_or(|current| clip.track == current.track))
            .map(|(index, clip)| (starts[index], clip.track, index))
            .collect();
        ordered.sort_unstable();
        let target = if active.is_some() {
            ordered
                .iter()
                .position(|(_, _, index)| *index == *selected)
                .and_then(|position| {
                    if forward {
                        ordered.get(position + 1)
                    } else {
                        position
                            .checked_sub(1)
                            .and_then(|previous| ordered.get(previous))
                    }
                })
        } else if forward {
            ordered
                .iter()
                .find(|(start, _, _)| *start >= playhead)
                .or_else(|| ordered.last())
        } else {
            ordered
                .iter()
                .rev()
                .find(|(start, _, _)| *start <= playhead)
                .or_else(|| ordered.first())
        };
        if let Some(&(_, _, index)) = target {
            if extend && active.is_some() {
                if selection.len() == 1 {
                    self.selection_anchor = Some(*selected);
                }
                update_selection(
                    selected,
                    selection,
                    &mut self.selection_anchor,
                    index,
                    egui::Modifiers {
                        shift: true,
                        ..Default::default()
                    },
                    project,
                    &starts,
                );
            } else {
                *selected = index;
                *selection = vec![index];
                self.selection_anchor = Some(index);
            }
            self.reveal_selection = Some(index);
        }
    }

    pub(crate) fn clear_selection(&mut self, selection: &mut Vec<usize>) {
        selection.clear();
        self.selection_anchor = None;
        self.reveal_selection = None;
    }

    #[cfg(feature = "ui-check")]
    pub(crate) fn show_rolling_for_visual_check(&mut self) {
        self.rolling = true;
    }

    #[cfg(feature = "ui-check")]
    pub(crate) fn show_slipping_for_visual_check(&mut self) {
        self.slipping = true;
    }

    #[cfg(feature = "ui-check")]
    pub(crate) fn show_sliding_for_visual_check(&mut self) {
        self.sliding = true;
    }

    fn snap_time(
        &self,
        p: &Project,
        starts: &[u64],
        index: usize,
        time: u64,
        playhead: u64,
    ) -> u64 {
        if !self.snap {
            return time;
        }
        let tolerance = (5e9 / self.zoom as f64).round() as u64;
        let mut nearest = None;
        let mut distance = tolerance.saturating_add(1);
        let mut consider = |candidate: u64| {
            let delta = time.abs_diff(candidate);
            if delta < distance {
                nearest = Some(candidate);
                distance = delta;
            }
        };
        consider(0);
        consider(playhead);
        for (i, clip) in p.clips.iter().enumerate() {
            if i != index {
                consider(starts[i]);
                consider(starts[i].saturating_add(clip.end - clip.start));
            }
        }
        nearest.filter(|_| distance <= tolerance).unwrap_or(time)
    }

    fn snap_caption_time(
        &self,
        p: &Project,
        starts: &[u64],
        from: u64,
        time: u64,
        playhead: u64,
    ) -> u64 {
        if !self.snap {
            return time;
        }
        let tolerance = (5e9 / self.zoom as f64).round() as u64;
        let mut nearest = time;
        let mut distance = tolerance.saturating_add(1);
        let mut consider = |candidate: u64| {
            let delta = time.abs_diff(candidate);
            if delta < distance {
                nearest = candidate;
                distance = delta;
            }
        };
        consider(0);
        consider(playhead);
        for (i, clip) in p.clips.iter().enumerate() {
            consider(starts[i]);
            consider(starts[i].saturating_add(clip.end - clip.start));
        }
        for caption in &p.captions {
            if caption.at != from {
                consider(caption.at);
                consider(caption.end);
            }
        }
        for marker in &p.markers {
            consider(marker.at);
        }
        if distance <= tolerance { nearest } else { time }
    }

    fn dragged_caption(
        &self,
        p: &Project,
        starts: &[u64],
        caption: &Caption,
        mode: CaptionDrag,
        pixels: f32,
        playhead: u64,
    ) -> Caption {
        let delta = (pixels as f64 * 1e9 / self.zoom as f64).round() as i128;
        let shift =
            |time: u64| -> u64 { (i128::from(time) + delta).clamp(0, i128::from(u64::MAX)) as u64 };
        let mut result = caption.clone();
        match mode {
            CaptionDrag::Move => {
                let length = caption.end - caption.at;
                let candidate = shift(caption.at).min(u64::MAX - length);
                result.at = self
                    .snap_caption_time(p, starts, caption.at, candidate, playhead)
                    .min(u64::MAX - length);
                result.end = result.at + length;
            }
            CaptionDrag::In => {
                let candidate = shift(caption.at).min(caption.end - 1);
                result.at = self
                    .snap_caption_time(p, starts, caption.at, candidate, playhead)
                    .min(caption.end - 1);
            }
            CaptionDrag::Out => {
                let candidate = shift(caption.end).max(caption.at + 1);
                result.end = self
                    .snap_caption_time(p, starts, caption.at, candidate, playhead)
                    .max(caption.at + 1);
            }
        }
        result
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, shortcuts: &Shortcuts) {
        let keys = !ui.ctx().wants_keyboard_input();
        if symbol(ui, "fit", "전체 구간 맞춤", true)
            || keys && ui.input(|i| shortcuts.matches(Action::TimelineFit, i))
        {
            self.fit = true;
        }
        if ui.small_button("+").clicked()
            || keys && ui.input(|i| shortcuts.matches(Action::TimelineZoomIn, i))
        {
            self.zoom = (self.zoom * 1.5).min(3000.);
            self.fit = false;
        }
        if ui
            .add(
                egui::Slider::new(&mut self.zoom, 0.001..=3000.)
                    .show_value(false)
                    .logarithmic(true),
            )
            .changed()
        {
            self.fit = false;
        }
        if ui.small_button("−").clicked()
            || keys && ui.input(|i| shortcuts.matches(Action::TimelineZoomOut, i))
        {
            self.zoom = (self.zoom / 1.5).max(0.001);
            self.fit = false;
        }
        ui.separator();
        let snap = ui
            .toggle_value(&mut self.snap, "스냅")
            .on_hover_text("클립 경계에 재생 헤드 정렬")
            .changed();
        if !snap && keys && ui.input(|i| shortcuts.matches(Action::ToggleSnap, i)) {
            self.snap = !self.snap;
        }
        let roll = ui
            .toggle_value(&mut self.rolling, "롤")
            .on_hover_text(
                "맞닿은 두 클립의 경계를 함께 조정합니다. Alt+드래그로도 사용할 수 있습니다.",
            )
            .changed();
        if !roll && keys && ui.input(|i| shortcuts.matches(Action::ToggleRollTool, i)) {
            self.rolling = !self.rolling;
        }
        if self.rolling {
            self.slipping = false;
            self.sliding = false;
        }
        let slip = ui
            .toggle_value(&mut self.slipping, "슬립")
            .on_hover_text("클립 위치와 길이는 유지하고 원본 구간만 이동합니다.")
            .changed();
        if !slip && keys && ui.input(|i| shortcuts.matches(Action::ToggleSlipTool, i)) {
            self.slipping = !self.slipping;
        }
        if self.slipping {
            self.rolling = false;
            self.sliding = false;
        }
        let slide = ui
            .toggle_value(&mut self.sliding, "슬라이드")
            .on_hover_text("가운데 클립의 위치를 옮기고 양옆 클립의 경계를 함께 조정합니다.")
            .changed();
        if !slide && keys && ui.input(|i| shortcuts.matches(Action::ToggleSlideTool, i)) {
            self.sliding = !self.sliding;
        }
        if self.sliding {
            self.rolling = false;
            self.slipping = false;
        }
        if ui
            .add_enabled(self.tracks < 8, egui::Button::new("+ V"))
            .on_hover_text("Add a video track")
            .clicked()
        {
            self.tracks = (self.tracks + 1).min(8);
        }
    }
    /// Paint only visible intervals. Coordinates are timeline nanoseconds.
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        p: &Project,
        selected: &mut usize,
        selection: &mut Vec<usize>,
        m: &mut Monitor,
        bin: &Bin,
    ) -> Option<Command> {
        selection.retain(|index| *index < p.clips.len());
        self.selection_anchor = self.selection_anchor.filter(|index| *index < p.clips.len());
        let mut action = None;
        let duration = p.duration();
        let extent = duration.max(
            p.markers
                .last()
                .map_or(0, |marker| marker.at.saturating_add(1)),
        );
        let starts = p.clip_starts();
        let lane = ui.available_width() - 96.;
        let video_tracks = p.track_count().max(self.tracks);
        let video_height = 76.;
        let audio_tracks = p.clips.iter().map(|c| c.audio.len()).max().unwrap_or(0);
        let audio_height = if audio_tracks == 0 {
            0.
        } else {
            ((ui.available_height() - 112.) / audio_tracks as f32).clamp(18., 44.)
        };
        let (caption_lanes, caption_count) = caption_rows(&p.captions);
        let caption_row = caption_count > 0;
        let video_top = 27. + 38. * caption_count as f32;
        let video_bottom = video_top + video_height * video_tracks as f32;
        let timeline_height = video_bottom + 5. + audio_height * audio_tracks as f32;
        if self.fit && extent > 0 {
            self.zoom = ((lane - 55.).max(40.) * 1e9 / extent as f32).max(0.001);
        }
        let width = (extent as f64 * self.zoom as f64 / 1e9) as f32;
        egui::ScrollArea::vertical()
            .id_salt("timeline-vertical")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let (labels, _) =
                        ui.allocate_exact_size(vec2(82., timeline_height), egui::Sense::hover());
                    let label_painter = ui.painter().clone();
                    let draw = |y, label: String, ink| {
                        label_painter.text(
                            labels.min + vec2(6., y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(13.),
                            ink,
                        );
                    };
                    for row in 0..caption_count {
                        draw(
                            45. + 38. * row as f32,
                            format!("T{} 자막", row + 1),
                            C::from_rgb(228, 191, 115),
                        );
                    }
                    for track in 0..video_tracks {
                        let state = p.tracks[track];
                        draw(
                            video_top + video_height * track as f32 + 17.,
                            format!("V{}", track + 1),
                            if !state.visible {
                                BORDER
                            } else if track == 0 {
                                WHITE
                            } else {
                                MUTED
                            },
                        );
                        let y = labels.top() + video_top + video_height * track as f32 + 5.;
                        let lock_rect =
                            Rect::from_min_size(pos2(labels.left() + 31., y), vec2(21., 22.));
                        if ui
                            .put(
                                lock_rect,
                                egui::Button::new(if state.locked { "잠" } else { "열" }).small(),
                            )
                            .on_hover_text(if state.locked {
                                "트랙 잠금 해제"
                            } else {
                                "트랙 잠금"
                            })
                            .clicked()
                        {
                            action = Some(Command::SetTrackState {
                                track: track as u8,
                                state: TrackState {
                                    locked: !state.locked,
                                    ..state
                                },
                            });
                        }
                        let eye_rect =
                            Rect::from_min_size(pos2(labels.left() + 56., y), vec2(21., 22.));
                        if ui
                            .put(
                                eye_rect,
                                egui::Button::new(if state.visible { "표" } else { "숨" }).small(),
                            )
                            .on_hover_text(if state.visible {
                                "영상 트랙 숨기기"
                            } else {
                                "영상 트랙 표시"
                            })
                            .clicked()
                        {
                            action = Some(Command::SetTrackState {
                                track: track as u8,
                                state: TrackState {
                                    visible: !state.visible,
                                    ..state
                                },
                            });
                        }
                    }
                    for track in 0..audio_tracks {
                        draw(
                            video_bottom + 5. + audio_height * track as f32 + 14.,
                            format!("A{}", track + 1),
                            MUTED,
                        );
                        let state = p.audio_tracks.get(track).copied().unwrap_or_default();
                        let y = labels.top() + video_bottom + 7. + audio_height * track as f32;
                        let mute_rect =
                            Rect::from_min_size(pos2(labels.left() + 31., y), vec2(21., 16.));
                        if ui
                            .put(
                                mute_rect,
                                egui::Button::new("M").small().fill(if state.mute {
                                    C::from_rgb(130, 59, 65)
                                } else {
                                    C::from_rgb(35, 40, 49)
                                }),
                            )
                            .on_hover_text("이 오디오 스트림 전체 음소거 전환")
                            .clicked()
                        {
                            action = Some(Command::SetAudioTrackState {
                                track,
                                state: AudioTrackState {
                                    mute: !state.mute,
                                    ..state
                                },
                            });
                        }
                        let solo_rect =
                            Rect::from_min_size(pos2(labels.left() + 56., y), vec2(21., 16.));
                        if ui
                            .put(
                                solo_rect,
                                egui::Button::new("S").small().fill(if state.solo {
                                    C::from_rgb(34, 128, 123)
                                } else {
                                    C::from_rgb(35, 40, 49)
                                }),
                            )
                            .on_hover_text("이 오디오 스트림을 Solo 재생에 포함/제외")
                            .clicked()
                        {
                            if m.audio != MonitorAudio::Mix {
                                m.audio = MonitorAudio::Stream(track);
                            }
                            action = Some(Command::SetAudioTrackState {
                                track,
                                state: AudioTrackState {
                                    solo: !state.solo,
                                    ..state
                                },
                            });
                        }
                    }
                    egui::ScrollArea::horizontal()
                        .id_salt("sequence")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let (rect, response) = ui.allocate_exact_size(
                                vec2((width + 30.).max(ui.available_width()), timeline_height),
                                egui::Sense::click_and_drag(),
                            );
                            if let Some(clip) =
                                response.dnd_release_payload::<opencuts_core::Clip>()
                            {
                                let mut clip = (*clip).clone();
                                if let Some(pointer) = response.interact_pointer_pos() {
                                    clip.track = (((pointer.y - (rect.top() + video_top))
                                        / video_height)
                                        .floor()
                                        .max(0.)
                                        as u8)
                                        .min((video_tracks - 1) as u8);
                                    clip.timeline_start = Some(
                                        ((pointer.x - (rect.left() + 7.)).max(0.) as f64 * 1e9
                                            / self.zoom as f64)
                                            .round() as u64,
                                    );
                                }
                                action = Some(Command::Append(clip));
                            }
                            let painter = ui.painter_at(rect);
                            let viewport = painter.clip_rect();
                            let origin = rect.left() + 7.;
                            let x = |ns: u64| origin + (ns as f64 * self.zoom as f64 / 1e9) as f32;
                            let at = |v: f32| {
                                ((v - origin).max(0.) as f64 * 1e9 / self.zoom as f64).round()
                                    as u64
                            };
                            let mut seek = None;
                            if response
                                .dnd_hover_payload::<opencuts_core::Clip>()
                                .is_some()
                            {
                                painter.rect_stroke(
                                    rect,
                                    5.,
                                    Stroke::new(2.0_f32, MINT),
                                    StrokeKind::Inside,
                                );
                            }
                            if response.drag_started()
                                && let Some(pointer) = ui.input(|i| i.pointer.press_origin())
                                && pointer.y >= rect.top() + video_top
                                && pointer.y < rect.top() + video_bottom
                            {
                                self.anchor = pointer.x;
                                let hit = p.clips.iter().enumerate().rev().find_map(|(i, c)| {
                                    let from = starts[i];
                                    let to = from + (c.end - c.start);
                                    let row_top =
                                        rect.top() + video_top + f32::from(c.track) * video_height;
                                    if pointer.x >= x(from)
                                        && pointer.x < x(to)
                                        && pointer.y >= row_top
                                        && pointer.y < row_top + video_height
                                    {
                                        Some(i)
                                    } else {
                                        None
                                    }
                                });
                                if let Some(hit) = hit {
                                    let modifiers = ui.input(|input| input.modifiers);
                                    if self.selection_press != Some(hit) {
                                        if selection.contains(&hit)
                                            && !self.slipping
                                            && !self.sliding
                                            && !modifiers.command
                                            && !modifiers.shift
                                        {
                                            *selected = hit;
                                        } else {
                                            update_selection(
                                                selected,
                                                selection,
                                                &mut self.selection_anchor,
                                                hit,
                                                modifiers,
                                                p,
                                                &starts,
                                            );
                                        }
                                    }
                                    self.selection_press = Some(hit);
                                    self.locked_drag = selection.iter().find_map(|index| {
                                        p.clips.get(*index).and_then(|clip| {
                                            p.track_locked(clip.track).then_some(clip.track)
                                        })
                                    });
                                    if self.locked_drag.is_none() && (self.rolling || modifiers.alt)
                                    {
                                        let clip = &p.clips[hit];
                                        let from = starts[hit];
                                        let to = from + clip.end - clip.start;
                                        let pair = if (pointer.x - x(from)).abs() < 9. {
                                            p.clips.iter().enumerate().find_map(|(index, other)| {
                                                (index != hit
                                                    && other.track == clip.track
                                                    && starts[index]
                                                        .saturating_add(other.end - other.start)
                                                        == from)
                                                    .then_some((index, hit))
                                            })
                                        } else if (pointer.x - x(to)).abs() < 9. {
                                            p.clips.iter().enumerate().find_map(|(index, other)| {
                                                (index != hit
                                                    && other.track == clip.track
                                                    && starts[index] == to)
                                                    .then_some((hit, index))
                                            })
                                        } else {
                                            None
                                        };
                                        if let Some((left, right)) = pair {
                                            self.drag = Some(Drag::Roll { left, right });
                                        }
                                    }
                                    if self.drag.is_none()
                                        && self.locked_drag.is_none()
                                        && self.slipping
                                        && selection.len() == 1
                                        && selection.contains(&hit)
                                    {
                                        self.drag = Some(Drag::Slip(hit));
                                    }
                                    if self.drag.is_none()
                                        && self.locked_drag.is_none()
                                        && self.sliding
                                        && selection.len() == 1
                                        && selection.contains(&hit)
                                    {
                                        let clip = &p.clips[hit];
                                        let from = starts[hit];
                                        let to = from + clip.end - clip.start;
                                        let left = p.clips.iter().enumerate().find_map(|(i, c)| {
                                            (i != hit
                                                && c.track == clip.track
                                                && starts[i].saturating_add(c.end - c.start)
                                                    == from)
                                                .then_some(i)
                                        });
                                        let right =
                                            p.clips.iter().enumerate().find_map(|(i, c)| {
                                                (i != hit
                                                    && c.track == clip.track
                                                    && starts[i] == to)
                                                    .then_some(i)
                                            });
                                        if let (Some(left), Some(right)) = (left, right) {
                                            self.drag = Some(Drag::Slide {
                                                left,
                                                middle: hit,
                                                right,
                                            });
                                        } else {
                                            self.slide_blocked = true;
                                        }
                                    }
                                    if self.drag.is_none()
                                        && !self.slide_blocked
                                        && self.locked_drag.is_none()
                                    {
                                        for (i, c) in p.clips.iter().enumerate() {
                                            let from = starts[i];
                                            let to = from + (c.end - c.start);
                                            let row_top = rect.top()
                                                + video_top
                                                + f32::from(c.track) * video_height;
                                            if selection.len() == 1
                                                && i == *selected
                                                && pointer.y >= row_top
                                                && pointer.y < row_top + video_height
                                                && x(to) - x(from) > 25.
                                                && (pointer.x - x(from)).abs() < 9.
                                            {
                                                self.drag = Some(Drag::In(i));
                                                break;
                                            }
                                            if selection.len() == 1
                                                && i == *selected
                                                && pointer.y >= row_top
                                                && pointer.y < row_top + video_height
                                                && x(to) - x(from) > 25.
                                                && (pointer.x - x(to)).abs() < 9.
                                            {
                                                self.drag = Some(Drag::Out(i));
                                                break;
                                            }
                                            if selection.contains(&i)
                                                && pointer.x >= x(from)
                                                && pointer.x < x(to)
                                                && pointer.y >= row_top
                                                && pointer.y < row_top + video_height
                                            {
                                                self.drag = Some(Drag::Move(hit));
                                                break;
                                            }
                                        }
                                    }
                                } else {
                                    self.marquee = Some(pointer);
                                    self.marquee_base = if ui.input(|input| {
                                        input.modifiers.command || input.modifiers.shift
                                    }) {
                                        selection.clone()
                                    } else {
                                        Vec::new()
                                    };
                                }
                            }
                            if duration > 0
                                && self.drag.is_none()
                                && self.caption_drag.is_none()
                                && self.marker_drag.is_none()
                                && self.locked_drag.is_none()
                                && !self.slide_blocked
                                && self.marquee.is_none()
                                && (response.clicked()
                                    || response.dragged()
                                    || ui.input(|input| input.pointer.primary_pressed())
                                        && response.contains_pointer())
                                && let Some(pointer) = response.interact_pointer_pos()
                                && !(caption_row
                                    && p.captions.iter().zip(&caption_lanes).any(
                                        |(caption, row)| {
                                            let row_top = rect.top() + 30. + 38. * *row as f32;
                                            pointer.y >= row_top
                                                && pointer.y <= row_top + 31.
                                                && pointer.x >= x(caption.at)
                                                && pointer.x
                                                    <= x(caption.end).max(x(caption.at) + 3.)
                                        },
                                    ))
                                && !(pointer.y < rect.top() + video_top
                                    && p.markers
                                        .iter()
                                        .any(|marker| (pointer.x - x(marker.at)).abs() <= 8.))
                            {
                                let clip_hit =
                                    p.clips.iter().enumerate().rev().find_map(|(i, clip)| {
                                        let start = starts[i];
                                        let row_top = rect.top()
                                            + video_top
                                            + f32::from(clip.track) * video_height;
                                        let video_hit = pointer.y >= row_top
                                            && pointer.y < row_top + video_height;
                                        let audio_hit =
                                            clip.audio.iter().enumerate().any(|(track, _)| {
                                                let audio_top = rect.top()
                                                    + video_bottom
                                                    + 5.
                                                    + audio_height * track as f32;
                                                pointer.y >= audio_top
                                                    && pointer.y < audio_top + audio_height
                                            });
                                        (pointer.x >= x(start)
                                            && pointer.x < x(start + clip.end - clip.start)
                                            && (video_hit || audio_hit))
                                            .then_some(i)
                                    });
                                if let Some(index) = clip_hit {
                                    self.selected_marker = None;
                                    self.selected_caption = None;
                                    let pressed = ui.input(|input| input.pointer.primary_pressed());
                                    let modifiers = ui.input(|input| input.modifiers);
                                    let already_selected = selection.contains(&index);
                                    if pressed
                                        && already_selected
                                        && !modifiers.command
                                        && !modifiers.shift
                                    {
                                        *selected = index;
                                    } else if self.selection_press != Some(index) {
                                        update_selection(
                                            selected,
                                            selection,
                                            &mut self.selection_anchor,
                                            index,
                                            modifiers,
                                            p,
                                            &starts,
                                        );
                                    }
                                    if pressed {
                                        if !already_selected || modifiers.command || modifiers.shift
                                        {
                                            self.selection_press = Some(index);
                                        }
                                    } else if response.clicked() {
                                        self.selection_press = None;
                                    }
                                } else if !ui.input(|input| input.pointer.primary_pressed()) {
                                    self.selected_marker = None;
                                    self.selected_caption = None;
                                    seek = Some(at(pointer.x).min(duration - 1));
                                    let timeline_top = rect.top() + video_top;
                                    if pointer.y >= timeline_top {
                                        selection.clear();
                                        self.selection_anchor = None;
                                    }
                                }
                            }
                            let tick = 10f64.powf((65. / self.zoom as f64).log10().ceil());
                            let mut t = (at(viewport.left()) as f64 / 1e9 / tick).floor() * tick;
                            let top = rect.top();
                            let bottom = top + video_bottom;
                            for row in 0..caption_count {
                                let row_top = top + 38. * row as f32;
                                painter.rect_filled(
                                    Rect::from_min_max(
                                        pos2(rect.left(), row_top + 28.),
                                        pos2(rect.right(), row_top + 63.),
                                    ),
                                    3.,
                                    C::from_rgb(42, 38, 43),
                                );
                            }
                            painter.rect_filled(
                                Rect::from_min_max(
                                    pos2(rect.left(), top + video_top),
                                    pos2(rect.right(), bottom),
                                ),
                                5.,
                                C::from_rgb(34, 38, 46),
                            );
                            if audio_tracks > 0 {
                                painter.rect_filled(
                                    Rect::from_min_max(pos2(rect.left(), bottom + 5.), rect.max),
                                    5.,
                                    C::from_rgb(30, 36, 42),
                                );
                            }
                            while t <= at(viewport.right()) as f64 / 1e9 {
                                let px = x((t * 1e9).round() as u64);
                                painter.text(
                                    pos2(px + 3., top + 2.),
                                    Align2::LEFT_TOP,
                                    format!("{:02}:{:04.1}", (t / 60.) as u64, t % 60.),
                                    FontId::monospace(10.5),
                                    MUTED,
                                );
                                for k in 0..5 {
                                    let xx = px + k as f32 * tick as f32 * self.zoom / 5.;
                                    painter.vline(
                                        xx,
                                        top + if k == 0 { 15. } else { 20. }..=top + 24.,
                                        Stroke::new(1.0_f32, BORDER),
                                    );
                                }
                                t += tick;
                            }
                            for marker in &p.markers {
                                let mx = x(marker.at);
                                if mx < viewport.left() - 8. || mx > viewport.right() + 8. {
                                    continue;
                                }
                                let area =
                                    Rect::from_center_size(pos2(mx, top + 12.), vec2(16., 24.));
                                let hit = ui
                                    .interact(
                                        area,
                                        egui::Id::new(("timeline-marker", marker.at)),
                                        egui::Sense::click_and_drag(),
                                    )
                                    .on_hover_text(format!(
                                        "{} · {} · 드래그로 이동",
                                        marker.label,
                                        clock(marker.at)
                                    ));
                                if hit.clicked() || hit.drag_started() {
                                    selection.clear();
                                    self.selection_anchor = None;
                                    self.selected_marker = Some(marker.at);
                                    self.selected_caption = None;
                                    m.seek(marker.at.min(duration.saturating_sub(1)));
                                }
                                if hit.drag_started() {
                                    self.marker_drag = Some(marker.at);
                                }
                                if self.marker_drag == Some(marker.at)
                                    && let Some(pointer) = hit.interact_pointer_pos()
                                {
                                    let to = at(pointer.x);
                                    if hit.dragged() {
                                        painter.vline(
                                            x(to),
                                            rect.y_range(),
                                            Stroke::new(2.0_f32, MINT),
                                        );
                                    }
                                    if hit.drag_stopped() && to != marker.at {
                                        action = Some(Command::MoveMarker {
                                            from: marker.at,
                                            to,
                                        });
                                    }
                                }
                                let ink = if self.selected_marker == Some(marker.at) {
                                    MINT
                                } else {
                                    C::from_rgb(233, 186, 90)
                                };
                                painter.vline(
                                    mx,
                                    top + video_top..=rect.bottom(),
                                    Stroke::new(1.0_f32, ink.gamma_multiply(0.65)),
                                );
                                painter.add(egui::Shape::convex_polygon(
                                    vec![
                                        pos2(mx - 6., top + 2.),
                                        pos2(mx + 6., top + 2.),
                                        pos2(mx + 6., top + 11.),
                                        pos2(mx, top + 18.),
                                        pos2(mx - 6., top + 11.),
                                    ],
                                    ink,
                                    Stroke::NONE,
                                ));
                                if self.selected_marker == Some(marker.at) {
                                    painter.text(
                                        pos2(mx + 9., top + 3.),
                                        Align2::LEFT_TOP,
                                        &marker.label,
                                        FontId::proportional(11.),
                                        ink,
                                    );
                                }
                            }
                            if !ui.input(|input| input.pointer.primary_down()) {
                                self.marker_drag = None;
                            }
                            for (caption, row) in p.captions.iter().zip(&caption_lanes) {
                                let row_top = top + 38. * *row as f32;
                                let item = Rect::from_min_max(
                                    pos2(x(caption.at), row_top + 30.),
                                    pos2(x(caption.end).max(x(caption.at) + 3.), row_top + 61.),
                                );
                                if !item.intersects(viewport) {
                                    continue;
                                }
                                let hit = ui
                                    .interact(
                                        item,
                                        egui::Id::new(("timeline-caption", caption.at)),
                                        egui::Sense::click_and_drag(),
                                    )
                                    .on_hover_text("자막 선택 · 가운데 이동 · 양끝 길이 조절");
                                if hit.clicked() || hit.drag_started() {
                                    self.selected_caption = Some(caption.at);
                                    self.selected_marker = None;
                                    selection.clear();
                                    self.selection_anchor = None;
                                    m.seek(caption.at.min(duration.saturating_sub(1)));
                                }
                                if hit.drag_started() {
                                    let press_x = ui
                                        .input(|input| input.pointer.press_origin())
                                        .map_or(item.center().x, |point| point.x);
                                    let mode = if item.width() >= 24. && press_x - item.left() <= 9.
                                    {
                                        CaptionDrag::In
                                    } else if item.width() >= 24. && item.right() - press_x <= 9. {
                                        CaptionDrag::Out
                                    } else {
                                        CaptionDrag::Move
                                    };
                                    self.caption_drag = Some((caption.at, mode, 0.));
                                }
                                if let Some((from, _, pixels)) = &mut self.caption_drag
                                    && *from == caption.at
                                {
                                    *pixels += hit.drag_delta().x;
                                }
                                let preview = self.caption_drag.and_then(|(from, mode, pixels)| {
                                    (from == caption.at).then(|| {
                                        self.dragged_caption(
                                            p, &starts, caption, mode, pixels, m.position,
                                        )
                                    })
                                });
                                if hit.drag_stopped() {
                                    if let Some(changed) = &preview
                                        && (changed.at != caption.at || changed.end != caption.end)
                                    {
                                        action = Some(Command::UpdateCaption {
                                            from: caption.at,
                                            caption: changed.clone(),
                                        });
                                    }
                                    self.caption_drag = None;
                                }
                                let paint_item = if let Some(changed) = &preview {
                                    Rect::from_min_max(
                                        pos2(x(changed.at), item.top()),
                                        pos2(x(changed.end).max(x(changed.at) + 3.), item.bottom()),
                                    )
                                } else {
                                    item
                                };
                                let active = self.selected_caption == Some(caption.at);
                                painter.rect_filled(
                                    paint_item,
                                    4.,
                                    if active {
                                        C::from_rgb(150, 109, 50)
                                    } else {
                                        C::from_rgb(111, 79, 48)
                                    },
                                );
                                if active {
                                    painter.rect_stroke(
                                        paint_item,
                                        4.,
                                        Stroke::new(2.0_f32, C::from_rgb(255, 213, 137)),
                                        StrokeKind::Inside,
                                    );
                                }
                                if active || hit.hovered() {
                                    painter.vline(
                                        paint_item.left() + 6.,
                                        paint_item.top() + 8. ..=paint_item.bottom() - 8.,
                                        Stroke::new(1.5_f32, C::from_rgb(255, 223, 176)),
                                    );
                                    painter.vline(
                                        paint_item.right() - 6.,
                                        paint_item.top() + 8. ..=paint_item.bottom() - 8.,
                                        Stroke::new(1.5_f32, C::from_rgb(255, 223, 176)),
                                    );
                                }
                                ui.painter_at(paint_item).text(
                                    pos2(paint_item.left() + 13., paint_item.center().y),
                                    Align2::LEFT_CENTER,
                                    caption.text.lines().next().unwrap_or_default(),
                                    FontId::proportional(12.),
                                    WHITE,
                                );
                            }
                            if !ui.input(|input| input.pointer.primary_down()) {
                                self.caption_drag = None;
                            }
                            if p.clips.is_empty() && p.captions.is_empty() {
                                painter.text(
                                    pos2(origin + 18., top + 65.),
                                    Align2::LEFT_CENTER,
                                    "미디어를 가져오면 여기에 클립이 추가됩니다",
                                    FontId::proportional(13.),
                                    MUTED,
                                );
                                return;
                            }
                            let mut selected_flags = vec![false; p.clips.len()];
                            for &index in selection.iter() {
                                selected_flags[index] = true;
                            }
                            let mut dense_selected = Vec::new();
                            for (i, c) in p.clips.iter().enumerate() {
                                let start = starts[i];
                                let end = start + (c.end - c.start);
                                let row_top = top + video_top + f32::from(c.track) * video_height;
                                let item = Rect::from_min_max(
                                    pos2(x(start), row_top),
                                    pos2(x(end), row_top + video_height - 2.),
                                );
                                let dense = item.width() < 6.;
                                let painted = if dense {
                                    Rect::from_min_max(
                                        pos2(item.left().floor(), item.top()),
                                        pos2(
                                            item.right().ceil().max(item.left().floor() + 1.),
                                            item.bottom(),
                                        ),
                                    )
                                } else {
                                    item
                                };
                                if self.reveal_selection == Some(i) {
                                    ui.scroll_to_rect(item, Some(egui::Align::Center));
                                    self.reveal_selection = None;
                                }
                                if self.snap
                                    && let Some(ns) = seek
                                    && (x(ns) - x(start)).abs() <= 5.
                                {
                                    seek = Some(start);
                                }
                                if !painted.intersects(viewport) {
                                    continue;
                                }
                                let selected = selected_flags[i];
                                let color = if c.kind == MediaKind::Audio {
                                    if selected {
                                        C::from_rgb(54, 72, 80)
                                    } else {
                                        C::from_rgb(38, 43, 51)
                                    }
                                } else if selected {
                                    C::from_rgb(18, 128, 126)
                                } else {
                                    C::from_rgb(42, 74, 107)
                                };
                                let color = if p.track_visible(c.track) {
                                    color
                                } else {
                                    color.gamma_multiply(0.45)
                                };
                                if dense {
                                    // A clip narrower than its label or thumbnail cannot show
                                    // either meaningfully. Keep its video and audio presence in
                                    // the overview without creating text and texture shapes.
                                    painter.rect_filled(painted, 0., color);
                                    if selected {
                                        dense_selected.push((
                                            c.track,
                                            painted.left(),
                                            painted.right(),
                                        ));
                                    }
                                    for (track, _) in c.audio.iter().enumerate() {
                                        let row_top = bottom + 5. + audio_height * track as f32;
                                        let row = Rect::from_min_max(
                                            pos2(painted.left(), row_top),
                                            pos2(
                                                painted.right(),
                                                (row_top + audio_height - 2.).min(rect.bottom()),
                                            ),
                                        );
                                        if row.height() > 0. {
                                            let muted = c
                                                .audio_edits
                                                .get(track)
                                                .is_some_and(|edit| edit.mute);
                                            painter.rect_filled(
                                                row,
                                                0.,
                                                if muted {
                                                    C::from_rgb(53, 48, 48)
                                                } else {
                                                    C::from_rgb(24, 70, 72)
                                                },
                                            );
                                        }
                                    }
                                    continue;
                                }
                                painter.rect_filled(item, 5., color);
                                let inside = ui.painter_at(item);
                                let art = bin.art.get(&c.path);
                                let left = item.left().max(viewport.left());
                                let right = item.right().min(viewport.right());
                                if let Some(image) = art.and_then(|a| a.image.as_ref()) {
                                    let strip = Rect::from_min_max(
                                        item.min + vec2(2., 22.),
                                        item.max - vec2(2., 2.),
                                    );
                                    let images = ui.painter_at(strip);
                                    let mut px =
                                        strip.left() + ((left - strip.left()) / 92.).floor() * 92.;
                                    while px < right {
                                        let f = ((px + 46. - item.left()) / item.width())
                                            .clamp(0., 1.)
                                            as f64;
                                        let ns = c.start as f64 + f * (c.end - c.start) as f64;
                                        let sample = (ns / c.duration as f64 * 8.) as usize;
                                        let texture = art
                                            .and_then(|a| a.film.get(sample.min(7)))
                                            .unwrap_or(image);
                                        images.image(
                                            texture.id(),
                                            Rect::from_min_size(
                                                pos2(px, strip.top()),
                                                vec2(92., 52.),
                                            ),
                                            Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
                                            C::from_gray(if p.track_visible(c.track) {
                                                205
                                            } else {
                                                90
                                            }),
                                        );
                                        px += 92.;
                                    }
                                }
                                let label = match c.kind {
                                    MediaKind::Audio => format!("AUDIO   {}", name(&c.path)),
                                    MediaKind::Image => format!("STILL   {}", name(&c.path)),
                                    MediaKind::Video => name(&c.path),
                                };
                                inside.text(
                                    pos2(left + 7., row_top + 38.),
                                    Align2::LEFT_CENTER,
                                    format!("{label}   {:.2}s", (c.end - c.start) as f64 / 1e9),
                                    FontId::proportional(12.),
                                    if p.track_visible(c.track) {
                                        WHITE
                                    } else {
                                        MUTED
                                    },
                                );
                                if selected && item.width() > 25. {
                                    if let Some(v) = response.hover_pos()
                                        && item.contains(v)
                                        && ((item.left() - v.x).abs() < 9.
                                            || (item.right() - v.x).abs() < 9.)
                                    {
                                        ui.ctx()
                                            .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                    }
                                    for x in [item.left() + 4., item.right() - 4.] {
                                        inside.rect_filled(
                                            Rect::from_center_size(
                                                pos2(x, item.center().y),
                                                vec2(8., item.height()),
                                            ),
                                            4.,
                                            MINT,
                                        );
                                        inside.vline(
                                            x,
                                            item.center().y - 8. ..=item.center().y + 8.,
                                            Stroke::new(1.4_f32, BG),
                                        );
                                    }
                                }
                                if selected {
                                    inside.rect_stroke(
                                        item,
                                        5.,
                                        Stroke::new(2.0_f32, MINT),
                                        StrokeKind::Inside,
                                    );
                                }
                                for (track, track_name) in c.audio.iter().enumerate() {
                                    let row_top = bottom + 5. + audio_height * track as f32;
                                    let row = Rect::from_min_max(
                                        pos2(item.left(), row_top),
                                        pos2(
                                            item.right(),
                                            (row_top + audio_height - 2.).min(rect.bottom()),
                                        ),
                                    );
                                    if row.height() <= 0. {
                                        continue;
                                    }
                                    let lane_color =
                                        if c.audio_edits.get(track).is_some_and(|edit| edit.mute) {
                                            C::from_rgb(53, 48, 48)
                                        } else {
                                            C::from_rgb(24, 70, 72)
                                        };
                                    painter.rect_filled(row, 4., lane_color);
                                    let audio = ui.painter_at(row);
                                    audio.text(
                                        pos2(left + 6., row.top() + 3.),
                                        Align2::LEFT_TOP,
                                        track_name,
                                        FontId::proportional(11.),
                                        if c.audio_edits.get(track).is_some_and(|edit| edit.mute) {
                                            MUTED
                                        } else {
                                            MINT
                                        },
                                    );
                                    let y = row.center().y + 7.;
                                    audio.hline(
                                        row.x_range(),
                                        y,
                                        Stroke::new(1.0_f32, C::from_rgb(50, 129, 124)),
                                    );
                                    if let Some(peaks) = art
                                        .and_then(|a| a.peaks.get(track))
                                        .filter(|p| !p.is_empty())
                                    {
                                        for px in (left as i32..right as i32).step_by(2) {
                                            let f = ((px as f32 - item.left()) / item.width())
                                                .clamp(0., 1.)
                                                as f64;
                                            let offset =
                                                c.start as f64 + f * (c.end - c.start) as f64;
                                            let bin = (offset / c.duration as f64
                                                * peaks.len() as f64)
                                                as usize;
                                            let amp = peaks[bin.min(peaks.len() - 1)].sqrt()
                                                * (row.height() * 0.38);
                                            audio.vline(
                                                px as f32,
                                                y - amp..=y + amp,
                                                Stroke::new(1.5_f32, MINT),
                                            );
                                        }
                                    }
                                }
                            }
                            dense_selected
                                .sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
                            let mut selection_run: Option<(u8, f32, f32)> = None;
                            let paint_selection = |(track, left, right): (u8, f32, f32)| {
                                let y = top + video_top + f32::from(track) * video_height;
                                let region = Rect::from_min_max(
                                    pos2(left, y),
                                    pos2(right, y + video_height - 2.),
                                );
                                if region.width() < 3. {
                                    painter.vline(
                                        region.center().x,
                                        region.y_range(),
                                        Stroke::new(2.0_f32, MINT),
                                    );
                                } else {
                                    painter.rect_stroke(
                                        region,
                                        0.,
                                        Stroke::new(2.0_f32, MINT),
                                        StrokeKind::Inside,
                                    );
                                }
                            };
                            for span in dense_selected {
                                if let Some(run) = &mut selection_run
                                    && run.0 == span.0
                                    && span.1 <= run.2
                                {
                                    run.2 = run.2.max(span.2);
                                } else {
                                    if let Some(run) = selection_run.replace(span) {
                                        paint_selection(run);
                                    }
                                }
                            }
                            if let Some(run) = selection_run {
                                paint_selection(run);
                            }
                            if let Some(drag) = self.drag
                                && let Some(pointer) = response.interact_pointer_pos()
                                && duration > 0
                            {
                                let slot = match drag {
                                    Drag::In(i) | Drag::Out(i) | Drag::Move(i) | Drag::Slip(i) => i,
                                    Drag::Roll { left, .. } => left,
                                    Drag::Slide { middle, .. } => middle,
                                };
                                if let Some(c) = p.clips.get(slot) {
                                    let distance = pointer.x - self.anchor;
                                    let shift =
                                        (distance as f64 * 1e9 / self.zoom as f64).round() as i64;
                                    let (change, head, label) = match drag {
                                        Drag::In(index) | Drag::Out(index) => {
                                            let mut a = c.start;
                                            let mut b = c.end;
                                            let from = starts[index];
                                            if matches!(drag, Drag::In(_)) {
                                                let candidate = from.saturating_add_signed(shift);
                                                let snapped = self.snap_time(
                                                    p, &starts, index, candidate, m.position,
                                                );
                                                let delta = snapped as i128 - from as i128;
                                                a = (c.start as i128 + delta)
                                                    .clamp(c.start as i128, (b - 1) as i128)
                                                    as u64;
                                            } else {
                                                b = b
                                                    .saturating_add_signed(shift)
                                                    .clamp(a + 1, c.duration);
                                                let candidate = from.saturating_add(b - a);
                                                let snapped = self.snap_time(
                                                    p, &starts, index, candidate, m.position,
                                                );
                                                b = (a + snapped.saturating_sub(from))
                                                    .clamp(a + 1, c.duration);
                                            }
                                            let timeline_start = if matches!(drag, Drag::In(_)) {
                                                from.saturating_add(a - c.start)
                                            } else {
                                                from
                                            };
                                            let ns = if matches!(drag, Drag::In(_)) {
                                                timeline_start
                                            } else {
                                                timeline_start + (b - a)
                                            };
                                            (
                                                Command::Trim {
                                                    index,
                                                    start: a,
                                                    end: b,
                                                    timeline_start,
                                                },
                                                ns,
                                                format!("{:.3}s", (b - a) as f64 / 1e9),
                                            )
                                        }
                                        Drag::Move(index) => {
                                            let mut target_track =
                                                (((pointer.y - (top + video_top)) / video_height)
                                                    .floor()
                                                    .max(0.)
                                                    as u8)
                                                    .min((video_tracks - 1) as u8);
                                            let start = starts[index].saturating_add_signed(shift);
                                            let mut start = self
                                                .snap_time(p, &starts, index, start, m.position);
                                            let change = if selection.len() > 1 {
                                                let min_start = selection
                                                    .iter()
                                                    .filter_map(|i| starts.get(*i))
                                                    .copied()
                                                    .min()
                                                    .unwrap_or(starts[index]);
                                                let delta = (start as i128 - starts[index] as i128)
                                                    .max(-(min_start as i128));
                                                start = (starts[index] as i128 + delta) as u64;
                                                let (min_track, max_track) = selection
                                                    .iter()
                                                    .filter_map(|i| p.clips.get(*i))
                                                    .map(|clip| clip.track)
                                                    .fold((u8::MAX, 0), |(min, max), track| {
                                                        (min.min(track), max.max(track))
                                                    });
                                                let track_delta =
                                                    (target_track as i16 - c.track as i16).clamp(
                                                        -(min_track as i16),
                                                        7 - max_track as i16,
                                                    );
                                                target_track = (c.track as i16 + track_delta) as u8;
                                                let placements = selection
                                                    .iter()
                                                    .filter_map(|i| {
                                                        p.clips.get(*i).map(|clip| {
                                                            (
                                                                *i,
                                                                (clip.track as i16 + track_delta)
                                                                    as u8,
                                                                (starts[*i] as i128 + delta) as u64,
                                                            )
                                                        })
                                                    })
                                                    .collect();
                                                Command::PlaceMany(placements)
                                            } else {
                                                Command::Place {
                                                    index,
                                                    track: target_track,
                                                    start,
                                                }
                                            };
                                            (
                                                change,
                                                start,
                                                format!(
                                                    "V{}   {:.2}s",
                                                    target_track + 1,
                                                    start as f64 / 1e9
                                                ),
                                            )
                                        }
                                        Drag::Roll { left, right } => {
                                            let next = &p.clips[right];
                                            let boundary = starts[right];
                                            let min_delta = (1 - (c.end - c.start) as i128)
                                                .max(-(next.start as i128));
                                            let max_delta = ((c.duration - c.end) as i128)
                                                .min((next.end - next.start - 1) as i128);
                                            let candidate = self.snap_time(
                                                p,
                                                &starts,
                                                left,
                                                boundary.saturating_add_signed(shift),
                                                m.position,
                                            );
                                            let delta = (candidate as i128 - boundary as i128)
                                                .clamp(min_delta, max_delta);
                                            let at = (boundary as i128 + delta) as u64;
                                            (
                                                Command::Roll { left, right, at },
                                                at,
                                                format!("롤   {:.3}s", at as f64 / 1e9),
                                            )
                                        }
                                        Drag::Slip(index) => {
                                            let length = c.end - c.start;
                                            let start = c
                                                .start
                                                .saturating_add_signed(shift)
                                                .min(c.duration - length);
                                            (
                                                Command::Slip { index, start },
                                                at(pointer.x),
                                                format!("슬립   {:.3}s", start as f64 / 1e9),
                                            )
                                        }
                                        Drag::Slide {
                                            left,
                                            middle,
                                            right,
                                        } => {
                                            let before = &p.clips[left];
                                            let after = &p.clips[right];
                                            let from = starts[middle];
                                            let min_delta = (1
                                                - (before.end - before.start) as i128)
                                                .max(-(after.start as i128));
                                            let max_delta = ((before.duration - before.end)
                                                as i128)
                                                .min((after.end - after.start - 1) as i128);
                                            let candidate = self.snap_time(
                                                p,
                                                &starts,
                                                middle,
                                                from.saturating_add_signed(shift),
                                                m.position,
                                            );
                                            let delta = (candidate as i128 - from as i128)
                                                .clamp(min_delta, max_delta);
                                            let start = (from as i128 + delta) as u64;
                                            (
                                                Command::Slide {
                                                    left,
                                                    middle,
                                                    right,
                                                    start,
                                                },
                                                start,
                                                format!("슬라이드   {:.3}s", start as f64 / 1e9),
                                            )
                                        }
                                    };
                                    painter.vline(
                                        x(head),
                                        rect.y_range(),
                                        Stroke::new(2.0_f32, MINT),
                                    );
                                    painter.text(
                                        pos2(pointer.x, top + 6.),
                                        Align2::CENTER_TOP,
                                        label,
                                        FontId::monospace(13.),
                                        MINT,
                                    );
                                    if response.drag_stopped() {
                                        let unchanged = match &change {
                                            Command::Place {
                                                index,
                                                track,
                                                start,
                                            } => p.clips.get(*index).is_some_and(|clip| {
                                                clip.track == *track
                                                    && starts.get(*index) == Some(start)
                                            }),
                                            Command::PlaceMany(placements) => {
                                                placements.iter().all(|(index, track, start)| {
                                                    p.clips.get(*index).is_some_and(|clip| {
                                                        clip.track == *track
                                                            && starts.get(*index) == Some(start)
                                                    })
                                                })
                                            }
                                            Command::Roll { right, at, .. } => {
                                                starts.get(*right) == Some(at)
                                            }
                                            Command::Slip { index, start } => p
                                                .clips
                                                .get(*index)
                                                .is_some_and(|clip| clip.start == *start),
                                            Command::Slide { middle, start, .. } => {
                                                starts.get(*middle) == Some(start)
                                            }
                                            _ => false,
                                        };
                                        if !unchanged {
                                            action = Some(change);
                                        }
                                    }
                                }
                            }
                            if self.slide_blocked
                                && let Some(pointer) = response.interact_pointer_pos()
                            {
                                painter.text(
                                    pos2(pointer.x, top + 6.),
                                    Align2::CENTER_TOP,
                                    "슬라이드: 양옆에 맞닿은 클립이 필요합니다",
                                    FontId::proportional(12.),
                                    MINT,
                                );
                            }
                            if let Some(track) = self.locked_drag
                                && let Some(pointer) = response.interact_pointer_pos()
                            {
                                painter.text(
                                    pos2(pointer.x, top + 6.),
                                    Align2::CENTER_TOP,
                                    format!("V{} 잠금 해제 후 편집하세요", track + 1),
                                    FontId::proportional(12.),
                                    MINT,
                                );
                            }
                            if let Some(origin) = self.marquee
                                && let Some(pointer) = response.interact_pointer_pos()
                            {
                                let bounds = Rect::from_min_max(
                                    pos2(rect.left(), rect.top() + video_top),
                                    pos2(rect.right(), rect.top() + video_bottom),
                                );
                                let marquee = Rect::from_two_pos(origin, pointer)
                                    .expand2(vec2(0., 5.))
                                    .intersect(bounds);
                                if marquee.width() > 4. && marquee.height() > 4. {
                                    let mut hits = self.marquee_base.clone();
                                    let mut included = vec![false; p.clips.len()];
                                    for &index in &hits {
                                        if let Some(slot) = included.get_mut(index) {
                                            *slot = true;
                                        }
                                    }
                                    for (index, clip) in p.clips.iter().enumerate() {
                                        let row_top = rect.top()
                                            + video_top
                                            + f32::from(clip.track) * video_height;
                                        let item = Rect::from_min_max(
                                            pos2(x(starts[index]), row_top),
                                            pos2(
                                                x(starts[index] + clip.end - clip.start),
                                                row_top + video_height - 2.,
                                            ),
                                        );
                                        if marquee.intersects(item) && !included[index] {
                                            hits.push(index);
                                        }
                                    }
                                    hits.sort_unstable();
                                    if let Some(last) = hits.last().copied() {
                                        *selected = last;
                                        self.selection_anchor = Some(last);
                                    } else {
                                        self.selection_anchor = None;
                                    }
                                    *selection = hits;
                                    painter.rect_filled(
                                        marquee,
                                        2.,
                                        C::from_rgba_unmultiplied(54, 213, 190, 34),
                                    );
                                    painter.rect_stroke(
                                        marquee,
                                        2.,
                                        Stroke::new(1.0_f32, MINT),
                                        StrokeKind::Inside,
                                    );
                                } else {
                                    *selection = self.marquee_base.clone();
                                }
                            }
                            if !ui.input(|i| i.pointer.primary_down()) {
                                self.drag = None;
                                self.slide_blocked = false;
                                self.locked_drag = None;
                                self.marquee = None;
                                self.marquee_base.clear();
                                self.selection_press = None;
                            }
                            if let Some(ns) = seek {
                                m.seek(ns);
                            }
                            let head = x(m.position);
                            if m.running()
                                && (head > viewport.right() - 4. || head < viewport.left())
                            {
                                ui.scroll_to_rect(
                                    Rect::from_center_size(pos2(head, top + 35.), vec2(3., 3.)),
                                    Some(egui::Align::Center),
                                );
                            }
                            painter.vline(head, rect.y_range(), Stroke::new(1.5_f32, WHITE));
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    pos2(head - 6., top),
                                    pos2(head + 6., top),
                                    pos2(head + 6., top + 10.),
                                    pos2(head, top + 16.),
                                    pos2(head - 6., top + 10.),
                                ],
                                WHITE,
                                Stroke::NONE,
                            ));
                        });
                });
            });
        action
    }
}
fn update_selection(
    selected: &mut usize,
    selection: &mut Vec<usize>,
    anchor: &mut Option<usize>,
    index: usize,
    modifiers: egui::Modifiers,
    project: &Project,
    starts: &[u64],
) {
    if modifiers.shift {
        let base = (*anchor)
            .filter(|value| *value < project.clips.len())
            .unwrap_or({
                if *selected < project.clips.len() {
                    *selected
                } else {
                    index
                }
            });
        let from = starts[base].min(starts[index]);
        let to = starts[base].max(starts[index]);
        let first_track = project.clips[base].track.min(project.clips[index].track);
        let last_track = project.clips[base].track.max(project.clips[index].track);
        *selection = project
            .clips
            .iter()
            .enumerate()
            .filter_map(|(slot, clip)| {
                (first_track <= clip.track
                    && clip.track <= last_track
                    && from <= starts[slot]
                    && starts[slot] <= to)
                    .then_some(slot)
            })
            .collect();
        *selected = index;
        *anchor = Some(base);
    } else if modifiers.command {
        if let Some(position) = selection.iter().position(|item| *item == index) {
            selection.remove(position);
            if *selected == index {
                *selected = selection.last().copied().unwrap_or(index);
            }
            if *anchor == Some(index) {
                *anchor = selection.last().copied();
            }
        } else {
            selection.push(index);
            selection.sort_unstable();
            *selected = index;
            *anchor = Some(index);
        }
    } else {
        *selection = vec![index];
        *selected = index;
        *anchor = Some(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
    use opencuts_core::{Adjust, Caption, Clip, Marker};

    #[test]
    fn caption_strip_click_selects_caption_and_seeks() {
        let ctx = egui::Context::default();
        let project = Project {
            clips: vec![Clip {
                timeline_start: Some(0),
                track: 0,
                kind: MediaKind::Video,
                path: std::env::current_exe().expect("test executable"),
                start: 0,
                end: 3_000_000_000,
                duration: 3_000_000_000,
                codec: "fixture".into(),
                audio: vec![],
                audio_edits: vec![],
                adjust: Adjust::default(),
            }],
            captions: vec![Caption {
                at: 1_000_000_000,
                end: 2_000_000_000,
                text: "테스트 자막".into(),
            }],
            ..Default::default()
        };
        let mut lane = Timeline {
            zoom: 100.,
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
        };
        let pointer = |pressed| {
            let pos = pos2(205., 50.);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![]);
        frame(pointer(true));
        frame(pointer(false));
        assert_eq!(lane.selected_caption, Some(1_000_000_000));
        assert!(selection.is_empty());
        assert_eq!(monitor.position, 1_000_000_000);
    }

    #[test]
    fn overlapping_captions_get_separate_selectable_rows() {
        let captions = vec![
            Caption {
                at: 0,
                end: 4_000_000_000,
                text: "긴 자막".into(),
            },
            Caption {
                at: 1_000_000_000,
                end: 2_000_000_000,
                text: "짧은 자막".into(),
            },
            Caption {
                at: 2_000_000_000,
                end: 3_000_000_000,
                text: "다음 자막".into(),
            },
        ];
        assert_eq!(caption_rows(&captions), (vec![0, 1, 1], 2));
        let ctx = egui::Context::default();
        let project = Project {
            captions,
            ..Default::default()
        };
        let mut lane = Timeline {
            zoom: 100.,
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = Vec::new();
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
            (lane.selected_caption, monitor.position)
        };
        let pointer = |y, pressed| {
            let pos = pos2(250., y);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(Vec::new());
        frame(pointer(88., true));
        let selected_row = frame(pointer(88., false));
        assert_eq!(selected_row, (Some(1_000_000_000), 1_000_000_000));
        frame(pointer(50., true));
        let selected_row = frame(pointer(50., false));
        assert_eq!(selected_row, (Some(0), 0));
    }

    #[test]
    fn caption_drag_commits_move_and_both_edge_trims() {
        fn drag(start_x: f32, end_x: f32) -> (Caption, u64) {
            let ctx = egui::Context::default();
            let project = Project {
                captions: vec![Caption {
                    at: 1_000_000_000,
                    end: 2_000_000_000,
                    text: "테스트".into(),
                }],
                ..Default::default()
            };
            let mut lane = Timeline {
                zoom: 100.,
                fit: false,
                snap: false,
                ..Default::default()
            };
            let mut selected = 0;
            let mut selection = Vec::new();
            let mut monitor = Monitor::default();
            let bin = Bin::default();
            let mut frame = |events: Vec<Event>| {
                let mut action = None;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            action = lane.draw(
                                ui,
                                &project,
                                &mut selected,
                                &mut selection,
                                &mut monitor,
                                &bin,
                            );
                        });
                    },
                );
                action
            };
            let start = pos2(start_x, 50.);
            let end = pos2(end_x, 50.);
            frame(Vec::new());
            frame(vec![
                Event::PointerMoved(start),
                Event::PointerButton {
                    pos: start,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ]);
            frame(vec![Event::PointerMoved(end)]);
            let action = frame(vec![Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }]);
            let Some(Command::UpdateCaption { from, caption }) = action else {
                panic!(
                    "caption drag from {start_x} to {end_x} must produce one update command; drag state: {:?}",
                    lane.caption_drag
                );
            };
            let updated = project
                .apply(Command::UpdateCaption { from, caption })
                .expect("drag update must pass project validation");
            let encoded = serde_json::to_vec(&updated).expect("serialize moved caption");
            let restored: Project = serde_json::from_slice(&encoded).expect("reload moved caption");
            (restored.captions[0].clone(), from)
        }

        let (moved, from) = drag(250., 300.);
        assert_eq!(from, 1_000_000_000);
        assert_eq!((moved.at, moved.end), (1_500_000_000, 2_500_000_000));
        let (in_trim, _) = drag(208., 228.);
        assert_eq!((in_trim.at, in_trim.end), (1_200_000_000, 2_000_000_000));
        let (out_trim, _) = drag(297., 277.);
        assert_eq!((out_trim.at, out_trim.end), (1_000_000_000, 1_800_000_000));
    }

    #[test]
    fn caption_only_timeline_keeps_playhead_seek_active() {
        let ctx = egui::Context::default();
        let project = Project {
            captions: vec![Caption {
                at: 0,
                end: 2_000_000_000,
                text: "자막".into(),
            }],
            ..Default::default()
        };
        let mut lane = Timeline {
            zoom: 100.,
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = Vec::new();
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
        };
        let pointer = |pressed| {
            let pos = pos2(205., 105.);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![]);
        frame(pointer(true));
        frame(pointer(false));
        assert!((950_000_000..1_100_000_000).contains(&monitor.position));
    }

    #[test]
    fn clip_selects_on_press_without_toggling_twice_or_collapsing_a_group_drag() {
        let ctx = egui::Context::default();
        let path = std::env::current_exe().expect("test executable");
        let clip = |at| Clip {
            timeline_start: Some(at),
            track: 0,
            kind: MediaKind::Video,
            path: path.clone(),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project {
            clips: vec![clip(0), clip(1_000_000_000)],
            ..Default::default()
        };
        let mut lane = Timeline {
            zoom: 100.,
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>, modifiers: Modifiers| {
            let mut action = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    modifiers,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
            (action, selected, selection.clone(), monitor.position)
        };
        let pointer = |x, pressed, modifiers| {
            let pos = pos2(x, 50.);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                },
            ]
        };
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        frame(Vec::new(), Modifiers::NONE);
        let (_, active, selected_clips, head) =
            frame(pointer(250., true, Modifiers::NONE), Modifiers::NONE);
        assert_eq!((active, selected_clips, head), (1, vec![1], 0));
        let (_, _, selected_clips, _) =
            frame(pointer(250., false, Modifiers::NONE), Modifiers::NONE);
        assert_eq!(selected_clips, vec![1]);
        let (_, _, selected_clips, _) = frame(pointer(150., true, ctrl), ctrl);
        assert_eq!(selected_clips, vec![0, 1]);
        let (_, _, selected_clips, _) = frame(pointer(150., false, ctrl), ctrl);
        assert_eq!(selected_clips, vec![0, 1]);
        let (_, _, selected_clips, _) =
            frame(pointer(250., true, Modifiers::NONE), Modifiers::NONE);
        assert_eq!(selected_clips, vec![0, 1]);
        let (_, _, selected_clips, _) =
            frame(pointer(250., false, Modifiers::NONE), Modifiers::NONE);
        assert_eq!(selected_clips, vec![1]);
        frame(pointer(150., true, ctrl), ctrl);
        frame(pointer(150., false, ctrl), ctrl);
        frame(pointer(250., true, Modifiers::NONE), Modifiers::NONE);
        let (_, _, selected_clips, _) =
            frame(vec![Event::PointerMoved(pos2(270., 50.))], Modifiers::NONE);
        assert_eq!(selected_clips, vec![0, 1]);
        let (action, _, selected_clips, _) =
            frame(pointer(270., false, Modifiers::NONE), Modifiers::NONE);
        assert!(matches!(action, Some(Command::PlaceMany(_))));
        assert_eq!(selected_clips, vec![0, 1]);
    }

    #[test]
    fn ruler_marker_click_and_drag_selects_and_moves_marker() {
        let ctx = egui::Context::default();
        let clip = Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 3_000_000_000,
            duration: 3_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project {
            clips: vec![clip],
            markers: vec![Marker {
                at: 1_000_000_000,
                label: "검토".into(),
            }],
            ..Default::default()
        };
        let mut lane = Timeline {
            zoom: 100.,
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>| {
            let mut action = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
            (
                action,
                lane.selected_marker,
                selection.clone(),
                monitor.position,
            )
        };
        let pointer = |x, pressed| {
            let pos = pos2(x, 20.);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![]);
        frame(pointer(205., true));
        let (_, marker, selection, position) = frame(pointer(205., false));
        assert_eq!(marker, Some(1_000_000_000));
        assert!(selection.is_empty());
        assert_eq!(position, 1_000_000_000);
        frame(pointer(205., true));
        frame(vec![Event::PointerMoved(pos2(255., 20.))]);
        let (action, _, _, _) = frame(pointer(255., false));
        let Some(Command::MoveMarker { from, to }) = action else {
            panic!("marker drag should emit a move command");
        };
        assert_eq!(from, 1_000_000_000);
        assert!((1_400_000_000..1_600_000_000).contains(&to));
        let moved = project.apply(Command::MoveMarker { from, to }).unwrap();
        assert_eq!(moved.markers[0].at, to);
    }

    #[test]
    fn keyboard_navigation_uses_timeline_order_on_the_active_lane() {
        let clip = |track, timeline_start| Clip {
            timeline_start: Some(timeline_start),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project {
            clips: vec![
                clip(0, 2_000_000_000),
                clip(1, 0),
                clip(0, 0),
                clip(0, 1_000_000_000),
            ],
            ..Default::default()
        };
        let mut lane = Timeline::default();
        let mut selected = 2;
        let mut selection = vec![2];
        lane.select_neighbor(&project, &mut selected, &mut selection, 0, true);
        assert_eq!(selection, [3]);
        lane.select_neighbor(&project, &mut selected, &mut selection, 0, true);
        assert_eq!(selection, [0]);
        assert_eq!(lane.reveal_selection, Some(0));
        lane.select_neighbor(&project, &mut selected, &mut selection, 0, true);
        assert_eq!(selection, [0], "end of lane does not wrap to another lane");
        lane.select_neighbor(&project, &mut selected, &mut selection, 0, false);
        assert_eq!(selection, [3]);
        selection.clear();
        lane.select_neighbor(&project, &mut selected, &mut selection, 1_500_000_000, true);
        assert_eq!(selection, [0], "no active selection starts near playhead");
    }

    #[test]
    fn keyboard_range_selection_extends_and_shrinks_without_moving_playhead() {
        let clip = |track, timeline_start| Clip {
            timeline_start: Some(timeline_start),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project {
            clips: vec![
                clip(0, 2_000_000_000),
                clip(1, 0),
                clip(0, 0),
                clip(0, 1_000_000_000),
            ],
            ..Default::default()
        };
        let mut lane = Timeline::default();
        let mut selected = 2;
        let mut selection = vec![2];
        lane.extend_to_neighbor(&project, &mut selected, &mut selection, 7, true);
        assert_eq!(selection, [2, 3]);
        lane.extend_to_neighbor(&project, &mut selected, &mut selection, 7, true);
        assert_eq!(selection, [0, 2, 3]);
        assert_eq!(selected, 0);
        lane.extend_to_neighbor(&project, &mut selected, &mut selection, 7, false);
        assert_eq!(selection, [2, 3]);
        lane.clear_selection(&mut selection);
        assert!(selection.is_empty());
        assert_eq!(lane.selection_anchor, None);
        lane.extend_to_neighbor(&project, &mut selected, &mut selection, 1_500_000_000, true);
        assert_eq!(selection, [0]);
    }

    #[test]
    fn track_header_buttons_emit_lock_and_visibility_commands() {
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let project = Project::default();
        let mut selected = 0;
        let mut selection = Vec::new();
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                events,
                ..Default::default()
            };
            let mut action = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    );
                });
            });
            action
        };
        let click = |x, y, pressed| {
            let pos = pos2(x, y);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![]);
        frame(click(50., 53., true));
        let command = frame(click(50., 53., false));
        assert!(matches!(
            command,
            Some(Command::SetTrackState { track: 0, state }) if state.locked && state.visible
        ));
        frame(click(75., 53., true));
        let command = frame(click(75., 53., false));
        assert!(matches!(
            command,
            Some(Command::SetTrackState { track: 0, state }) if !state.locked && !state.visible
        ));
    }

    #[test]
    fn audio_header_buttons_emit_bus_commands() {
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let mut project = Project::default();
        project.clips.push(opencuts_core::Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec!["Mix".into(), "Mic".into()],
            audio_edits: vec![],
            adjust: Default::default(),
        });
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut frame = |events: Vec<Event>, monitor: &mut Monitor| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                events,
                ..Default::default()
            };
            let mut action = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = lane.draw(ui, &project, &mut selected, &mut selection, monitor, &bin);
                });
            });
            action
        };
        let click = |x, y, pressed| {
            let pos = pos2(x, y);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![], &mut monitor);
        frame(click(50., 202., true), &mut monitor);
        let mute = frame(click(50., 202., false), &mut monitor);
        assert!(matches!(
            mute,
            Some(Command::SetAudioTrackState { track: 0, state }) if state.mute && !state.solo
        ));
        frame(click(75., 246., true), &mut monitor);
        let solo = frame(click(75., 246., false), &mut monitor);
        assert!(matches!(
            solo,
            Some(Command::SetAudioTrackState { track: 1, state }) if !state.mute && state.solo
        ));
        assert_eq!(monitor.audio, MonitorAudio::Stream(1));
        monitor.audio = MonitorAudio::Mix;
        frame(click(75., 246., true), &mut monitor);
        let solo = frame(click(75., 246., false), &mut monitor);
        assert!(matches!(
            solo,
            Some(Command::SetAudioTrackState { track: 1, .. })
        ));
        assert_eq!(monitor.audio, MonitorAudio::Mix);
    }

    #[test]
    fn horizontal_marquee_selects_clips_on_one_lane() {
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let mut selected = 0;
        let mut selection = Vec::new();
        let mut monitor = Monitor::default();
        monitor.position = 750_000_000;
        let bin = Bin::default();
        let source = std::env::current_exe().expect("test executable");
        let clip = |start| opencuts_core::Clip {
            timeline_start: Some(start),
            track: 0,
            kind: MediaKind::Video,
            path: source.clone(),
            start: 0,
            end: 500_000_000,
            duration: 500_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![clip(1_000_000_000), clip(2_000_000_000)],
            ..Default::default()
        };
        let frame = |events: Vec<Event>,
                     lane: &mut Timeline,
                     selected: &mut usize,
                     selection: &mut Vec<usize>,
                     monitor: &mut Monitor| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    lane.draw(ui, &project, selected, selection, monitor, &bin);
                });
            })
        };
        let output = frame(
            vec![],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        let mut bodies = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == C::from_rgb(42, 74, 107) && rect.rect.height() > 60. =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        bodies.sort_by(|left, right| left.left().total_cmp(&right.left()));
        assert_eq!(bodies.len(), 2);
        let start = pos2(bodies[0].left() - 12., bodies[0].center().y);
        let end = pos2(bodies[1].center().x, start.y);
        frame(
            vec![
                Event::PointerMoved(start),
                Event::PointerButton {
                    pos: start,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            vec![Event::PointerMoved(end)],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(selection, [0, 1]);
        frame(
            vec![Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(selection, [0, 1]);
        assert_eq!(monitor.position, 750_000_000);
    }

    #[test]
    fn later_imported_visible_clip_draws_after_an_offscreen_clip() {
        let source = std::env::current_exe().expect("test executable");
        let clip = |start| opencuts_core::Clip {
            timeline_start: Some(start),
            track: 0,
            kind: MediaKind::Video,
            path: source.clone(),
            start: 0,
            end: 500_000_000,
            duration: 500_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![clip(20_000_000_000), clip(0)],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            fit: false,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = Vec::new();
        let mut monitor = Monitor::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                lane.draw(
                    ui,
                    &project,
                    &mut selected,
                    &mut selection,
                    &mut monitor,
                    &Bin::default(),
                );
            });
        });
        let visible = output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect)
                    if rect.fill == C::from_rgb(42, 74, 107) && rect.rect.height() > 60.)
            })
            .count();
        assert_eq!(visible, 1);
    }

    #[test]
    fn shift_click_selects_by_timeline_position_instead_of_import_order() {
        let source = std::env::current_exe().expect("test executable");
        let clip = |track, start| opencuts_core::Clip {
            timeline_start: Some(start),
            track,
            kind: MediaKind::Video,
            path: source.clone(),
            start: 0,
            end: 500_000_000,
            duration: 500_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![
                clip(0, 2_000_000_000),
                clip(1, 1_000_000_000),
                clip(0, 0),
                clip(0, 1_000_000_000),
            ],
            ..Default::default()
        };
        let mut selected = 2;
        let mut selection = vec![2];
        let mut anchor = Some(2);
        update_selection(
            &mut selected,
            &mut selection,
            &mut anchor,
            0,
            Modifiers {
                shift: true,
                ..Default::default()
            },
            &project,
            &project.clip_starts(),
        );
        assert_eq!(selection, [0, 2, 3]);
        assert_eq!(selected, 0);
        assert_eq!(anchor, Some(2));
    }

    #[test]
    fn roll_tool_shortcut_toggles_the_edit_mode() {
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
            events: vec![Event::Key {
                key: egui::Key::T,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                lane.controls(ui, &Shortcuts::default());
            });
        });
        assert!(lane.rolling);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
            events: vec![Event::Key {
                key: egui::Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                lane.controls(ui, &Shortcuts::default());
            });
        });
        assert!(lane.slipping);
        assert!(!lane.rolling);
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
            modifiers,
            events: vec![Event::Key {
                key: egui::Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                lane.controls(ui, &Shortcuts::default());
            });
        });
        assert!(lane.sliding);
        assert!(!lane.slipping);
        assert!(!lane.rolling);
    }
    #[test]
    fn seek_and_drag_trim() {
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let mut project = Project::default();
        project.clips.push(opencuts_core::Clip {
            timeline_start: None,
            track: 0,
            kind: opencuts_core::MediaKind::Video,
            path: std::env::current_exe().unwrap(),
            start: 0,
            end: 4_000_000_000,
            duration: 4_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        });
        let mut action = None;
        let mut paint = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 240.))),
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(edit) = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    ) {
                        action = Some(edit);
                    }
                });
            });
            let clip = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(r) if r.fill == C::from_rgb(18, 128, 126) => Some(r.rect),
                    _ => None,
                })
                .expect("Missing clip body");
            (clip, monitor.position)
        };
        let (rect, _) = paint(vec![]);
        let click = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let ruler = pos2(rect.center().x, rect.top() - 19.);
        paint(click(ruler, true));
        let (_, time) = paint(click(ruler, false));
        assert!(time.abs_diff(2_000_000_000) < 10_000_000);
        let edge = rect.right_center() - vec2(3., 0.);
        let trim = edge - vec2(rect.width() / 4., 0.);
        paint(click(edge, true));
        paint(vec![Event::PointerMoved(trim)]);
        paint(click(trim, false));
        let Some(Command::Trim {
            index, start, end, ..
        }) = action
        else {
            panic!("Missing trim")
        };
        assert_eq!((index, start), (0, 0));
        assert!(end.abs_diff(3_000_000_000) < 10_000_000, "{end}");
    }

    #[test]
    fn dragging_a_shared_boundary_rolls_both_clips() {
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            rolling: true,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let make = |timeline_start, start, end| opencuts_core::Clip {
            timeline_start: Some(timeline_start),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().unwrap(),
            start,
            end,
            duration: 4_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![
                make(0, 0, 2_000_000_000),
                make(2_000_000_000, 1_000_000_000, 3_000_000_000),
            ],
            ..Default::default()
        };
        let mut edit = None;
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    edit = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    );
                });
            })
        };
        let output = frame(vec![]);
        let clip = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == C::from_rgb(18, 128, 126) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("selected left clip");
        let start = clip.right_center() - vec2(3., 0.);
        let end = start + vec2(60., 0.);
        frame(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        let Some(Command::Roll { left, right, at }) = edit else {
            panic!("shared edge drag did not roll")
        };
        assert_eq!((left, right), (0, 1));
        assert!(at > 2_000_000_000);
        let rolled = project.apply(Command::Roll { left, right, at }).unwrap();
        assert_eq!(rolled.clip_starts()[1], at);
        assert_eq!(rolled.clips[0].end, at);
        assert_eq!(rolled.duration(), project.duration());
    }

    #[test]
    fn dragging_a_clip_in_slip_mode_keeps_its_timeline_position() {
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            slipping: true,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let project = Project {
            clips: vec![opencuts_core::Clip {
                timeline_start: Some(1_000_000_000),
                track: 0,
                kind: MediaKind::Video,
                path: std::env::current_exe().unwrap(),
                start: 500_000_000,
                end: 1_500_000_000,
                duration: 2_500_000_000,
                codec: "fixture".into(),
                audio: vec![],
                audio_edits: vec![],
                adjust: Default::default(),
            }],
            ..Default::default()
        };
        let mut edit = None;
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    edit = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    );
                });
            })
        };
        let output = frame(vec![]);
        let clip = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == C::from_rgb(18, 128, 126) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("selected clip");
        let start = clip.center();
        let end = start + vec2(70., 0.);
        frame(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        let Some(Command::Slip { index: 0, start }) = edit else {
            panic!("clip body drag did not slip")
        };
        assert!(start > 500_000_000);
        let slipped = project.apply(Command::Slip { index: 0, start }).unwrap();
        assert_eq!(slipped.clip_starts(), project.clip_starts());
        assert_eq!(slipped.duration(), project.duration());
        assert_eq!(monitor.position, 0);
    }

    #[test]
    fn dragging_the_middle_clip_slides_both_neighbor_edges() {
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            sliding: true,
            ..Default::default()
        };
        let mut selected = 1;
        let mut selection = vec![1];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let make = |position, start, end, duration| opencuts_core::Clip {
            timeline_start: Some(position),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().unwrap(),
            start,
            end,
            duration,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![
                make(0, 0, 1_000_000_000, 2_000_000_000),
                make(1_000_000_000, 0, 1_000_000_000, 1_000_000_000),
                make(2_000_000_000, 500_000_000, 1_500_000_000, 2_000_000_000),
            ],
            ..Default::default()
        };
        let mut edit = None;
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    edit = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    );
                });
            })
        };
        let output = frame(vec![]);
        let middle = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == C::from_rgb(18, 128, 126) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("selected middle clip");
        let start = middle.center();
        let end = start + vec2(65., 0.);
        frame(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        let Some(Command::Slide {
            left: 0,
            middle: 1,
            right: 2,
            start,
        }) = edit
        else {
            panic!("middle clip drag did not slide")
        };
        assert!(start > 1_000_000_000);
        let moved = project
            .apply(Command::Slide {
                left: 0,
                middle: 1,
                right: 2,
                start,
            })
            .unwrap();
        assert_eq!(moved.clip_starts()[1], start);
        assert_eq!(moved.clips[1].start, project.clips[1].start);
        assert_eq!(moved.clips[1].end, project.clips[1].end);
        assert_eq!(moved.duration(), project.duration());
        assert_eq!(monitor.position, 0);
    }

    #[test]
    fn slide_mode_does_not_move_a_clip_without_both_neighbors() {
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            sliding: true,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        let bin = Bin::default();
        let project = Project {
            clips: vec![opencuts_core::Clip {
                timeline_start: Some(0),
                track: 0,
                kind: MediaKind::Video,
                path: std::env::current_exe().unwrap(),
                start: 0,
                end: 1_000_000_000,
                duration: 2_000_000_000,
                codec: "fixture".into(),
                audio: vec![],
                audio_edits: vec![],
                adjust: Default::default(),
            }],
            ..Default::default()
        };
        let mut frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                events,
                ..Default::default()
            };
            let mut edit = None;
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    edit = lane.draw(
                        ui,
                        &project,
                        &mut selected,
                        &mut selection,
                        &mut monitor,
                        &bin,
                    );
                });
            });
            (output, edit)
        };
        let (output, _) = frame(vec![]);
        let clip = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == C::from_rgb(18, 128, 126) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("single clip");
        let start = clip.center();
        let end = start + vec2(40., 0.);
        frame(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        let (_, drag_edit) = frame(vec![Event::PointerMoved(end)]);
        let (_, release_edit) = frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(drag_edit.is_none());
        assert!(release_edit.is_none());
        assert_eq!(monitor.position, 0);
    }

    #[test]
    fn clicking_an_overlapping_lane_selects_its_clip_without_seeking() {
        let ctx = egui::Context::default();
        let mut lane = Timeline {
            tracks: 3,
            ..Default::default()
        };
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        monitor.position = 900_000_000;
        let bin = Bin::default();
        let fixture = std::env::current_exe().unwrap();
        let clip = |track| opencuts_core::Clip {
            timeline_start: None,
            track,
            kind: MediaKind::Video,
            path: fixture.clone(),
            start: 0,
            end: 2_000_000_000,
            duration: 2_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![clip(0), clip(1)],
            ..Default::default()
        };
        let frame = |events: Vec<Event>,
                     lane: &mut Timeline,
                     selected: &mut usize,
                     selection: &mut Vec<usize>,
                     monitor: &mut Monitor| {
            let modifiers = events
                .iter()
                .filter_map(|event| match event {
                    Event::PointerButton { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .next_back()
                .unwrap_or_default();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 300.))),
                modifiers,
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    lane.draw(ui, &project, selected, selection, monitor, &bin);
                });
            })
        };
        let output = frame(
            vec![],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        let second_lane = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == C::from_rgb(42, 74, 107) && rect.rect.height() > 60. =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("V2 clip body");
        let pos = second_lane.center();
        let pointer = |pressed, modifiers| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                },
            ]
        };
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        frame(
            pointer(true, shift),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            pointer(false, shift),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(selected, 1);
        assert_eq!(selection, [0, 1]);
        assert_eq!(monitor.position, 900_000_000);
        frame(
            pointer(true, Modifiers::NONE),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            vec![Event::PointerMoved(pos + vec2(24., 0.))],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(
            selection,
            [0, 1],
            "dragging a selected clip preserves the group"
        );
        frame(
            pointer(false, Modifiers::NONE),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        let first_lane = pos2(second_lane.center().x, second_lane.top() - 76.);
        let control = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        let toggle = |pressed| {
            vec![
                Event::PointerMoved(first_lane),
                Event::PointerButton {
                    pos: first_lane,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: control,
                },
            ]
        };
        frame(
            toggle(true),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            toggle(false),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(selection, [1]);
        assert_eq!(lane.selection_anchor, Some(1));
        let blank = pos2(second_lane.center().x, second_lane.center().y + 76.);
        let clear = |pressed| {
            vec![
                Event::PointerMoved(blank),
                Event::PointerButton {
                    pos: blank,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(
            clear(true),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            clear(false),
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert!(selection.is_empty());
        monitor.position = 900_000_000;
        let start = pos2(blank.x + 25., blank.y);
        let end = pos2(first_lane.x - 25., first_lane.y);
        frame(
            vec![
                Event::PointerMoved(start),
                Event::PointerButton {
                    pos: start,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            vec![Event::PointerMoved(end)],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        frame(
            vec![Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut lane,
            &mut selected,
            &mut selection,
            &mut monitor,
        );
        assert_eq!(selection, [0, 1], "marquee crosses both video tracks");
        assert_eq!(monitor.position, 900_000_000);
    }

    #[test]
    fn snap_uses_other_clip_edges_and_can_be_disabled() {
        let mut lane = Timeline {
            zoom: 100.,
            ..Default::default()
        };
        let path = std::env::current_exe().unwrap();
        let make = |timeline_start| opencuts_core::Clip {
            timeline_start,
            track: 0,
            kind: MediaKind::Video,
            path: path.clone(),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        };
        let project = Project {
            clips: vec![make(None), make(Some(2_000_000_000))],
            ..Default::default()
        };
        let starts = project.clip_starts();
        assert_eq!(
            lane.snap_time(&project, &starts, 1, 990_000_000, 0),
            1_000_000_000
        );
        lane.snap = false;
        assert_eq!(
            lane.snap_time(&project, &starts, 1, 990_000_000, 0),
            990_000_000
        );
    }

    #[test]
    fn dense_overview_still_selects_the_clicked_clip() {
        let clip = Clip {
            timeline_start: None,
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project {
            clips: vec![clip; 1_000],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut lane = Timeline::default();
        let mut selected = 0;
        let mut selection = vec![0];
        let mut monitor = Monitor::default();
        monitor.seek(500_000_000);
        let bin = Bin::default();
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        lane.draw(
                            ui,
                            &project,
                            &mut selected,
                            &mut selection,
                            &mut monitor,
                            &bin,
                        );
                    });
                },
            );
        };
        let pos = pos2(530., 65.);
        frame(vec![]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(selection, [selected]);
        assert!((450..550).contains(&selected), "selected clip: {selected}");
        assert_eq!(monitor.position, 500_000_000);
    }

    #[test]
    #[ignore = "manual release timeline benchmark; run with --ignored --nocapture"]
    fn benchmark_timeline_frame_sizes() {
        use std::time::Instant;

        for count in [100, 1_000, 10_000] {
            let clip = Clip {
                timeline_start: None,
                track: 0,
                kind: MediaKind::Video,
                path: std::env::current_exe().expect("test executable"),
                start: 0,
                end: 1_000_000_000,
                duration: 1_000_000_000,
                codec: "fixture".into(),
                audio: vec![],
                audio_edits: vec![],
                adjust: Adjust::default(),
            };
            let project = Project {
                clips: vec![clip; count],
                ..Default::default()
            };
            for (mode, fit, select_all) in [
                ("zoomed", false, false),
                ("fit", true, false),
                ("fit-all-selected", true, true),
            ] {
                let ctx = egui::Context::default();
                let mut lane = Timeline {
                    fit,
                    ..Default::default()
                };
                let mut selected = 0;
                let mut selection = if select_all {
                    (0..count).collect()
                } else {
                    vec![0]
                };
                let mut monitor = Monitor::default();
                let bin = Bin::default();
                let mut samples = Vec::with_capacity(30);
                for iteration in 0..35 {
                    let before = Instant::now();
                    let output = ctx.run(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                lane.draw(
                                    ui,
                                    &project,
                                    &mut selected,
                                    &mut selection,
                                    &mut monitor,
                                    &bin,
                                );
                            });
                        },
                    );
                    std::hint::black_box(output.shapes.len());
                    if iteration >= 5 {
                        samples.push(before.elapsed().as_secs_f64() * 1000.);
                    }
                }
                samples.sort_by(f64::total_cmp);
                println!(
                    "timeline {count} clips {mode}: median {:.3} ms, p95 {:.3} ms",
                    samples[14], samples[28]
                );
            }
        }
    }
}
