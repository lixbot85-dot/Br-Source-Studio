#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{bail, Context, Result};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

// ---------- State (compartilhado com o original via state.json) ----------

#[derive(Serialize, Deserialize, Default)]
struct State {
    builds: BTreeMap<String, BuildState>,
    default_build: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct BuildState {
    patched: bool,
    patcher_hash: Option<String>,
    original_hash: Option<String>,
}

fn exe_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("falha ao obter path do exe")?;
    Ok(exe.parent().context("exe sem parent")?.to_path_buf())
}

fn state_path(root: &Path) -> PathBuf {
    root.join("state.json")
}

#[allow(dead_code)]
fn load_state(root: &Path) -> State {
    let p = state_path(root);
    if !p.exists() {
        return State::default();
    }
    fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

#[allow(dead_code)]
fn save_state(root: &Path, s: &State) -> Result<()> {
    fs::write(state_path(root), serde_json::to_string_pretty(s)?)?;
    Ok(())
}

// ---------- Helpers ----------

fn find_builds(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    if n.starts_with("version-") {
                        out.push(n.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out
}

fn hash_file(p: &Path) -> Result<String> {
    let data = fs::read(p)?;
    let mut h: u64 = 0xcbf29ce484222325;
    for b in &data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    Ok(format!("{:016x}", h))
}

fn is_patched(dir: &Path) -> bool {
    dir.join("WebView2LoaderBK.dll").exists()
}

fn patch_build(root: &Path, name: &str) -> Result<()> {
    let dir = root.join(name);
    if !dir.is_dir() {
        bail!("build '{}' nao encontrada em {}", name, root.display());
    }

    let dll = dir.join("WebView2Loader.dll");
    let bk = dir.join("WebView2LoaderBK.dll");

    let patcher = root.join("bin").join("patcher").join("WebView2Loader.dll");
    let studiooffline = root.join("bin").join("patcher").join("studio_offline.dll");

    if !patcher.exists() {
        bail!("patcher nao encontrado: {}", patcher.display());
    }

    if !studiooffline.exists() {
        bail!("studio_offline.dll nao encontrada: {}", studiooffline.display());
    }

    if bk.exists() {
        bail!("ja patchada (backup existe)");
    }

    if !dll.exists() {
        bail!("WebView2Loader.dll ausente em {}", dir.display());
    }

    let offline_dest = dir.join("studio_offline.dll");

    if offline_dest.exists() {
        bail!("studio_offline.dll ja existe na build");
    }

    // Patchar o studio e facil... por enquanto.
    fs::rename(&dll, &bk)?;
    
    if let Err(e) = fs::copy(&patcher, &dll) {
        let _ = fs::rename(&bk, &dll);
        bail!("falha ao instalar patcher: {}", e);
    }
    
    if let Err(e) = fs::copy(&studiooffline, &offline_dest) {
        let _ = fs::remove_file(&dll);
        let _ = fs::rename(&bk, &dll);
        bail!("falha ao copiar studio_offline.dll: {}", e);
    }

    Ok(())
}

fn unpatch_build(root: &Path, name: &str) -> Result<()> {
    let dir = root.join(name);
    let dll = dir.join("WebView2Loader.dll");
    let bk = dir.join("WebView2LoaderBK.dll");
    let sf = dir.join("studio_offline.dll");

    // safffff
    if !bk.exists() {
        bail!("build '{}' nao esta patchada", name);
    }
    if dll.exists() {
        let _ = fs::remove_file(&dll);
    }

    // remove a dll nessa porcaria
    if sf.exists() {
        let _ = fs::remove_file(&sf);
    }

    fs::rename(&bk, &dll)?;
    Ok(())
}

fn resolve_backend(root: &Path) -> Result<PathBuf> {
    let ssbe = root.join("bin").join("Backend").join("SSBE.exe");
    if ssbe.exists() {
        return Ok(ssbe);
    }
    let p = root.join("bin").join("Backend").join("studio_offline_server.exe");
    if p.exists() {
        return Ok(p);
    }
    bail!("backend nao encontrado em bin/Backend")
}

fn spawn_backend(exe: &Path, mode: &str, dev: bool) -> Result<Child> {
    let mut c = Command::new(exe);
    c.arg("--mode").arg(mode);
    if dev {
        c.arg("--dev");
    }
    Ok(c.stdout(Stdio::inherit()).stderr(Stdio::inherit()).spawn()?)
}

// ---------- App ----------

struct UiApp {
    root: PathBuf,
    builds: Vec<String>,
    selected: Option<String>,
    mode: String,
    dev: bool,
    status: String,
    backend: Option<Child>,
}

impl UiApp {
    fn new(root: PathBuf) -> Self {
        let builds = find_builds(&root);
        Self {
            root,
            builds,
            selected: None,
            mode: "normal".into(),
            dev: false,
            status: String::new(),
            backend: None,
        }
    }

    fn refresh(&mut self) {
        self.builds = find_builds(&self.root);
    }

    fn run_selected(&mut self) {
        let Some(name) = self.selected.clone() else {
            self.status = "selecione uma build".into();
            return;
        };
        let dir = self.root.join(&name);
        let studio = dir.join("RobloxStudioBeta.exe");
        if !studio.exists() {
            self.status = "RobloxStudioBeta.exe ausente".into();
            return;
        }
        let backend = match resolve_backend(&self.root) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("backend: {e}");
                return;
            }
        };
        match spawn_backend(&backend, &self.mode, self.dev) {
            Ok(child) => self.backend = Some(child),
            Err(e) => {
                self.status = format!("backend falhou: {e}");
                return;
            }
        }
        match Command::new(&studio).current_dir(&dir).spawn() {
            Ok(_) => self.status = format!("rodando {}", name),
            Err(e) => self.status = format!("studio falhou: {e}"),
        }
    }
}

impl eframe::App for UiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("SourceStudio UI");
            ui.separator();

            ui.horizontal(|ui| {
                if ui.button("Atualizar lista").clicked() {
                    self.refresh();
                }
                ui.label(format!("root: {}", self.root.display()));
            });

            ui.separator();
            ui.label("Builds:");
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for b in &self.builds {
                        let sel = self.selected.as_deref() == Some(b.as_str());
                        let patched = is_patched(&self.root.join(b));
                        let label = if patched {
                            format!("{b}  [patchada]")
                        } else {
                            b.clone()
                        };
                        if ui.selectable_label(sel, label).clicked() {
                            self.selected = Some(b.clone());
                        }
                    }
                });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("modo:");
                ui.text_edit_singleline(&mut self.mode);
                ui.checkbox(&mut self.dev, "dev");
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Patch").clicked() {
                    if let Some(n) = self.selected.clone() {
                        self.status = match patch_build(&self.root, &n) {
                            Ok(_) => format!("{} patchada", n),
                            Err(e) => format!("erro: {e}"),
                        };
                    }
                }
                if ui.button("Unpatch").clicked() {
                    if let Some(n) = self.selected.clone() {
                        self.status = match unpatch_build(&self.root, &n) {
                            Ok(_) => format!("{} restaurada", n),
                            Err(e) => format!("erro: {e}"),
                        };
                    }
                }
                if ui.button("Run").clicked() {
                    self.run_selected();
                }
            });

            ui.separator();
            ui.label(&self.status);
        });
    }

    fn on_exit(&mut self) {
        if let Some(mut c) = self.backend.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn main() -> eframe::Result {
    let root = exe_dir().unwrap_or_else(|_| PathBuf::from("."));
    eframe::run_native(
        "SourceStudio UI",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| Ok(Box::new(UiApp::new(root)))),
    )
}