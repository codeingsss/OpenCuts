use eframe::egui::{self, Key};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    NewProject,
    Save,
    SaveCopy,
    Open,
    Import,
    Export,
    Undo,
    Redo,
    Split,
    SplitAll,
    RippleTrimLeft,
    RippleTrimRight,
    Duplicate,
    Delete,
    PlayPause,
    PreviousFrame,
    NextFrame,
    PreviousClip,
    NextClip,
    ExtendSelectionPrevious,
    ExtendSelectionNext,
    ClearSelection,
    AddMarker,
    RemoveMarker,
    AddCaption,
    RemoveCaption,
    PreviousMarker,
    NextMarker,
    FocusPreview,
    Escape,
    TimelineStart,
    TimelineEnd,
    TimelineFit,
    TimelineZoomIn,
    TimelineZoomOut,
    ToggleSnap,
    SelectAll,
    RippleDelete,
    PreviousFiveFrames,
    NextFiveFrames,
    ToggleMute,
    Rotate90,
    Cut,
    Copy,
    Paste,
    ToggleMediaPanel,
    ToggleInspectorPanel,
    ShortcutSettings,
    RenderQueue,
    ToggleRollTool,
    ToggleSlipTool,
    ToggleSlideTool,
    ToggleTrackLock,
    ToggleTrackVisibility,
    ToggleAudioTrackMute,
    ToggleAudioTrackSolo,
}

impl Action {
    pub const ALL: [Self; 56] = [
        Self::NewProject,
        Self::Save,
        Self::SaveCopy,
        Self::Open,
        Self::Import,
        Self::Export,
        Self::Undo,
        Self::Redo,
        Self::Split,
        Self::SplitAll,
        Self::RippleTrimLeft,
        Self::RippleTrimRight,
        Self::Duplicate,
        Self::Delete,
        Self::PlayPause,
        Self::PreviousFrame,
        Self::NextFrame,
        Self::PreviousClip,
        Self::NextClip,
        Self::ExtendSelectionPrevious,
        Self::ExtendSelectionNext,
        Self::ClearSelection,
        Self::AddMarker,
        Self::RemoveMarker,
        Self::AddCaption,
        Self::RemoveCaption,
        Self::PreviousMarker,
        Self::NextMarker,
        Self::FocusPreview,
        Self::Escape,
        Self::TimelineStart,
        Self::TimelineEnd,
        Self::TimelineFit,
        Self::TimelineZoomIn,
        Self::TimelineZoomOut,
        Self::ToggleSnap,
        Self::SelectAll,
        Self::RippleDelete,
        Self::PreviousFiveFrames,
        Self::NextFiveFrames,
        Self::ToggleMute,
        Self::Rotate90,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::ToggleMediaPanel,
        Self::ToggleInspectorPanel,
        Self::ShortcutSettings,
        Self::RenderQueue,
        Self::ToggleRollTool,
        Self::ToggleSlipTool,
        Self::ToggleSlideTool,
        Self::ToggleTrackLock,
        Self::ToggleTrackVisibility,
        Self::ToggleAudioTrackMute,
        Self::ToggleAudioTrackSolo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NewProject => "새 프로젝트",
            Self::Save => "프로젝트 저장",
            Self::SaveCopy => "프로젝트 복사본 저장",
            Self::Open => "프로젝트 열기",
            Self::Import => "미디어 가져오기",
            Self::Export => "내보내기 패널",
            Self::Undo => "실행 취소",
            Self::Redo => "다시 실행",
            Self::Split => "재생 헤드에서 분할",
            Self::SplitAll => "재생 헤드에서 모든 트랙 분할",
            Self::RippleTrimLeft => "재생 헤드 왼쪽 리플 트림",
            Self::RippleTrimRight => "재생 헤드 오른쪽 리플 트림",
            Self::Duplicate => "선택 클립 복제",
            Self::Delete => "선택 클립 삭제",
            Self::PlayPause => "재생 / 일시 정지",
            Self::PreviousFrame => "이전 프레임",
            Self::NextFrame => "다음 프레임",
            Self::PreviousClip => "같은 트랙 이전 클립 선택",
            Self::NextClip => "같은 트랙 다음 클립 선택",
            Self::ExtendSelectionPrevious => "이전 클립까지 선택 확장",
            Self::ExtendSelectionNext => "다음 클립까지 선택 확장",
            Self::ClearSelection => "클립 선택 해제",
            Self::AddMarker => "재생 헤드에 마커 추가",
            Self::RemoveMarker => "선택한 마커 삭제",
            Self::AddCaption => "재생 헤드에 자막 추가",
            Self::RemoveCaption => "선택한 자막 삭제",
            Self::PreviousMarker => "이전 마커로 이동",
            Self::NextMarker => "다음 마커로 이동",
            Self::FocusPreview => "미리보기 집중",
            Self::Escape => "집중 모드 나가기",
            Self::TimelineStart => "타임라인 처음으로",
            Self::TimelineEnd => "타임라인 끝으로",
            Self::TimelineFit => "타임라인 전체 맞춤",
            Self::TimelineZoomIn => "타임라인 확대",
            Self::TimelineZoomOut => "타임라인 축소",
            Self::ToggleSnap => "타임라인 스냅 전환",
            Self::SelectAll => "타임라인 클립 모두 선택",
            Self::RippleDelete => "선택 클립 삭제 후 간격 닫기",
            Self::PreviousFiveFrames => "이전 5프레임",
            Self::NextFiveFrames => "다음 5프레임",
            Self::ToggleMute => "선택 클립 음소거 전환",
            Self::Rotate90 => "선택 클립 90도 회전",
            Self::Cut => "선택 클립 잘라내기",
            Self::Copy => "선택 클립 복사",
            Self::Paste => "재생 헤드에 붙여넣기",
            Self::ToggleMediaPanel => "미디어 패널 표시/숨기기",
            Self::ToggleInspectorPanel => "속성 패널 표시/숨기기",
            Self::ShortcutSettings => "단축키 설정 열기",
            Self::RenderQueue => "렌더 대기열 표시/숨기기",
            Self::ToggleRollTool => "롤링 편집 도구 전환",
            Self::ToggleSlipTool => "슬립 편집 도구 전환",
            Self::ToggleSlideTool => "슬라이드 편집 도구 전환",
            Self::ToggleTrackLock => "선택 클립의 영상 트랙 잠금 전환",
            Self::ToggleTrackVisibility => "선택 클립의 영상 트랙 표시 전환",
            Self::ToggleAudioTrackMute => "현재 오디오 스트림 전체 음소거 전환",
            Self::ToggleAudioTrackSolo => "현재 오디오 스트림 Solo 전환",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Binding {
    pub key: String,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Binding {
    fn new(key: &str, command: bool) -> Self {
        Self {
            key: key.into(),
            command,
            shift: false,
            alt: false,
        }
    }

    fn from_event(key: Key, modifiers: egui::Modifiers) -> Self {
        Self {
            key: format!("{key:?}"),
            command: modifiers.command,
            shift: modifiers.shift,
            alt: modifiers.alt,
        }
    }

    pub fn display(&self) -> String {
        if self.key.is_empty() {
            return "미지정".into();
        }
        let mut parts = Vec::new();
        if self.command {
            parts.push(if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            });
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }

    fn matches(&self, input: &egui::InputState) -> bool {
        let Some(key) = parse_key(&self.key) else {
            return false;
        };
        input.key_pressed(key)
            && input.modifiers.command == self.command
            && input.modifiers.shift == self.shift
            && input.modifiers.alt == self.alt
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    bindings: BTreeMap<Action, Binding>,
    #[serde(skip)]
    capturing: Option<Action>,
    #[serde(skip)]
    error: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        use Action::*;
        Self {
            bindings: BTreeMap::from([
                (NewProject, Binding::new("N", true)),
                (Save, Binding::new("S", true)),
                (
                    SaveCopy,
                    Binding {
                        key: "S".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (Open, Binding::new("O", true)),
                (Import, Binding::new("I", true)),
                (Export, Binding::new("E", true)),
                (Undo, Binding::new("Z", true)),
                (Redo, Binding::new("Y", true)),
                (Split, Binding::new("B", true)),
                (RippleTrimLeft, Binding::new("Q", false)),
                (RippleTrimRight, Binding::new("W", false)),
                (
                    SplitAll,
                    Binding {
                        key: "B".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (Duplicate, Binding::new("D", true)),
                (Delete, Binding::new("Delete", false)),
                (PlayPause, Binding::new("Space", false)),
                (PreviousFrame, Binding::new("ArrowLeft", false)),
                (NextFrame, Binding::new("ArrowRight", false)),
                (
                    PreviousClip,
                    Binding {
                        key: "ArrowLeft".into(),
                        command: false,
                        shift: false,
                        alt: true,
                    },
                ),
                (
                    NextClip,
                    Binding {
                        key: "ArrowRight".into(),
                        command: false,
                        shift: false,
                        alt: true,
                    },
                ),
                (
                    ExtendSelectionPrevious,
                    Binding {
                        key: "ArrowLeft".into(),
                        command: true,
                        shift: false,
                        alt: true,
                    },
                ),
                (
                    ExtendSelectionNext,
                    Binding {
                        key: "ArrowRight".into(),
                        command: true,
                        shift: false,
                        alt: true,
                    },
                ),
                (
                    ClearSelection,
                    Binding {
                        key: "A".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (AddMarker, Binding::new("M", true)),
                (AddCaption, Binding::new("T", true)),
                (
                    RemoveCaption,
                    Binding {
                        key: "T".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (
                    RemoveMarker,
                    Binding {
                        key: "M".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (
                    PreviousMarker,
                    Binding {
                        key: "ArrowLeft".into(),
                        command: false,
                        shift: true,
                        alt: true,
                    },
                ),
                (
                    NextMarker,
                    Binding {
                        key: "ArrowRight".into(),
                        command: false,
                        shift: true,
                        alt: true,
                    },
                ),
                (FocusPreview, Binding::new("F", false)),
                (Escape, Binding::new("Escape", false)),
                (TimelineStart, Binding::new("Home", false)),
                (TimelineEnd, Binding::new("End", false)),
                (TimelineFit, Binding::new("0", true)),
                (TimelineZoomIn, Binding::new("Plus", true)),
                (TimelineZoomOut, Binding::new("Minus", true)),
                (ToggleSnap, Binding::new("N", false)),
                (SelectAll, Binding::new("A", true)),
                (
                    RippleDelete,
                    Binding {
                        key: "D".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (
                    PreviousFiveFrames,
                    Binding {
                        key: "ArrowLeft".into(),
                        command: false,
                        shift: true,
                        alt: false,
                    },
                ),
                (
                    NextFiveFrames,
                    Binding {
                        key: "ArrowRight".into(),
                        command: false,
                        shift: true,
                        alt: false,
                    },
                ),
                (ToggleMute, Binding::new("M", false)),
                (Rotate90, Binding::new("R", false)),
                (Cut, Binding::new("X", true)),
                (Copy, Binding::new("C", true)),
                (Paste, Binding::new("V", true)),
                (ToggleMediaPanel, Binding::new("1", true)),
                (ToggleInspectorPanel, Binding::new("2", true)),
                (
                    ShortcutSettings,
                    Binding {
                        key: "K".into(),
                        command: true,
                        shift: false,
                        alt: true,
                    },
                ),
                (RenderQueue, Binding::new("J", true)),
                (ToggleRollTool, Binding::new("T", false)),
                (ToggleSlipTool, Binding::new("S", false)),
                (
                    ToggleSlideTool,
                    Binding {
                        key: "S".into(),
                        command: false,
                        shift: true,
                        alt: false,
                    },
                ),
                (ToggleTrackLock, Binding::new("L", true)),
                (
                    ToggleTrackVisibility,
                    Binding {
                        key: "H".into(),
                        command: true,
                        shift: true,
                        alt: false,
                    },
                ),
                (
                    ToggleAudioTrackMute,
                    Binding {
                        key: "M".into(),
                        command: true,
                        shift: false,
                        alt: true,
                    },
                ),
                (
                    ToggleAudioTrackSolo,
                    Binding {
                        key: "S".into(),
                        command: true,
                        shift: false,
                        alt: true,
                    },
                ),
            ]),
            capturing: None,
            error: String::new(),
        }
    }
}

impl Shortcuts {
    pub fn load() -> Self {
        let mut shortcuts: Self = std::fs::read(path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        shortcuts.complete_defaults();
        shortcuts
    }

    fn complete_defaults(&mut self) {
        let defaults = Self::default();
        for action in Action::ALL {
            if self.bindings.contains_key(&action) {
                continue;
            }
            let candidate = defaults.binding(action).clone();
            let binding = if self.bindings.values().any(|value| *value == candidate) {
                Binding::default()
            } else {
                candidate
            };
            self.bindings.insert(action, binding);
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let file = path();
        std::fs::create_dir_all(
            file.parent()
                .ok_or_else(|| anyhow::anyhow!("Missing settings folder"))?,
        )?;
        let bytes = serde_json::to_vec_pretty(self)?;
        let temp = file.with_extension("json.tmp");
        std::fs::write(&temp, bytes)?;
        std::fs::rename(temp, file)?;
        Ok(())
    }

    pub fn binding(&self, action: Action) -> &Binding {
        self.bindings
            .get(&action)
            .expect("every shortcut action has a default binding")
    }

    pub fn matches(&self, action: Action, input: &egui::InputState) -> bool {
        self.capturing.is_none() && self.binding(action).matches(input)
    }

    fn bind(&mut self, action: Action, binding: Binding) -> Result<(), String> {
        if let Some(other) = Action::ALL
            .into_iter()
            .find(|other| *other != action && self.binding(*other) == &binding)
        {
            return Err(format!(
                "{}는 이미 ‘{}’에 지정되어 있습니다.",
                binding.display(),
                other.label()
            ));
        }
        self.bindings.insert(action, binding);
        Ok(())
    }

    pub fn window(&mut self, ctx: &egui::Context, open: &mut bool) {
        let screen = ctx.screen_rect();
        let height = (screen.height() - 80.).clamp(320., 760.);
        egui::Window::new("단축키 설정")
            .open(open)
            .default_width(500.)
            .default_pos(egui::pos2(
                screen.center().x - 250.,
                screen.center().y - height / 2.,
            ))
            .max_height(height)
            .show(ctx, |ui| {
                ui.label(
                    "기록을 누른 뒤 새 키 조합을 입력하세요. Ctrl, Shift, Alt 조합을 지원합니다.",
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(height - 95.)
                    .min_scrolled_height(height - 95.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("shortcut-grid")
                            .num_columns(3)
                            .spacing([18., 4.])
                            .striped(true)
                            .show(ui, |ui| {
                                for action in Action::ALL {
                                    ui.label(action.label());
                                    if self.capturing == Some(action) {
                                        ui.label("키 입력 대기…");
                                    } else {
                                        ui.monospace(self.binding(action).display());
                                    }
                                    if ui
                                        .button(if self.capturing == Some(action) {
                                            "취소"
                                        } else {
                                            "기록"
                                        })
                                        .clicked()
                                    {
                                        self.capturing =
                                            (self.capturing != Some(action)).then_some(action);
                                        self.error.clear();
                                    }
                                    ui.end_row();
                                }
                            });
                        if !self.error.is_empty() {
                            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
                        }
                        let mut conflicts = Vec::new();
                        for (index, action) in Action::ALL.iter().enumerate() {
                            for other in &Action::ALL[index + 1..] {
                                if !self.binding(*action).key.is_empty()
                                    && self.binding(*action) == self.binding(*other)
                                {
                                    conflicts.push((*action, *other));
                                }
                            }
                        }
                        for (left, right) in conflicts {
                            ui.colored_label(
                                egui::Color32::YELLOW,
                                format!("{} · {} 단축키가 같습니다", left.label(), right.label()),
                            );
                        }
                        if ui.button("기본값 복원").clicked() {
                            *self = Self::default();
                            if let Err(error) = self.save() {
                                self.error = error.to_string();
                            }
                        }
                        if let Some(action) = self.capturing
                            && let Some((key, modifiers)) = ctx.input(|input| {
                                input.events.iter().find_map(|event| match event {
                                    egui::Event::Key {
                                        key,
                                        pressed: true,
                                        modifiers,
                                        ..
                                    } => Some((*key, *modifiers)),
                                    _ => None,
                                })
                            })
                        {
                            match self.bind(action, Binding::from_event(key, modifiers)) {
                                Ok(()) => {
                                    self.capturing = None;
                                    self.error.clear();
                                    if let Err(error) = self.save() {
                                        self.error = error.to_string();
                                    }
                                }
                                Err(error) => self.error = error,
                            }
                        }
                    });
            });
    }
}

fn path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenCuts")
        .join("shortcuts.json")
}

fn parse_key(value: &str) -> Option<Key> {
    Key::from_name(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_recorded_key_names_parse() {
        let shortcuts = Shortcuts::default();
        assert_eq!(shortcuts.binding(Action::Save).display(), "Ctrl+S");
        assert_eq!(shortcuts.binding(Action::NewProject).display(), "Ctrl+N");
        assert_eq!(
            shortcuts.binding(Action::SaveCopy).display(),
            "Ctrl+Shift+S"
        );
        assert_eq!(
            shortcuts.binding(Action::ToggleMediaPanel).display(),
            "Ctrl+1"
        );
        assert_eq!(
            shortcuts.binding(Action::ShortcutSettings).display(),
            "Ctrl+Alt+K"
        );
        assert_eq!(parse_key("1"), Some(Key::Num1));
        assert_eq!(shortcuts.binding(Action::SelectAll).display(), "Ctrl+A");
        assert_eq!(
            shortcuts.binding(Action::SplitAll).display(),
            "Ctrl+Shift+B"
        );
        assert_eq!(shortcuts.binding(Action::Cut).display(), "Ctrl+X");
        assert_eq!(shortcuts.binding(Action::Copy).display(), "Ctrl+C");
        assert_eq!(shortcuts.binding(Action::Paste).display(), "Ctrl+V");
        assert_eq!(
            shortcuts.binding(Action::RippleDelete).display(),
            "Ctrl+Shift+D"
        );
        assert_eq!(shortcuts.binding(Action::PlayPause).display(), "Space");
        assert_eq!(
            shortcuts.binding(Action::PreviousClip).display(),
            "Alt+ArrowLeft"
        );
        assert_eq!(
            shortcuts.binding(Action::NextClip).display(),
            "Alt+ArrowRight"
        );
        assert_eq!(
            shortcuts.binding(Action::ExtendSelectionNext).display(),
            "Ctrl+Alt+ArrowRight"
        );
        assert_eq!(
            shortcuts.binding(Action::ExtendSelectionPrevious).display(),
            "Ctrl+Alt+ArrowLeft"
        );
        assert_eq!(
            shortcuts.binding(Action::ClearSelection).display(),
            "Ctrl+Shift+A"
        );
        assert_eq!(shortcuts.binding(Action::AddMarker).display(), "Ctrl+M");
        assert_eq!(shortcuts.binding(Action::AddCaption).display(), "Ctrl+T");
        assert_eq!(
            shortcuts.binding(Action::RemoveCaption).display(),
            "Ctrl+Shift+T"
        );
        assert_eq!(
            shortcuts.binding(Action::RemoveMarker).display(),
            "Ctrl+Shift+M"
        );
        assert_eq!(
            shortcuts.binding(Action::PreviousMarker).display(),
            "Shift+Alt+ArrowLeft"
        );
        assert_eq!(
            shortcuts.binding(Action::NextMarker).display(),
            "Shift+Alt+ArrowRight"
        );
        assert_eq!(shortcuts.binding(Action::ToggleRollTool).display(), "T");
        assert_eq!(shortcuts.binding(Action::ToggleSlipTool).display(), "S");
        assert_eq!(
            shortcuts.binding(Action::ToggleSlideTool).display(),
            "Shift+S"
        );
        assert_eq!(
            shortcuts.binding(Action::ToggleTrackLock).display(),
            "Ctrl+L"
        );
        assert_eq!(
            shortcuts.binding(Action::ToggleTrackVisibility).display(),
            "Ctrl+Shift+H"
        );
        assert_eq!(
            shortcuts.binding(Action::ToggleAudioTrackMute).display(),
            "Ctrl+Alt+M"
        );
        assert_eq!(
            shortcuts.binding(Action::ToggleAudioTrackSolo).display(),
            "Ctrl+Alt+S"
        );
        assert_eq!(parse_key("ArrowRight"), Some(Key::ArrowRight));
        assert_eq!(parse_key("F12"), Some(Key::F12));
        assert_eq!(parse_key("NotAKey"), None);
        let recorded = Binding::from_event(
            Key::K,
            egui::Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        );
        assert_eq!(recorded.display(), "Ctrl+K");
        assert_eq!(parse_key(&recorded.key), Some(Key::K));
        let serialized = serde_json::to_vec(&shortcuts).unwrap();
        let restored: Shortcuts = serde_json::from_slice(&serialized).unwrap();
        for action in Action::ALL {
            assert_eq!(shortcuts.binding(action), restored.binding(action));
        }
    }

    #[test]
    fn command_and_plain_bindings_match_distinct_input() {
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut shortcuts = Shortcuts::default();
        shortcuts
            .bindings
            .insert(Action::Save, Binding::new("K", true));
        let input = egui::RawInput {
            modifiers,
            events: vec![egui::Event::Key {
                key: Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            assert!(ctx.input(|i| shortcuts.matches(Action::Save, i)));
            assert!(!ctx.input(|i| Binding::new("K", false).matches(i)));
        });
    }

    #[test]
    fn duplicate_binding_is_rejected_without_changing_existing_keys() {
        let mut shortcuts = Shortcuts::default();
        for (index, action) in Action::ALL.into_iter().enumerate() {
            for other in &Action::ALL[index + 1..] {
                assert_ne!(shortcuts.binding(action), shortcuts.binding(*other));
            }
        }
        let original = shortcuts.binding(Action::NextClip).clone();
        let duplicate = shortcuts.binding(Action::PreviousClip).clone();
        assert!(shortcuts.bind(Action::NextClip, duplicate).is_err());
        assert_eq!(shortcuts.binding(Action::NextClip), &original);
    }

    #[test]
    fn old_custom_shortcut_is_kept_when_a_new_default_would_conflict() {
        let mut shortcuts = Shortcuts::default();
        let new_default = shortcuts.binding(Action::AddCaption).clone();
        shortcuts.bindings.remove(&Action::AddCaption);
        shortcuts.bindings.insert(Action::Save, new_default.clone());
        shortcuts.complete_defaults();
        assert_eq!(shortcuts.binding(Action::Save), &new_default);
        assert_eq!(shortcuts.binding(Action::AddCaption).display(), "미지정");
        assert_eq!(
            shortcuts.binding(Action::RemoveCaption).display(),
            "Ctrl+Shift+T"
        );
    }
}
