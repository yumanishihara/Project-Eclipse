//! Which models suit this computer, and what happens with a downloaded one.

use super::*;
use crate::inference::resources::{needs, plan, MemorySample, Request};
use crate::inference::{DeviceReport, Layout};
use crate::library::{Library, Model, MODELS, PROPOSED_FROM, RECOMMENDED, TEST_DECISIONS};
use crate::ui::{CatalogModel, Fit};

/// RAM that the system and a browser need anyway.
const SYSTEM_MIB: u64 = 3 * 1024;

fn request<'a>(settings: &'a Settings, model: &Model) -> Request<'a> {
    Request {
        mode: settings.model.backend,
        resources: &settings.resources,
        model_mib: model.megabytes * 1_000_000 / (1024 * 1024),
        layout: Layout::default(),
        context_tokens: settings.model.context_tokens,
        gpu_layers: None,
        pinned_runtime: settings.model.runtime_path.is_none(),
    }
}

/// How the model would run on this computer when nothing else needs much memory. Uses the same
/// calculation as the start of a model, which looks at the free memory of that moment.
fn fit(settings: &Settings, model: &Model, memory: &MemorySample, report: &DeviceReport) -> Fit {
    let mut report = report.clone();
    for device in &mut report.devices {
        // The desktop and the driver always use some of it.
        device.free_mib = device.total_mib / 10 * 9;
    }
    let memory = MemorySample {
        ram_available_mib: memory.ram_total_mib.saturating_sub(SYSTEM_MIB),
        // Whether it fits does not depend on how busy the computer is now.
        pressure: None,
        ..*memory
    };
    match plan(&request(settings, model), &memory, &report).ok().and_then(|plan| plan.attempts.into_iter().next()) {
        None => Fit::No,
        Some(attempt) => match attempt.device {
            None => Fit::Cpu,
            Some(device) if attempt.whole || device.is_integrated() => Fit::Gpu,
            Some(_) => Fit::Shared,
        },
    }
}

impl Engine {
    pub(super) fn catalog(&self, settings: &Settings, report: Option<&DeviceReport>) -> Vec<CatalogModel> {
        let memory = self.manager.memory();
        let mut models: Vec<_> = MODELS
            .iter()
            .map(|model| {
                let stored = self.library.stored(model);
                let path = stored.finished.map(|path| path.to_string_lossy().into_owned());
                let (ram_mib, vram_mib) = needs(&request(settings, model));
                CatalogModel {
                    key: model.key,
                    name: model.name,
                    parameters: model.parameters,
                    quantization: model.quantization,
                    license: model.license,
                    megabytes: model.megabytes,
                    ram_mib,
                    vram_mib,
                    correct: model.correct,
                    decisions: TEST_DECISIONS,
                    tested_in_eclipse: model.tested_in_eclipse,
                    caution: model.caution,
                    recommended: model.key == RECOMMENDED,
                    alternative: false,
                    fit: report.map(|report| fit(settings, model, &memory, report)),
                    selected: path.is_some() && path == settings.model.model_path,
                    installed: path.is_some(),
                    partial_bytes: stored.partial,
                }
            })
            .collect();
        // The recommendation does not change. If it cannot run here, the best that can is named.
        if models[0].fit == Some(Fit::No) {
            let runs = |model: &&mut CatalogModel| model.fit.is_some_and(|fit| fit != Fit::No);
            if let Some(model) = models.iter_mut().filter(|model| model.correct >= PROPOSED_FROM).find(runs) {
                model.alternative = true;
            }
        }
        models
    }

    /// Looks for GPUs without loading a model.
    pub(super) async fn check_hardware_when_asked(self: Arc<Self>) {
        loop {
            self.look_for_hardware.notified().await;
            let config = self.lock().state.settings.model.clone();
            let report = self.manager.devices(&config).await;
            self.lock().hardware = Some(report);
            self.changes.send_modify(|count| *count += 1);
        }
    }

    pub(super) async fn download_models(self: Arc<Self>) {
        self.library
            .run(|_, path| {
                // The user asked for this model by downloading it. A file that they chose
                // meanwhile is not replaced.
                let inner = self.lock();
                let unchanged = inner.state.settings.model.model_path == inner.model_before_download;
                drop(inner);
                if unchanged {
                    let (running, guided) = {
                        let inner = self.lock();
                        (inner.locked(), !inner.state.setup.finished)
                    };
                    match self.set_model_path(path) {
                        Ok(()) => {
                            self.tell_news("The model was downloaded.");
                            if guided {
                                let _ = self.apply(UiAction::TestModel {});
                            }
                        }
                        Err(_) if running => self.set_notice(
                            "The model was downloaded. You can choose it in the settings after this session.".into(),
                        ),
                        Err(message) => self.set_notice(message),
                    }
                }
            })
            .await;
    }

    pub(super) fn change_library(&self, inner: &mut Inner, action: LibraryAction) -> Result<(), String> {
        match action {
            LibraryAction::Download(key) => {
                self.library.start(&key)?;
                inner.model_before_download = inner.state.settings.model.model_path.clone();
            }
            LibraryAction::Use(key) => {
                let model = crate::library::by_key(&key).ok_or("This model is not on the list.")?;
                let path = self.library.stored(model).finished.ok_or("This model is not on this computer.")?;
                crate::inference::gguf::inspect(&path)?;
                inner.state.settings.model.model_path = Some(path.to_string_lossy().into_owned());
                inner.retry += 1;
            }
            LibraryAction::Remove(key) => {
                let model = crate::library::by_key(&key).ok_or("This model is not on the list.")?;
                let path = self.library.stored(model).finished.map(|path| path.to_string_lossy().into_owned());
                if path.is_some() && path == inner.state.settings.model.model_path {
                    return Err("This model is in use. Choose another one or remove it above first.".into());
                }
                self.library.remove(&key)?;
            }
        }
        Ok(())
    }
}

pub(super) enum LibraryAction {
    Download(String),
    Use(String),
    Remove(String),
}

pub(super) fn library(folder: std::path::PathBuf, changes: watch::Sender<u64>) -> Library {
    let library = Library::new(folder, Box::new(move || changes.send_modify(|count| *count += 1)));
    // Tests of the user interface download from a server on this computer.
    #[cfg(feature = "mock-provider")]
    if let Ok(source) = std::env::var("ECLIPSE_TEST_MODEL_SOURCE") {
        return library.with_source(&source);
    }
    library
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inference::Device;

    #[test]
    fn each_model_is_compared_with_the_computer() {
        let gpu = |name: &str, total| DeviceReport {
            devices: vec![Device { id: "Vulkan0".into(), name: name.into(), total_mib: total, free_mib: 0 }],
            problem: None,
        };
        let none = DeviceReport::default();
        let ram = |gib: u64| MemorySample { ram_total_mib: gib * 1024, ..Default::default() };
        let settings = Settings::default();
        let of = |key: &str, gib, report: &DeviceReport| {
            fit(&settings, crate::library::by_key(key).unwrap(), &ram(gib), report)
        };
        let rtx = "NVIDIA GeForce RTX 5050";
        assert_eq!(of("qwen3.5-4b", 8, &gpu(rtx, 8151)), Fit::Gpu, "little RAM does not exclude the GPU");
        assert_eq!(of("qwen3.5-9b", 16, &gpu(rtx, 8151)), Fit::Gpu);
        assert_eq!(of("qwen3.5-9b", 16, &gpu(rtx, 6144)), Fit::Shared);
        assert_eq!(of("qwen3.5-4b", 16, &gpu(rtx, 4096)), Fit::Shared);
        assert_eq!(of("qwen3.5-4b", 16, &none), Fit::Cpu);
        assert_eq!(of("qwen3.5-9b", 8, &none), Fit::No);
        assert_eq!(of("qwen3.5-4b", 4, &none), Fit::No);
        // Unified memory is counted once.
        assert_eq!(of("qwen3.5-4b", 16, &gpu("Apple M2", 11000)), Fit::Gpu);
        assert_eq!(of("qwen3.5-9b", 8, &gpu("Apple M2", 5461)), Fit::No);
        // The small ones fit where the recommended one does not.
        for key in ["qwen3.5-2b", "qwen3.5-0.8b"] {
            assert_eq!(of(key, 8, &gpu("Apple M1", 5461)), Fit::Gpu);
            assert_eq!(of(key, 8, &gpu(rtx, 4096)), Fit::Gpu);
            assert!(crate::library::by_key(key).unwrap().correct < PROPOSED_FROM, "offered, but not proposed");
        }
        assert_eq!(of("qwen3.5-0.8b", 6, &none), Fit::Cpu);
    }
}
