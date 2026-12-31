#![cfg_attr(windows, windows_subsystem = "windows")]

//! Tauri command bridge. In the default build every command is read-only or simulation-only:
//! nothing can change boot configuration, partitions, encryption, or firmware. The opt-in
//! `real-boot` feature adds the host one-shot backend behind the same typed phrases as the CLI.
//! Commands return the same JSON the CLI prints with `--json`, so the UI and CLI never diverge.

use std::path::PathBuf;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use nousb_core::{
    assess_delivery, assess_recovery, built_in_profiles, list_saved_execution_reports,
    load_execution_report, plan_operation, resume_simulated_report, rollback_simulated_report,
    save_execution_report, verify_profile_signature, write_journal_entry, NoUsbError,
    OperationExecutor, OperationKind, PlatformAdapter, RecoveryAction, SimulatedExecutor,
    SimulationConfig, SystemInventory,
};

type CommandResult = Result<String, String>;

/// The project directory whose `.nousb/` holds journals, reports, and VM evidence.
fn project_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("NOUSB_PROJECT_DIR") {
        return Ok(PathBuf::from(dir));
    }
    #[cfg(all(windows, not(debug_assertions)))]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(dir).join("NoUSB"));
    }
    std::env::current_dir().map_err(|error| error.to_string())
}

fn error_text(error: NoUsbError) -> String {
    error.to_string()
}

fn host_inventory() -> Result<(SystemInventory, &'static str), NoUsbError> {
    #[cfg(target_os = "windows")]
    let adapter = nousb_platform_windows::WindowsSafeAdapter;
    #[cfg(target_os = "linux")]
    let adapter = nousb_platform_linux::LinuxSafeAdapter;
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let adapter = nousb_core::HostPlatform;
    Ok((adapter.inspect()?, adapter.name()))
}

fn plan_kind(value: &str) -> Result<OperationKind, String> {
    match value {
        "boot-once" => Ok(OperationKind::BootOnce),
        "dual-boot" => Ok(OperationKind::DualBoot),
        "replace-os" => Ok(OperationKind::ReplaceOs),
        "reinstall-current-os" => Ok(OperationKind::ReinstallCurrentOs),
        other => Err(format!("unknown plan kind: {other}")),
    }
}

/// Runs blocking work (host inspection, HTTPS) off the UI thread.
async fn blocking<F>(work: F) -> CommandResult
where
    F: FnOnce() -> CommandResult + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn inventory() -> CommandResult {
    blocking(|| {
        let (inventory, adapter) = host_inventory().map_err(error_text)?;
        Ok(inventory.to_json(adapter))
    })
    .await
}

#[tauri::command]
fn catalog() -> CommandResult {
    let profiles: Vec<String> = built_in_profiles()
        .iter()
        .map(|profile| profile.to_json())
        .collect();
    Ok(format!("[{}]", profiles.join(",")))
}

#[tauri::command]
async fn delivery(profile: String) -> CommandResult {
    blocking(move || {
        let (inventory, _) = host_inventory().map_err(error_text)?;
        assess_delivery(&inventory, &profile)
            .map(|assessment| assessment.to_json())
            .map_err(error_text)
    })
    .await
}

#[tauri::command]
fn plan_preview(kind: String, profile: String) -> CommandResult {
    plan_operation(plan_kind(&kind)?, Some(&profile))
        .map(|plan| plan.to_json())
        .map_err(error_text)
}

/// Simulates a plan (optionally interrupted) and saves the report like `nousb simulate`.
#[tauri::command]
fn simulate(kind: String, profile: String, interrupt_after: Option<usize>) -> CommandResult {
    let dir = project_dir()?;
    let plan = plan_operation(plan_kind(&kind)?, Some(&profile)).map_err(error_text)?;
    let config = match interrupt_after {
        Some(steps) => SimulationConfig::interrupt_after(steps),
        None => SimulationConfig::complete(),
    };
    let report = SimulatedExecutor::new(config)
        .execute(&plan)
        .map_err(error_text)?;
    save_execution_report(&dir, &report).map_err(error_text)?;
    Ok(report.to_json())
}

/// Saved reports, each with its recovery recommendation.
#[tauri::command]
fn reports() -> CommandResult {
    let dir = project_dir()?;
    let mut rows = Vec::new();
    for summary in list_saved_execution_reports(&dir).map_err(error_text)? {
        let recovery = load_execution_report(&dir, &summary.plan_id)
            .map(|report| assess_recovery(&report).to_json())
            .unwrap_or_else(|_| "null".into());
        rows.push(format!(
            "{{\"summary\":{},\"recovery\":{recovery}}}",
            summary.to_json()
        ));
    }
    Ok(format!("[{}]", rows.join(",")))
}

/// Resumes or rolls back a saved simulation, refusing whatever the assessment does not allow.
#[tauri::command]
fn recover(plan_id: String, action: String) -> CommandResult {
    let dir = project_dir()?;
    let report = load_execution_report(&dir, &plan_id).map_err(error_text)?;
    let assessment = assess_recovery(&report);
    let updated = match action.as_str() {
        "resume" => resume_simulated_report(&report).map_err(error_text)?,
        "rollback"
            if matches!(
                assessment.recommended,
                RecoveryAction::Rollback | RecoveryAction::Resume
            ) =>
        {
            rollback_simulated_report(&report)
        }
        "rollback" => {
            return Err(format!(
                "{plan_id} needs no automatic rollback (recommended: {})",
                assessment.recommended.as_str()
            ))
        }
        other => return Err(format!("unknown recovery action: {other}")),
    };
    save_execution_report(&dir, &updated).map_err(error_text)?;
    write_journal_entry(
        &dir,
        &format!("desktop {action} of simulated operation {plan_id}"),
    )
    .map_err(error_text)?;
    Ok(updated.to_json())
}

#[tauri::command]
async fn verify_signature(profile: String) -> CommandResult {
    blocking(move || {
        verify_profile_signature(&profile)
            .map(|verification| verification.to_json())
            .map_err(error_text)
    })
    .await
}

/// Saved disposable-VM reports (`.nousb/vm/qemu/*/report.json`), newest first, verbatim.
#[tauri::command]
fn vm_evidence() -> CommandResult {
    let root = project_dir()?.join(".nousb").join("vm").join("qemu");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Ok("[]".into());
    };
    let mut reports: Vec<(std::time::SystemTime, String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path().join("report.json");
            let modified = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()?;
            let json = std::fs::read_to_string(&path).ok()?;
            let run = entry.file_name().to_string_lossy().into_owned();
            Some((modified, run, json))
        })
        .collect();
    reports.sort_by_key(|(modified, _, _)| std::cmp::Reverse(*modified));
    let rows: Vec<String> = reports
        .into_iter()
        .take(20)
        .map(|(_, run, json)| {
            format!(
                "{{\"run\":\"{}\",\"report\":{json}}}",
                nousb_core::escape_json(&run)
            )
        })
        .collect();
    Ok(format!("[{}]", rows.join(",")))
}

fn host_boot_facts(staging_root: &std::path::Path) -> Result<nousb_core::HostBootFacts, String> {
    #[cfg(target_os = "windows")]
    {
        nousb_platform_windows::windows_host_boot_facts(staging_root).map_err(error_text)
    }
    #[cfg(target_os = "linux")]
    {
        nousb_platform_linux::linux_host_boot_facts(
            &mut nousb_core::SystemCommandRunner,
            staging_root,
        )
        .map_err(error_text)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err(format!(
            "host boot is Windows/Linux only (staging root {})",
            staging_root.display()
        ))
    }
}

fn default_staging_root() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        nousb_platform_windows::default_windows_staging_root()
    }
    #[cfg(not(target_os = "windows"))]
    {
        nousb_platform_linux::default_linux_staging_root()
    }
}

/// True only when this desktop build carries the real boot backend for this OS.
fn real_boot_compiled() -> bool {
    cfg!(all(
        feature = "real-boot",
        any(target_os = "windows", target_os = "linux")
    ))
}

/// Empty or whitespace-only text from a form field counts as "not given".
fn given(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

#[tauri::command]
async fn pick_iso(window: tauri::Window) -> Result<Option<String>, String> {
    let picker = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose an installer ISO")
        .add_filter("ISO images", &["iso"]);
    tauri::async_runtime::spawn_blocking(move || {
        picker
            .blocking_pick_file()
            .map(|file| {
                let path = file.into_path().map_err(|error| error.to_string())?;
                path.into_os_string()
                    .into_string()
                    .map_err(|_| "The selected ISO path contains unsupported characters.".into())
            })
            .transpose()
    })
    .await
    .map_err(|error| error.to_string())?
}

fn build_host_boot_plan(
    profile: &str,
    staging_root: Option<String>,
    iso: Option<String>,
    sha256: Option<String>,
) -> Result<nousb_core::HostBootPlan, String> {
    let dir = project_dir()?;
    let iso = iso.filter(|path| !path.is_empty()).map(PathBuf::from);
    let sha256 = given(sha256);
    let requested = given(staging_root);
    #[cfg(target_os = "windows")]
    let automatic = requested.is_none();
    #[cfg(all(target_os = "linux", feature = "vm-blank-staging"))]
    if profile == "windows-11" {
        use nousb_platform_linux::vm_stage;
        if let Some(path) = iso.as_deref() {
            if requested.as_deref().is_none_or(|s| s == vm_stage::ROOT)
                && !std::path::Path::new(vm_stage::ROOT).exists()
            {
                return vm_stage::preview(
                    path,
                    sha256.as_deref(),
                    &host_boot_facts(std::path::Path::new("/"))?,
                );
            }
        }
    }
    #[cfg(all(target_os = "linux", feature = "single-disk"))]
    if profile == "windows-11" && requested.as_deref().is_none_or(|s| s == "/") {
        if let Some(path) = iso.as_deref() {
            return nousb_platform_linux::single::preview(
                path,
                sha256.as_deref(),
                &host_boot_facts(std::path::Path::new("/"))?,
            );
        }
    }
    let root = requested
        .map(PathBuf::from)
        .unwrap_or_else(default_staging_root);
    let facts = host_boot_facts(&root)?;
    let backend = if cfg!(target_os = "windows") {
        "windows-bcdedit-bootsequence"
    } else {
        "linux-efibootmgr-bootnext"
    };
    let preview = |facts: &nousb_core::HostBootFacts| {
        nousb_core::plan_host_boot(
            &dir,
            profile,
            iso.as_deref(),
            sha256.as_deref(),
            facts,
            backend,
            real_boot_compiled(),
        )
        .map_err(error_text)
    };
    let plan = preview(&facts)?;
    #[cfg(target_os = "windows")]
    if automatic
        && !plan.ready()
        && plan.execution_enabled
        && facts.elevated
        && plan.recipe.family == nousb_core::LiveBootFamily::Casper
    {
        for candidate in nousb_platform_windows::alternative_staging_roots() {
            let Ok(other) = host_boot_facts(&candidate) else {
                continue;
            };
            if let Ok(candidate_plan) = preview(&other) {
                if candidate_plan.ready() {
                    return Ok(candidate_plan);
                }
            }
        }
    }
    #[cfg(all(target_os = "windows", feature = "single-disk"))]
    if profile == "ubuntu-24.04-desktop"
        && facts.elevated
        && plan.execution_enabled
        && facts.staging_volume_encrypted == Some(true)
        && root.to_string_lossy().eq_ignore_ascii_case("C:\\")
        && plan.iso_path.is_file()
    {
        let projected =
            nousb_core::preview_ubuntu_partition(&plan.iso_path, &facts, real_boot_compiled())
                .map_err(error_text)?;
        if projected.ready() {
            return nousb_platform_windows::single::preview(projected);
        }
    }
    Ok(plan)
}

/// Read-only: whether the profile's pinned image is on disk, partly downloaded, or absent.
#[tauri::command]
async fn image_status(profile: String) -> CommandResult {
    blocking(move || {
        let dir = project_dir()?;
        nousb_core::artifact_status(&dir, &profile)
            .map(|status| status.to_json())
            .map_err(error_text)
    })
    .await
}

/// Downloads (or resumes) the pinned official image and verifies size and SHA-256. Writes only
/// under `.nousb/artifacts`; needs the same typed phrase as the TUI.
#[tauri::command]
async fn image_download(
    profile: String,
    confirmation: String,
    on_progress: tauri::ipc::Channel<nousb_core::ProgressEvent>,
) -> CommandResult {
    blocking(move || {
        let expected = format!("DOWNLOAD {profile}");
        if confirmation != expected {
            return Err(format!("typed confirmation must be exactly \"{expected}\""));
        }
        let dir = project_dir()?;
        let download = nousb_core::download_artifact_with_progress(&dir, &profile, &mut |event| {
            let _ = on_progress.send(event);
        })
        .map_err(error_text)?;
        write_journal_entry(
            &dir,
            &format!(
                "desktop downloaded verified artifact profile={profile} path={} already_present={}",
                download.path.display(),
                download.already_present
            ),
        )
        .map_err(error_text)?;
        Ok(download.to_json())
    })
    .await
}

/// Read-only: what arming would do on this host, with every blocker spelled out.
#[tauri::command]
async fn host_boot_plan(
    profile: String,
    staging_root: Option<String>,
    iso: Option<String>,
    sha256: Option<String>,
) -> CommandResult {
    blocking(move || {
        build_host_boot_plan(&profile, staging_root, iso, sha256).map(|plan| plan.to_json())
    })
    .await
}

/// Read-only: the recorded host boot transaction, or `null`.
#[tauri::command]
fn host_boot_status() -> CommandResult {
    let dir = project_dir()?;
    Ok(nousb_core::load_host_boot_state(&dir)
        .map_err(error_text)?
        .map(|state| state.to_json())
        .unwrap_or_else(|| "null".into()))
}

#[cfg(feature = "real-boot")]
fn real_backend() -> Result<Box<dyn nousb_core::HostBootBackend>, String> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(
            nousb_platform_windows::WindowsHostBootBackend::new(nousb_core::SystemCommandRunner),
        ))
    }
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(nousb_platform_linux::LinuxHostBootBackend::new(
            nousb_core::SystemCommandRunner,
            nousb_platform_linux::mounted_esp(),
        )))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("host boot is Windows/Linux only".into())
    }
}

#[cfg(not(feature = "real-boot"))]
fn real_backend() -> Result<Box<dyn nousb_core::HostBootBackend>, String> {
    Err("this desktop build has no real boot backend (safe default build); see docs/PHYSICAL_TESTING.md".into())
}

/// Arms the one-shot boot. Needs the `real-boot` build, an elevated app, and the exact phrase.
#[tauri::command]
async fn host_boot_arm(
    profile: String,
    staging_root: Option<String>,
    iso: Option<String>,
    sha256: Option<String>,
    confirmation: String,
    on_progress: tauri::ipc::Channel<nousb_core::ProgressEvent>,
) -> CommandResult {
    blocking(move || {
        let dir = project_dir()?;
        let plan = build_host_boot_plan(&profile, staging_root, iso, sha256)?;
        #[cfg(all(target_os = "linux", feature = "single-disk"))]
        if profile == "windows-11" && plan.staging_volume_root == std::path::Path::new("/") {
            if nousb_core::load_host_boot_state(&dir)
                .map_err(error_text)?
                .is_some_and(|s| s.needs_cleanup())
            {
                return Err("Clean up the previous transaction first".into());
            }
            let _ = on_progress.send(nousb_core::ProgressEvent::phase(
                "staging",
                "Preparing single-disk Windows Setup media…",
            ));
            return nousb_platform_linux::single::prepare(&plan, &confirmation);
        }
        let mut backend = real_backend()?;
        let restart = confirmation.strip_suffix(" AND RESTART");
        let phrase = restart.unwrap_or(&confirmation);
        #[cfg(all(target_os = "linux", feature = "vm-blank-staging"))]
        let (plan, phrase) = if nousb_platform_linux::vm_stage::is_preparation(&plan) {
            if nousb_core::load_host_boot_state(&dir)
                .map_err(error_text)?
                .is_some_and(|s| s.needs_cleanup())
            {
                return Err("Clean up the previous transaction first".into());
            }
            let _ = on_progress.send(nousb_core::ProgressEvent::phase(
                "staging",
                "Preparing blank VM staging disk…",
            ));
            let boot_phrase = nousb_platform_linux::vm_stage::prepare(&plan, phrase)?;
            let mounted = nousb_core::plan_host_boot(
                &dir,
                &profile,
                Some(&plan.iso_path),
                (!plan.iso_sha256.is_empty()).then_some(plan.iso_sha256.as_str()),
                &host_boot_facts(&plan.staging_volume_root)?,
                backend.name(),
                real_boot_compiled(),
            )
            .map_err(error_text)?;
            (mounted, boot_phrase)
        } else {
            (plan, phrase)
        };
        let state = nousb_core::arm_host_one_shot_with_progress(
            &dir,
            &plan,
            backend.as_mut(),
            phrase,
            &mut |event| {
                let _ = on_progress.send(event);
            },
        )
        .map_err(error_text)?;
        if restart.is_some() {
            let _ = on_progress.send(nousb_core::ProgressEvent::phase(
                "restarting",
                "Verifying firmware selection and restarting…",
            ));
            restart_armed(&state, backend.as_mut())
                .map_err(|err| format!("Boot armed but restart failed. {err}"))?;
        }
        Ok(state.to_json())
    })
    .await
}

#[tauri::command]
async fn host_boot_cleanup(
    confirmation: String,
    on_progress: tauri::ipc::Channel<nousb_core::ProgressEvent>,
) -> CommandResult {
    blocking(move || {
        let dir = project_dir()?;
        let mut backend = real_backend()?;
        nousb_core::cleanup_host_one_shot_with_progress(
            &dir,
            backend.as_mut(),
            &confirmation,
            &mut |event| {
                let _ = on_progress.send(event);
            },
        )
        .map(|state| state.to_json())
        .map_err(error_text)
    })
    .await
}

#[tauri::command]
async fn host_boot_restart(confirmation: String) -> CommandResult {
    blocking(move || {
        let mut backend = real_backend()?;
        let state = nousb_core::load_host_boot_state(&project_dir()?)
            .map_err(error_text)?
            .filter(|state| state.armed && state.phase == nousb_core::HostBootPhase::Armed)
            .ok_or("RevX has no armed installer")?;
        let expected = format!("RESTART INTO {}", state.profile_id);
        if confirmation != expected {
            return Err(format!("typed confirmation must be exactly \"{expected}\""));
        }
        restart_armed(&state, backend.as_mut())?;
        Ok("null".into())
    })
    .await
}

fn restart_armed(
    state: &nousb_core::HostBootState,
    backend: &mut dyn nousb_core::HostBootBackend,
) -> Result<(), String> {
    if !state.armed || state.phase != nousb_core::HostBootPhase::Armed {
        return Err("RevX has no armed installer".into());
    }
    let pending = backend.pending_one_shot().map_err(error_text)?;
    if state.backend != backend.name() || pending.is_none() || pending != state.entry_id {
        return Err(
            "The firmware no longer has RevX's installer selected for the next boot.".into(),
        );
    }
    let (program, arguments): (&str, &[&str]) = if cfg!(target_os = "windows") {
        ("shutdown.exe", &["/r", "/t", "0"])
    } else {
        ("systemctl", &["reboot"])
    };
    nousb_core::CommandRunner::run_checked(
        &mut nousb_core::SystemCommandRunner,
        program,
        arguments,
    )
    .map_err(error_text)?;
    Ok(())
}

fn main() {
    #[cfg(target_os = "linux")]
    let _inhibitor = {
        let (shutdown, app_lifetime) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || match nousb_platform_linux::inhibit_sleep() {
            Ok(_lease) => {
                let _ = app_lifetime.recv();
            }
            Err(error) => eprintln!("RevX could not keep the system awake: {error}"),
        });
        shutdown
    };
    #[cfg(target_os = "windows")]
    let inhibitor = nousb_platform_windows::inhibit_sleep();
    #[cfg(target_os = "windows")]
    if let Err(error) = &inhibitor {
        eprintln!("RevX could not keep the system awake: {error}");
    }

    tauri::Builder::default()
        .setup(|app| {
            if let (Some(window), Some(icon)) =
                (app.get_webview_window("main"), app.default_window_icon())
            {
                window.set_icon(icon.clone())?;
            }
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            inventory,
            catalog,
            delivery,
            plan_preview,
            simulate,
            reports,
            recover,
            verify_signature,
            vm_evidence,
            image_status,
            image_download,
            pick_iso,
            host_boot_plan,
            host_boot_status,
            host_boot_arm,
            host_boot_cleanup,
            host_boot_restart,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|error| {
            eprintln!("NoUSB desktop failed to start: {error}");
            std::process::exit(1);
        });
}
