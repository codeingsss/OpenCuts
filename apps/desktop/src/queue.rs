use eframe::egui;
use opencuts_core::Project;
use opencuts_media::{Settings, Tools};
use std::{collections::VecDeque, path::PathBuf, sync::mpsc};

struct Job {
    project: Project,
    settings: Settings,
    path: PathBuf,
}
#[derive(Default)]
pub struct Queue {
    jobs: VecDeque<Job>,
    running: Option<(PathBuf, mpsc::Receiver<String>)>,
    results: VecDeque<String>,
}
impl Queue {
    pub fn enqueue(&mut self, project: Project, settings: Settings, path: PathBuf) {
        self.jobs.push_back(Job {
            project,
            settings,
            path,
        });
    }
    pub fn results_empty(&self) -> bool {
        self.results.is_empty()
    }
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.jobs.is_empty()
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        if let Some((_, rx)) = &self.running {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                result => {
                    self.results
                        .push_front(result.unwrap_or_else(|_| "렌더 프로세스 연결 끊김".into()));
                    self.results.truncate(20);
                    self.running = None;
                }
            }
        }
        if let Some(job) = self.jobs.pop_front() {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            self.running = Some((job.path.clone(), rx));
            std::thread::spawn(move || {
                let result = if job.project.clips.is_empty() {
                    Err(anyhow::anyhow!("Empty timeline"))
                } else {
                    Tools::discover()
                        .and_then(|tools| tools.render(&job.project, &job.settings, &job.path))
                };
                let status = match result {
                    Ok(()) => "저장 완료".into(),
                    Err(e) => format!("오류  {e:#}"),
                };
                let _ = tx.send(format!("{}  {status}", job.path.display()));
                ctx.request_repaint();
            });
        }
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        if let Some((path, _)) = &self.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("내보내는 중   {}", path.display()));
            });
        }
        let mut remove = None;
        for (i, job) in self.jobs.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button("대기 취소").clicked() {
                    remove = Some(i);
                }
                ui.label(job.path.display().to_string());
            });
        }
        if let Some(i) = remove {
            self.jobs.remove(i);
        }
        for result in &self.results {
            ui.label(result);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_job_releases_next_slot() {
        let mut q = Queue::default();
        let ctx = egui::Context::default();
        for name in ["one.mp4", "two.mp4"] {
            q.enqueue(Project::default(), Settings::default(), name.into());
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while q.busy() {
            assert!(std::time::Instant::now() < deadline);
            q.update(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(q.results.len(), 2);
        assert!(q.results[0].starts_with("two.mp4"));
        assert!(q.results[1].starts_with("one.mp4"));
    }
}
