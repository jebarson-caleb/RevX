//! Windows host one-shot boot. Facts are read-only and available in every build; the backend
//! that runs `mountvol` and `bcdedit` exists only with `real-windows-boot` (or in tests, where a
//! scripted runner answers every command and nothing runs).
//!
//! Mechanism: `bcdedit /copy {bootmgr}` creates a firmware application entry on the same ESP,
//! its path is pointed at `\EFI\NoUSB\BOOTX64.EFI` (the ISO's signed shim), and
//! `bcdedit /set {fwbootmgr} bootsequence` writes UEFI `BootNext`. `{fwbootmgr} displayorder`
//! (UEFI `BootOrder`) is never changed; if Windows adds the copy to it, the entry is removed.

use std::path::{Path, PathBuf};

use nousb_core::{FirmwareMode, HostBootFacts, NoUsbError, SecureBootState};

/// Parses the key=value output of [`FACTS_SCRIPT`].
pub fn parse_windows_host_facts(stdout: &str, staging_root: &Path) -> HostBootFacts {
    let mut facts = HostBootFacts {
        os_name: "windows".into(),
        elevated: false,
        firmware: FirmwareMode::Unknown,
        secure_boot: SecureBootState::Unknown,
        memory_total_mb: None,
        staging_volume_root: staging_root.to_path_buf(),
        staging_grub_prefix: "/".into(),
        staging_filesystem: None,
        staging_volume_encrypted: None,
        staging_free_bytes: None,
        missing_tools: vec![],
    };
    let mut manage_bde = String::new();
    let mut shell_bitlocker = None;
    for line in stdout.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "elevated" => facts.elevated = value.eq_ignore_ascii_case("true"),
            // PEFirmwareType: 1 = BIOS, 2 = UEFI.
            "firmware" if value == "2" => facts.firmware = FirmwareMode::Uefi,
            "firmware" if value == "1" => facts.firmware = FirmwareMode::Bios,
            // `%firmware_type%`; the registry value above is absent on some Windows 11 builds.
            "firmware_env" if facts.firmware == FirmwareMode::Unknown => {
                if value.eq_ignore_ascii_case("UEFI") {
                    facts.firmware = FirmwareMode::Uefi;
                } else if value.eq_ignore_ascii_case("Legacy") || value.eq_ignore_ascii_case("BIOS")
                {
                    facts.firmware = FirmwareMode::Bios;
                }
            }
            "secure_boot" if value == "1" => facts.secure_boot = SecureBootState::Enabled,
            "secure_boot" if value == "0" => facts.secure_boot = SecureBootState::Disabled,
            "memory_bytes" => {
                facts.memory_total_mb = value.parse::<u64>().ok().map(|bytes| bytes / 1024 / 1024)
            }
            "free_bytes" => facts.staging_free_bytes = value.parse().ok(),
            "format" if !value.is_empty() => facts.staging_filesystem = Some(value.into()),
            // Get-BitLockerVolume VolumeStatus is an enum name, independent of display language.
            "bitlocker_volume_status" if !value.is_empty() => {
                facts.staging_volume_encrypted = Some(value != "FullyDecrypted")
            }
            "manage_bde" => {
                manage_bde.push_str(value);
                manage_bde.push('\n');
            }
            "shell_bitlocker" => shell_bitlocker = value.parse::<u32>().ok(),
            _ => {}
        }
    }
    if facts.staging_volume_encrypted.is_none() {
        facts.staging_volume_encrypted = parse_manage_bde_encrypted(&manage_bde);
    }
    if facts.staging_volume_encrypted.is_none() {
        // Explorer's System.Volume.BitLockerProtection, readable without elevation:
        // 1 on, 2 off, 3 encrypting, 4 decrypting, 5 suspended, 6 locked. 0 and other values
        // say nothing, so the state stays unknown and the elevated re-check decides.
        facts.staging_volume_encrypted = match shell_bitlocker {
            Some(2) => Some(false),
            Some(1 | 3 | 4 | 5 | 6) => Some(true),
            _ => None,
        };
    }
    facts
}

/// Firmware type from `kernel32!GetFirmwareType` (1 = BIOS, 2 = UEFI); independent of the
/// registry and of PowerShell.
#[cfg(target_os = "windows")]
pub(super) fn native_firmware_mode() -> FirmwareMode {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFirmwareType(firmware_type: *mut u32) -> i32;
    }
    let mut value = 0_u32;
    // SAFETY: `value` is a valid, writable u32 for the duration of the call.
    let ok = unsafe { GetFirmwareType(&mut value) };
    match (ok != 0, value) {
        (true, 1) => FirmwareMode::Bios,
        (true, 2) => FirmwareMode::Uefi,
        _ => FirmwareMode::Unknown,
    }
}

/// English `manage-bde -status` fallback; any other language stays unknown (and blocks).
fn parse_manage_bde_encrypted(output: &str) -> Option<bool> {
    let status = output.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "Conversion Status").then(|| value.trim().to_string())
    })?;
    Some(status != "Fully Decrypted")
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const FACTS_SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$root = $env:NOUSB_STAGING_ROOT
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
Write-Output "elevated=$($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"
Write-Output "firmware=$((Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control' -Name PEFirmwareType).PEFirmwareType)"
Write-Output "firmware_env=$env:firmware_type"
Write-Output "secure_boot=$((Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State' -Name UEFISecureBootEnabled).UEFISecureBootEnabled)"
$null = Add-Type -AssemblyName Microsoft.VisualBasic
Write-Output "memory_bytes=$((New-Object Microsoft.VisualBasic.Devices.ComputerInfo).TotalPhysicalMemory)"
$drive = [System.IO.DriveInfo]::new($root)
Write-Output "free_bytes=$($drive.AvailableFreeSpace)"
Write-Output "format=$($drive.DriveFormat)"
$letter = $root.Substring(0, 2)
$volume = Get-BitLockerVolume -MountPoint $letter
if ($volume) { Write-Output "bitlocker_volume_status=$($volume.VolumeStatus)" }
else { manage-bde -status $letter | ForEach-Object { Write-Output "manage_bde=$_" } }
Write-Output "shell_bitlocker=$((New-Object -ComObject Shell.Application).NameSpace($letter).Self.ExtendedProperty('System.Volume.BitLockerProtection'))"
"#;

/// Read-only host facts for a staging volume root such as `C:\`. Unknowns stay unknown.
#[cfg(target_os = "windows")]
pub fn windows_host_boot_facts(staging_root: &Path) -> Result<HostBootFacts, NoUsbError> {
    let root = validate_staging_root(staging_root)?;
    let output = super::powershell_probe(FACTS_SCRIPT)
        .env("NOUSB_STAGING_ROOT", &root)
        .output()
        .map_err(|error| NoUsbError::Io(format!("cannot query host facts: {error}")))?;
    if !output.status.success() {
        return Err(NoUsbError::Io(format!(
            "cannot query Windows host facts: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let mut facts =
        parse_windows_host_facts(&String::from_utf8_lossy(&output.stdout), Path::new(&root));
    if facts.firmware == FirmwareMode::Unknown {
        facts.firmware = native_firmware_mode();
    }
    Ok(facts)
}

/// The default staging root: the system drive (`C:\`).
pub fn default_windows_staging_root() -> PathBuf {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    PathBuf::from(format!("{}\\", drive.trim_end_matches('\\')))
}

/// Staging must be a whole-volume root like `D:\`, so GRUB paths start at the volume root.
pub fn validate_staging_root(root: &Path) -> Result<String, NoUsbError> {
    let text = root.to_string_lossy().replace('/', "\\");
    let bytes = text.as_bytes();
    let valid = (bytes.len() == 2 || (bytes.len() == 3 && bytes[2] == b'\\'))
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':';
    if valid {
        Ok(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        Err(NoUsbError::InvalidInput(format!(
            "staging root {text} must be a drive root such as D:\\"
        )))
    }
}

/// GUIDs in `bcdedit` output, in order.
pub fn bcd_guids(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{' && index + 38 <= bytes.len() && bytes[index + 37] == b'}' {
            let candidate = &text[index..index + 38];
            let inner = &candidate[1..37];
            let shape = inner
                .char_indices()
                .all(|(position, value)| match position {
                    8 | 13 | 18 | 23 => value == '-',
                    _ => value.is_ascii_hexdigit(),
                });
            if shape {
                found.push(candidate.to_ascii_lowercase());
                index += 38;
                continue;
            }
        }
        index += 1;
    }
    found
}

/// Values of one element (`displayorder`, `bootsequence`) in `bcdedit /enum {fwbootmgr} /v`.
/// Element names are not localized; continuation lines start with whitespace.
pub fn bcd_element_guids(text: &str, element: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let starts_with_space = line.starts_with(' ') || line.starts_with('\t');
        if !starts_with_space {
            inside = line
                .split_whitespace()
                .next()
                .is_some_and(|key| key.eq_ignore_ascii_case(element));
        }
        if inside {
            values.extend(bcd_guids(line));
        }
    }
    values
}

#[cfg(any(feature = "real-windows-boot", test))]
pub use backend::WindowsHostBootBackend;

#[cfg(any(feature = "real-windows-boot", test))]
mod backend {
    use super::*;
    use nousb_core::CommandRunner;
    use nousb_core::{EspMount, HostBootBackend};

    const FWBOOTMGR: &str = "{fwbootmgr}";

    pub struct WindowsHostBootBackend<R: CommandRunner> {
        pub runner: R,
        pub(crate) mounted_letter: Option<char>,
    }

    impl<R: CommandRunner> WindowsHostBootBackend<R> {
        pub fn new(runner: R) -> Self {
            Self {
                runner,
                mounted_letter: None,
            }
        }

        fn fwbootmgr(&mut self) -> Result<String, NoUsbError> {
            self.runner
                .run_checked("bcdedit", &["/enum", FWBOOTMGR, "/v"])
        }

        fn free_drive_letter() -> Result<char, NoUsbError> {
            ('M'..='Z')
                .rev()
                .find(|letter| !Path::new(&format!("{letter}:\\")).exists())
                .ok_or_else(|| NoUsbError::Io("no free drive letter to mount the ESP".into()))
        }
    }

    fn parse_drive_letter(path: &Path) -> Option<char> {
        let text = path.to_string_lossy();
        let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
        let mut chars = text.chars();
        let first = chars.next()?;
        let second = chars.next()?;
        if first.is_ascii_alphabetic() && second == ':' {
            Some(first.to_ascii_uppercase())
        } else {
            None
        }
    }

    impl<R: CommandRunner> HostBootBackend for WindowsHostBootBackend<R> {
        fn name(&self) -> &'static str {
            "windows-bcdedit-bootsequence"
        }

        fn facts(&mut self, staging_root: &Path) -> Result<HostBootFacts, NoUsbError> {
            #[cfg(target_os = "windows")]
            {
                windows_host_boot_facts(staging_root)
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(NoUsbError::UnsafeExecution(format!(
                    "the Windows backend cannot run here (staging root {})",
                    staging_root.display()
                )))
            }
        }

        fn backup_boot_state(&mut self, dir: &Path) -> Result<Vec<PathBuf>, NoUsbError> {
            let store = dir.join("bcd-store.bak");
            let store_text = store.to_string_lossy().into_owned();
            self.runner
                .run_checked("bcdedit", &["/export", &store_text])?;
            let firmware = dir.join("bcdedit-enum-firmware.txt");
            let listing = self
                .runner
                .run_checked("bcdedit", &["/enum", "firmware", "/v"])?;
            std::fs::write(&firmware, listing)?;
            let all = dir.join("bcdedit-enum-all.txt");
            let listing = self
                .runner
                .run_checked("bcdedit", &["/enum", "all", "/v"])?;
            std::fs::write(&all, listing)?;
            Ok(vec![store, firmware, all])
        }

        fn mount_esp(&mut self) -> Result<EspMount, NoUsbError> {
            if let Some(letter) = self.mounted_letter {
                return Ok(EspMount {
                    path: PathBuf::from(format!("{letter}:\\")),
                    mounted_by_us: true,
                });
            }
            let letter = Self::free_drive_letter()?;
            let target = format!("{letter}:");
            self.runner.run_checked("mountvol", &[&target, "/S"])?;
            self.mounted_letter = Some(letter);
            Ok(EspMount {
                path: PathBuf::from(format!("{letter}:\\")),
                mounted_by_us: true,
            })
        }

        fn unmount_esp(&mut self, mount: &EspMount) -> Result<(), NoUsbError> {
            if !mount.mounted_by_us {
                return Ok(());
            }
            let letter = parse_drive_letter(&mount.path).or(self.mounted_letter);
            if let Some(letter) = letter {
                if self.mounted_letter.map(|c| c.to_ascii_uppercase()) == Some(letter) {
                    self.mounted_letter = None;
                }
                let target = format!("{letter}:");
                self.runner.run_checked("mountvol", &[&target, "/D"])?;
            }
            Ok(())
        }

        fn esp_free_bytes(&mut self, mount: &EspMount) -> Result<Option<u64>, NoUsbError> {
            let script = format!(
                "([System.IO.DriveInfo]::new('{}')).AvailableFreeSpace",
                mount.path.display()
            );
            let output = self.runner.run(
                "powershell.exe",
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &script,
                ],
            )?;
            Ok(output.stdout.trim().parse().ok())
        }

        fn boot_order(&mut self) -> Result<Vec<String>, NoUsbError> {
            Ok(bcd_element_guids(&self.fwbootmgr()?, "displayorder"))
        }

        fn create_entry(
            &mut self,
            label: &str,
            loader: &str,
            _mount: &EspMount,
        ) -> Result<String, NoUsbError> {
            let output = self
                .runner
                .run_checked("bcdedit", &["/copy", "{bootmgr}", "/d", label])?;
            let guid = bcd_guids(&output).into_iter().next().ok_or_else(|| {
                NoUsbError::Io(format!("bcdedit /copy returned no entry id: {output}"))
            })?;
            let configured = self
                .runner
                .run_checked("bcdedit", &["/set", &guid, "path", loader]);
            let in_order = self
                .boot_order()
                .map(|order| order.contains(&guid))
                .unwrap_or(false);
            let removed = if in_order {
                self.runner.run_checked(
                    "bcdedit",
                    &["/set", FWBOOTMGR, "displayorder", &guid, "/remove"],
                )
            } else {
                Ok(String::new())
            };
            if configured.is_err() || removed.is_err() {
                let deleted = self.runner.run("bcdedit", &["/delete", &guid]);
                let mut errors = Vec::new();
                if let Err(err) = configured {
                    let msg = match err {
                        NoUsbError::Io(text) => text,
                        other => other.to_string(),
                    };
                    errors.push(msg);
                }
                if let Err(err) = removed {
                    let msg = match err {
                        NoUsbError::Io(text) => text,
                        other => other.to_string(),
                    };
                    errors.push(msg);
                }
                match deleted {
                    Ok(output) if !output.success => {
                        let stderr = output.stderr.trim();
                        let stdout = output.stdout.trim();
                        let details = match (stderr.is_empty(), stdout.is_empty()) {
                            (false, false) => format!("{stderr} {stdout}"),
                            (false, true) => stderr.to_string(),
                            (true, false) => stdout.to_string(),
                            (true, true) => String::new(),
                        };
                        if details.is_empty() {
                            errors.push(format!(
                                "warning: orphaned entry {guid} could not be deleted"
                            ));
                        } else {
                            errors.push(format!(
                                "warning: orphaned entry {guid} could not be deleted: {details}"
                            ));
                        }
                    }
                    Err(err) => {
                        let msg = match err {
                            NoUsbError::Io(text) => text,
                            other => other.to_string(),
                        };
                        errors.push(format!(
                            "warning: orphaned entry {guid} could not be deleted: {msg}"
                        ));
                    }
                    _ => {}
                }
                return Err(NoUsbError::Io(errors.join("; ")));
            }
            Ok(guid)
        }

        fn arm_one_shot(&mut self, entry: &str) -> Result<(), NoUsbError> {
            self.runner
                .run_checked("bcdedit", &["/set", FWBOOTMGR, "bootsequence", entry])?;
            Ok(())
        }

        fn pending_one_shot(&mut self) -> Result<Option<String>, NoUsbError> {
            Ok(bcd_element_guids(&self.fwbootmgr()?, "bootsequence")
                .into_iter()
                .next())
        }

        fn clear_one_shot(&mut self) -> Result<(), NoUsbError> {
            self.runner
                .run_checked("bcdedit", &["/deletevalue", FWBOOTMGR, "bootsequence"])?;
            Ok(())
        }

        fn delete_entry(&mut self, entry: &str) -> Result<(), NoUsbError> {
            let output = self.runner.run("bcdedit", &["/delete", entry])?;
            if output.success
                || !bcd_guids(&self.runner.run_checked("bcdedit", &["/enum", "firmware"])?)
                    .contains(&entry.to_ascii_lowercase())
            {
                Ok(())
            } else {
                Err(NoUsbError::Io(format!(
                    "bcdedit /delete {entry} failed: {}",
                    output.stdout.trim()
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nousb_core::{CommandOutput, EspMount, HostBootBackend, ScriptedCommandRunner};
    use std::cell::RefCell;
    use std::rc::Rc;

    const FWBOOTMGR_ENUM: &str = "Firmware Boot Manager\n---------------------\nidentifier              {fwbootmgr}\ndisplayorder            {9dea862c-5cdd-4e70-acc1-f32b344d4795}\n                        {d7b6c2a0-1111-2222-3333-444455556666}\ntimeout                 0\n";

    #[test]
    fn parses_facts_and_encryption_signals() {
        let facts = parse_windows_host_facts(
            "elevated=True\nfirmware=2\nsecure_boot=1\nmemory_bytes=17179869184\nfree_bytes=1000\nformat=NTFS\nbitlocker_volume_status=FullyEncrypted\n",
            Path::new("C:\\"),
        );
        assert!(facts.elevated);
        assert_eq!(facts.firmware, FirmwareMode::Uefi);
        assert_eq!(facts.secure_boot, SecureBootState::Enabled);
        assert_eq!(facts.memory_total_mb, Some(16384));
        assert_eq!(facts.staging_filesystem.as_deref(), Some("NTFS"));
        assert_eq!(facts.staging_volume_encrypted, Some(true));

        let decrypted = parse_windows_host_facts(
            "elevated=False\nmanage_bde=    Conversion Status:    Fully Decrypted\n",
            Path::new("D:\\"),
        );
        assert_eq!(decrypted.staging_volume_encrypted, Some(false));
        let localized = parse_windows_host_facts(
            "manage_bde=    Konvertierungsstatus:    Vollständig entschlüsselt\n",
            Path::new("D:\\"),
        );
        assert_eq!(localized.staging_volume_encrypted, None);
    }

    /// Output shape seen on a Windows 11 build without `PEFirmwareType`, queried unelevated.
    #[test]
    fn falls_back_when_the_registry_firmware_value_is_absent() {
        let live = "elevated=False\nfirmware=\nfirmware_env=UEFI\nsecure_boot=0\nmemory_bytes=25439227904\nfree_bytes=197067124736\nformat=NTFS\nmanage_bde=ERROR: An attempt to access a required resource was denied.\nshell_bitlocker=0\n";
        let facts = parse_windows_host_facts(live, Path::new("C:\\"));
        assert_eq!(facts.firmware, FirmwareMode::Uefi);
        assert_eq!(facts.secure_boot, SecureBootState::Disabled);
        // Unelevated and Explorer says nothing useful: stays unknown, which blocks arming.
        assert_eq!(facts.staging_volume_encrypted, None);

        let registry_wins =
            parse_windows_host_facts("firmware=1\nfirmware_env=UEFI\n", Path::new("C:\\"));
        assert_eq!(registry_wins.firmware, FirmwareMode::Bios);
        let off = parse_windows_host_facts("shell_bitlocker=2\n", Path::new("C:\\"));
        assert_eq!(off.staging_volume_encrypted, Some(false));
        let on = parse_windows_host_facts("shell_bitlocker=1\n", Path::new("C:\\"));
        assert_eq!(on.staging_volume_encrypted, Some(true));
        let elevated_wins = parse_windows_host_facts(
            "bitlocker_volume_status=FullyEncrypted\nshell_bitlocker=2\n",
            Path::new("C:\\"),
        );
        assert_eq!(elevated_wins.staging_volume_encrypted, Some(true));
    }

    #[test]
    fn staging_root_must_be_a_drive_root() {
        assert_eq!(validate_staging_root(Path::new("d:")).unwrap(), "D:\\");
        assert_eq!(validate_staging_root(Path::new("C:\\")).unwrap(), "C:\\");
        assert!(validate_staging_root(Path::new("C:\\Users")).is_err());
        assert!(validate_staging_root(Path::new("/")).is_err());
    }

    #[test]
    fn reads_display_order_and_boot_sequence() {
        assert_eq!(
            bcd_element_guids(FWBOOTMGR_ENUM, "displayorder"),
            vec![
                "{9dea862c-5cdd-4e70-acc1-f32b344d4795}",
                "{d7b6c2a0-1111-2222-3333-444455556666}"
            ]
        );
        assert!(bcd_element_guids(FWBOOTMGR_ENUM, "bootsequence").is_empty());
        let armed = format!(
            "{FWBOOTMGR_ENUM}bootsequence            {{ABCDEF01-2345-6789-abcd-ef0123456789}}\n"
        );
        assert_eq!(
            bcd_element_guids(&armed, "bootsequence"),
            vec!["{abcdef01-2345-6789-abcd-ef0123456789}"]
        );
    }

    #[test]
    fn backend_issues_the_expected_bcdedit_sequence() {
        let armed = Rc::new(RefCell::new(false));
        let flag = Rc::clone(&armed);
        let runner = ScriptedCommandRunner::new(move |line| {
            if line.starts_with("bcdedit /copy") {
                ScriptedCommandRunner::ok(
                    "The entry was successfully copied to {abcdef01-2345-6789-abcd-ef0123456789}.",
                )
            } else if line.starts_with("bcdedit /set {fwbootmgr} bootsequence") {
                *flag.borrow_mut() = true;
                ScriptedCommandRunner::ok("The operation completed successfully.")
            } else if line == "bcdedit /enum {fwbootmgr} /v" {
                let mut text = FWBOOTMGR_ENUM.to_string();
                if *flag.borrow() {
                    text.push_str(
                        "bootsequence            {abcdef01-2345-6789-abcd-ef0123456789}\n",
                    );
                }
                ScriptedCommandRunner::ok(&text)
            } else {
                ScriptedCommandRunner::ok("The operation completed successfully.")
            }
        });
        let mut backend = WindowsHostBootBackend::new(runner);
        let mount = EspMount {
            path: PathBuf::from("Z:\\"),
            mounted_by_us: true,
        };
        let before = backend.boot_order().unwrap();
        let entry = backend
            .create_entry(
                "NoUSB One-Shot Installer",
                "\\EFI\\NoUSB\\BOOTX64.EFI",
                &mount,
            )
            .unwrap();
        assert_eq!(entry, "{abcdef01-2345-6789-abcd-ef0123456789}");
        backend.arm_one_shot(&entry).unwrap();
        assert_eq!(
            backend.pending_one_shot().unwrap().as_deref(),
            Some(entry.as_str())
        );
        assert_eq!(backend.boot_order().unwrap(), before);
        backend.clear_one_shot().unwrap();
        backend.delete_entry(&entry).unwrap();
        let calls = backend.runner.calls.join("\n");
        assert!(calls.contains("bcdedit /copy {bootmgr} /d NoUSB One-Shot Installer"));
        assert!(calls.contains(&format!(
            "bcdedit /set {entry} path \\EFI\\NoUSB\\BOOTX64.EFI"
        )));
        assert!(calls.contains(&format!("bcdedit /set {{fwbootmgr}} bootsequence {entry}")));
        assert!(calls.contains("bcdedit /deletevalue {fwbootmgr} bootsequence"));
        assert!(calls.contains(&format!("bcdedit /delete {entry}")));
        // The persistent order is never written.
        assert!(!calls.contains("displayorder"));
        assert!(!calls.contains("/default"));
    }

    #[test]
    fn copy_that_lands_in_display_order_is_removed_again() {
        let runner = ScriptedCommandRunner::new(|line| {
            if line.starts_with("bcdedit /copy") {
                ScriptedCommandRunner::ok("copied to {abcdef01-2345-6789-abcd-ef0123456789}.")
            } else if line == "bcdedit /enum {fwbootmgr} /v" {
                ScriptedCommandRunner::ok(&FWBOOTMGR_ENUM.replace(
                    "timeout",
                    "                        {abcdef01-2345-6789-abcd-ef0123456789}\ntimeout",
                ))
            } else {
                ScriptedCommandRunner::ok("ok")
            }
        });
        let mut backend = WindowsHostBootBackend::new(runner);
        let mount = EspMount {
            path: PathBuf::from("Z:\\"),
            mounted_by_us: true,
        };
        backend
            .create_entry("NoUSB", "\\EFI\\NoUSB\\BOOTX64.EFI", &mount)
            .unwrap();
        assert!(backend.runner.calls.iter().any(|call| call
            == "bcdedit /set {fwbootmgr} displayorder {abcdef01-2345-6789-abcd-ef0123456789} /remove"));
    }

    #[test]
    fn display_order_removal_failure_deletes_copied_entry() {
        let runner = ScriptedCommandRunner::new(|line| {
            if line.starts_with("bcdedit /copy") {
                ScriptedCommandRunner::ok("copied to {abcdef01-2345-6789-abcd-ef0123456789}.")
            } else if line == "bcdedit /enum {fwbootmgr} /v" {
                ScriptedCommandRunner::ok(&FWBOOTMGR_ENUM.replace(
                    "timeout",
                    "                        {abcdef01-2345-6789-abcd-ef0123456789}\ntimeout",
                ))
            } else if line.contains("displayorder") && line.contains("/remove") {
                CommandOutput {
                    stdout: String::new(),
                    stderr: "access denied".into(),
                    success: false,
                }
            } else {
                ScriptedCommandRunner::ok("ok")
            }
        });
        let mut backend = WindowsHostBootBackend::new(runner);
        let mount = EspMount {
            path: PathBuf::from("Z:\\"),
            mounted_by_us: true,
        };
        let err = backend
            .create_entry("NoUSB", "\\EFI\\NoUSB\\BOOTX64.EFI", &mount)
            .unwrap_err();
        assert!(err.to_string().contains("access denied"));
        assert!(backend
            .runner
            .calls
            .iter()
            .any(|call| call == "bcdedit /delete {abcdef01-2345-6789-abcd-ef0123456789}"));
    }

    #[test]
    fn unmount_esp_unmounts_mount_path_when_mounted_letter_is_none() {
        let runner = ScriptedCommandRunner::new(|_| ScriptedCommandRunner::ok("ok"));
        let mut backend = WindowsHostBootBackend::new(runner);
        assert!(backend.mounted_letter.is_none());
        let mount = EspMount {
            path: PathBuf::from("Y:\\"),
            mounted_by_us: true,
        };
        backend.unmount_esp(&mount).unwrap();
        assert_eq!(backend.runner.calls, vec!["mountvol Y: /D"]);
        assert!(backend.mounted_letter.is_none());
    }

    #[test]
    fn unmount_esp_clears_matching_mounted_letter() {
        let runner = ScriptedCommandRunner::new(|_| ScriptedCommandRunner::ok("ok"));
        let mut backend = WindowsHostBootBackend::new(runner);
        backend.mounted_letter = Some('Y');
        let mount = EspMount {
            path: PathBuf::from("Y:\\"),
            mounted_by_us: true,
        };
        backend.unmount_esp(&mount).unwrap();
        assert_eq!(backend.runner.calls, vec!["mountvol Y: /D"]);
        assert!(backend.mounted_letter.is_none());
    }

    #[test]
    fn create_entry_when_both_set_path_and_remove_fail_reports_both_and_attempts_delete() {
        let runner = ScriptedCommandRunner::new(|line| {
            if line.starts_with("bcdedit /copy") {
                ScriptedCommandRunner::ok(
                    "The entry was successfully copied to {abcdef01-2345-6789-abcd-ef0123456789}.",
                )
            } else if line.contains("path") {
                CommandOutput {
                    stdout: String::new(),
                    stderr: "set path failed".into(),
                    success: false,
                }
            } else if line == "bcdedit /enum {fwbootmgr} /v" {
                ScriptedCommandRunner::ok(&FWBOOTMGR_ENUM.replace(
                    "timeout",
                    "                        {abcdef01-2345-6789-abcd-ef0123456789}\ntimeout",
                ))
            } else if line.contains("displayorder") && line.contains("/remove") {
                CommandOutput {
                    stdout: String::new(),
                    stderr: "remove displayorder failed".into(),
                    success: false,
                }
            } else if line.starts_with("bcdedit /delete") {
                ScriptedCommandRunner::ok("deleted")
            } else {
                ScriptedCommandRunner::ok("ok")
            }
        });
        let mut backend = WindowsHostBootBackend::new(runner);
        let mount = EspMount {
            path: PathBuf::from("Z:\\"),
            mounted_by_us: true,
        };
        let err = backend
            .create_entry("NoUSB", "\\EFI\\NoUSB\\BOOTX64.EFI", &mount)
            .unwrap_err();
        let err_text = err.to_string();
        assert!(
            err_text.contains("set path failed"),
            "error should report set path failure: {err_text}"
        );
        assert!(
            err_text.contains("remove displayorder failed"),
            "error should report remove displayorder failure: {err_text}"
        );
        assert!(
            backend
                .runner
                .calls
                .iter()
                .any(|call| call == "bcdedit /delete {abcdef01-2345-6789-abcd-ef0123456789}"),
            "delete must be attempted for the created entry"
        );
    }

    #[test]
    fn create_entry_when_delete_fails_after_error_reports_orphaned_entry() {
        let runner = ScriptedCommandRunner::new(|line| {
            if line.starts_with("bcdedit /copy") {
                ScriptedCommandRunner::ok(
                    "The entry was successfully copied to {abcdef01-2345-6789-abcd-ef0123456789}.",
                )
            } else if line.contains("path") {
                CommandOutput {
                    stdout: String::new(),
                    stderr: "set path failed".into(),
                    success: false,
                }
            } else if line == "bcdedit /enum {fwbootmgr} /v" {
                ScriptedCommandRunner::ok(FWBOOTMGR_ENUM)
            } else if line.starts_with("bcdedit /delete") {
                CommandOutput {
                    stdout: "access denied to bcd store".into(),
                    stderr: "fatal error".into(),
                    success: false,
                }
            } else {
                ScriptedCommandRunner::ok("ok")
            }
        });
        let mut backend = WindowsHostBootBackend::new(runner);
        let mount = EspMount {
            path: PathBuf::from("Z:\\"),
            mounted_by_us: true,
        };
        let err = backend
            .create_entry("NoUSB", "\\EFI\\NoUSB\\BOOTX64.EFI", &mount)
            .unwrap_err();
        let err_text = err.to_string();
        assert!(
            err_text.contains("set path failed"),
            "error should report initial cause: {err_text}"
        );
        assert!(
            err_text.contains("could not be deleted"),
            "error should warn that entry could not be deleted: {err_text}"
        );
        assert!(
            err_text.contains("{abcdef01-2345-6789-abcd-ef0123456789}"),
            "error should include the orphaned entry guid: {err_text}"
        );
        assert!(
            err_text.contains("fatal error") || err_text.contains("access denied to bcd store"),
            "error should include delete stderr/stdout: {err_text}"
        );
        assert!(
            backend
                .runner
                .calls
                .iter()
                .any(|call| call == "bcdedit /delete {abcdef01-2345-6789-abcd-ef0123456789}"),
            "delete must have been attempted"
        );
    }
}
