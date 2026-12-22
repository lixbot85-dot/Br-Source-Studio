use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

// ---------- CLI ----------

#[derive(Parser, Debug)]
#[command(name = "SourceStudio", disable_version_flag = true, about = "Nova era de emular o Roblox Studio")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    #[arg(long)]
    version: Option<String>,

    #[arg(long, default_value = "normal")]
    mode: String,

    #[arg(long)]
    dev: bool,

    /// Backend custom (default: bin/Backend/studio_offline_server.exe)
    #[arg(long)]
    backend: Option<PathBuf>,

    #[arg(long)]
    no_studio: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    List,
    Select { name: String },
    /// Aplica patch na build
    Patch { name: String },
    Unpatch { name: String },

    /// Inicia build (default se nada for passado)
    Run {
        #[arg(long)]
        version: Option<String>,
    },
}

// ---------- State ----------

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

// ---------- Helpers ----------

fn exe_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("falha ao obter path do exe")?;
    Ok(exe.parent().context("exe sem parent")?.to_path_buf())
}

fn state_path(root: &Path) -> PathBuf {
    root.join("state.json")
}

fn load_state(root: &Path) -> Result<State> {
    let p = state_path(root);
    if !p.exists() {
        return Ok(State::default());
    }
    let txt = fs::read_to_string(&p).with_context(|| format!("falha ao ler {}", p.display()))?;
    Ok(serde_json::from_str(&txt).unwrap_or_default())
}

fn save_state(root: &Path, state: &State) -> Result<()> {
    let p = state_path(root);
    let txt = serde_json::to_string_pretty(state)?;
    fs::write(&p, txt).with_context(|| format!("falha ao gravar {}", p.display()))?;
    Ok(())
}

fn find_builds(root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).context("falha ao listar raiz")? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                if name.starts_with("version-") {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

fn find_build(root: &Path, name: &str) -> Result<PathBuf> {
    let p = root.join(name);
    if !p.is_dir() {
        bail!("build '{}' nao encontrada em {}", name, root.display());
    }
    Ok(p)
}

fn resolve_backend(root: &Path, custom: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = custom {
        if !p.exists() {
            bail!("backend nao encontrado: {}", p.display());
        }
        return Ok(p);
    }
    // Prefere SSBE.exe se existir (melhor que a versao legada)
    let ssbe = root.join("bin").join("Backend").join("SSBE.exe");
    if ssbe.exists() {
        return Ok(ssbe);
    }
    let p = root.join("bin").join("Backend").join("studio_offline_server.exe");
    if !p.exists() {
        bail!("backend nao encontrado: {}", p.display());
    }
    Ok(p)
}

fn find_studio_exe(build_dir: &Path) -> Result<PathBuf> {
    let p = build_dir.join("RobloxStudioBeta.exe");
    if !p.exists() {
        bail!("RobloxStudioBeta.exe nao encontrado em {}", build_dir.display());
    }
    Ok(p)
}

fn patcher_dll(root: &Path) -> PathBuf {
    root.join("bin").join("patcher").join("WebView2Loader.dll")
}

fn hash_file(p: &Path) -> Result<String> {
    let data = fs::read(p).with_context(|| format!("falha ao ler {}", p.display()))?;
    let mut h: u64 = 0xcbf29ce484222325;
    for b in &data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    Ok(format!("{:016x}", h))
}

fn is_patched_on_disk(build_dir: &Path) -> bool {
    build_dir.join("WebView2LoaderBK.dll").exists()
}

// ---------- Patch ----------

fn patch_build(root: &Path, build_name: &str, state: &mut State) -> Result<()> {
    let build_dir = find_build(root, build_name)?;
    let dll = build_dir.join("WebView2Loader.dll");
    let bk = build_dir.join("WebView2LoaderBK.dll");
    let patcher = patcher_dll(root);

    if !patcher.exists() {
        bail!("patcher nao encontrado: {}", patcher.display());
    }
    if !dll.exists() {
        bail!("WebView2Loader.dll nao encontrada em {}", build_dir.display());
    }

    let patcher_hash = hash_file(&patcher)?;
    let prev = state.builds.get(build_name).cloned().unwrap_or_default();

    if bk.exists() {
        let cur_hash = hash_file(&dll).ok();
        if cur_hash.as_deref() == Some(patcher_hash.as_str()) {
            println!("[SS] {} ja patchada.", build_name);
            state.builds.insert(build_name.to_string(), BuildState {
                patched: true,
                patcher_hash: Some(patcher_hash),
                original_hash: prev.original_hash,
            });
            return Ok(());
        }
        // BK existe mas DLL atual != patcher significa que Roblox sobrescreveu :(
        println!("[SS] {} tem backup mas DLL atual difere do patcher; reaplicando.", build_name);
        let orig_hash = hash_file(&dll).ok();
        fs::copy(&patcher, &dll)?;
        state.builds.insert(build_name.to_string(), BuildState {
            patched: true,
            patcher_hash: Some(patcher_hash),
            original_hash: orig_hash.or(prev.original_hash),
        });
        return Ok(());
    }

    // primeira vez :)
    let orig_hash = hash_file(&dll)?;
    fs::rename(&dll, &bk).with_context(|| format!("falha ao renomear {}", dll.display()))?;
    fs::copy(&patcher, &dll).with_context(|| format!("falha ao copiar patcher para {}", dll.display()))?;
    state.builds.insert(build_name.to_string(), BuildState {
        patched: true,
        patcher_hash: Some(patcher_hash),
        original_hash: Some(orig_hash),
    });
    println!("[SS] {} patchada.", build_name);
    Ok(())
}

fn unpatch_build(root: &Path, build_name: &str, state: &mut State) -> Result<()> {
    let build_dir = find_build(root, build_name)?;
    let dll = build_dir.join("WebView2Loader.dll");
    let bk = build_dir.join("WebView2LoaderBK.dll");

    if !bk.exists() {
        bail!("backup nao encontrado em {} (build nao patchada?)", build_dir.display());
    }
    if dll.exists() {
        fs::remove_file(&dll).ok();
    }
    fs::rename(&bk, &dll).with_context(|| format!("falha ao restaurar {}", dll.display()))?;

    let prev = state.builds.get(build_name).cloned().unwrap_or_default();
    state.builds.insert(build_name.to_string(), BuildState {
        patched: false,
        patcher_hash: None,
        original_hash: prev.original_hash,
    });
    println!("[SS] {} restaurada.", build_name);
    Ok(())
}

// ---------- Backend ----------

fn spawn_backend(exe: &Path, mode: &str, dev: bool) -> Result<Child> {
    let mut cmd = Command::new(exe);
    cmd.arg("--mode").arg(mode);
    if dev {
        cmd.arg("--dev");
    }
    let child = cmd
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("falha ao iniciar backend {}", exe.display()))?;
    Ok(child)
}

fn run_build(root: &Path, cli: &Cli, build_name: &str) -> Result<()> {
    let build_dir = find_build(root, build_name)?;
    let backend = resolve_backend(root, cli.backend.clone())?;

    if cli.no_studio {
        println!("backend OK: {}", backend.display());
        return Ok(());
    }

    let studio = find_studio_exe(&build_dir)?;

    println!("[SS] backend: {}", backend.display());
    println!("[SS] build:   {}", build_dir.display());
    println!("[SS] studio:  {}", studio.display());
    println!("[SS] modo:    {}", cli.mode);

    let mut backend_child = spawn_backend(&backend, &cli.mode, cli.dev)?;

    let mut studio_child = Command::new(&studio)
        .current_dir(&build_dir)
        .spawn()
        .with_context(|| format!("falha ao abrir Studio {}", studio.display()))?;

    let status = studio_child.wait()?;
    println!("[SS] Studio saiu: {:?}", status.code());

    let _ = backend_child.kill();
    let _ = backend_child.wait();

    Ok(())
}

// ---------- Seletor ----------

fn pick_build_interactive(builds: &[PathBuf]) -> Result<String> {
    println!("Builds detectadas:");
    for (i, b) in builds.iter().enumerate() {
        let name = b.file_name().and_then(|s| s.to_str()).unwrap_or("?");
        println!("  [{}] {}", i + 1, name);
    }
    print!("Escolha (1-{}): ", builds.len());
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let n: usize = line.trim().parse().context("numero invalido")?;
    if n == 0 || n > builds.len() {
        bail!("opcao invalida");
    }
    let name = builds[n - 1]
        .file_name()
        .and_then(|s| s.to_str())
        .context("nome invalido")?
        .to_string();
    Ok(name)
}

// ---------- Main ----------

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = exe_dir()?;
    let mut state = load_state(&root)?;

    match &cli.command {
        Some(Commands::List) => {
            let builds = find_builds(&root)?;
            println!("Builds detectadas ({}):", builds.len());
            for b in &builds {
                let name = b.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                let disk_patched = is_patched_on_disk(b);
                let tag = if disk_patched { "patchada" } else { "original" };
                let is_def = state.default_build.as_deref() == Some(name);
                println!("  - {}{} [{}]", name, if is_def { " (padrao)" } else { "" }, tag);
            }
            return Ok(());
        }
        Some(Commands::Select { name }) => {
            find_build(&root, name)?;
            state.default_build = Some(name.clone());
            save_state(&root, &state)?;
            println!("[SS] build padrao: {}", name);
            return Ok(());
        }
        Some(Commands::Patch { name }) => {
            patch_build(&root, name, &mut state)?;
            save_state(&root, &state)?;
            return Ok(());
        }
        Some(Commands::Unpatch { name }) => {
            unpatch_build(&root, name, &mut state)?;
            save_state(&root, &state)?;
            return Ok(());
        }
        Some(Commands::Run { version }) => {
            let name = version.clone()
                .or_else(|| cli.version.clone())
                .or_else(|| state.default_build.clone())
                .context("use --version <pasta> ou --select <pasta>")?;
            run_build(&root, &cli, &name)?;
            return Ok(());
        }
        None => {
            if let Some(name) = cli.version.clone() {
                run_build(&root, &cli, &name)?;
                return Ok(());
            }
            if let Some(name) = state.default_build.clone() {
                run_build(&root, &cli, &name)?;
                return Ok(());
            }
            let builds = find_builds(&root)?;
            if builds.is_empty() {
                bail!("nenhuma build version-* encontrada em {}", root.display());
            }
            let name = pick_build_interactive(&builds)?;
            run_build(&root, &cli, &name)?;
            return Ok(());
        }
    }
}