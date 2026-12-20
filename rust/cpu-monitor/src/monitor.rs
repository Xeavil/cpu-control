use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LUID,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
    SE_DEBUG_NAME, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION,
    TOKEN_PRIVILEGES, TOKEN_QUERY, TokenElevation,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TEMP_CACHE_OK: Duration = Duration::from_secs(2);
const TEMP_CACHE_RETRY: Duration = Duration::from_secs(10);

const IOCTL_INB: u32 = 0x9c402004;
const IOCTL_OUTB: u32 = 0x9c402008;
const EC_DATA_PORT: u8 = 0x62;
const EC_CMD_PORT: u8 = 0x66;
const EC_CMD_READ: u8 = 0x80;
const EC_CPU_TEMP_REG: u8 = 0x68;

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub percent: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub temp_c: Option<f32>,
    pub memory: MemoryInfo,
}

pub fn get_memory_info() -> MemoryInfo {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut ms) }.is_err() || ms.ullTotalPhys == 0 {
        return MemoryInfo::default();
    }
    let used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys);
    MemoryInfo {
        total_bytes: ms.ullTotalPhys,
        percent: ((used as f64 / ms.ullTotalPhys as f64) * 100.0).round() as u32,
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn request_elevation() -> bool {
    if std::env::args().any(|arg| arg == "--elevated") {
        return false;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cpu_monitor.exe"));
    let exe_w = wide(&exe.to_string_lossy());
    let op_w = wide("runas");
    let params_w = wide("--elevated");
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::PCWSTR(op_w.as_ptr()),
            windows::core::PCWSTR(exe_w.as_ptr()),
            windows::core::PCWSTR(params_w.as_ptr()),
            windows::core::PCWSTR::null(),
            SW_HIDE,
        )
    };
    (result.0 as isize) > 32
}

fn enable_debug_privilege() {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(windows::core::PCWSTR::null(), SE_DEBUG_NAME, &mut luid).is_ok() {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

pub fn clean_memory() -> (u32, u32, u32, u32) {
    let before = get_memory_info();
    enable_debug_privilege();
    let mut trimmed = 0u32;
    let mut total = 0u32;
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let pid = entry.th32ProcessID;
                    if pid != 0 {
                        total += 1;
                        if let Ok(handle) = OpenProcess(
                            PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                            false,
                            pid,
                        ) {
                            if EmptyWorkingSet(handle).is_ok() {
                                trimmed += 1;
                            }
                            let _ = CloseHandle(handle);
                        }
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
    let after = get_memory_info();
    (before.percent, after.percent, trimmed, total)
}

struct InpOut {
    handle: HANDLE,
}

impl InpOut {
    fn open() -> Option<Self> {
        let path: Vec<u16> = r"\\.\inpoutx64"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let handle = CreateFileW(
                windows::core::PCWSTR(path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?;
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            Some(Self { handle })
        }
    }

    fn inb(&self, port: u8) -> Option<u8> {
        let input = [port, 0u8];
        let mut output = [0u8; 1];
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_INB,
                Some(input.as_ptr() as *const c_void),
                input.len() as u32,
                Some(output.as_mut_ptr() as *mut c_void),
                output.len() as u32,
                Some(&mut returned),
                None,
            )
            .ok()?;
        }
        Some(output[0])
    }

    fn outb(&self, port: u8, value: u8) -> Option<()> {
        let input = [port, 0u8, value, 0u8];
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_OUTB,
                Some(input.as_ptr() as *const c_void),
                input.len() as u32,
                None,
                0,
                Some(&mut returned),
                None,
            )
            .ok()?;
        }
        Some(())
    }
}

impl Drop for InpOut {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

fn wait_ec<F: Fn(u8) -> bool>(io: &InpOut, cond: F) -> Option<()> {
    for _ in 0..500 {
        let status = io.inb(EC_CMD_PORT)?;
        if cond(status) {
            return Some(());
        }
        thread::sleep(Duration::from_micros(500));
    }
    None
}

fn ec_read_byte(io: &InpOut, reg: u8) -> Option<u8> {
    wait_ec(io, |s| s & 0x02 == 0)?;
    io.outb(EC_CMD_PORT, EC_CMD_READ)?;
    wait_ec(io, |s| s & 0x02 == 0)?;
    io.outb(EC_DATA_PORT, reg)?;
    wait_ec(io, |s| s & 0x02 == 0)?;
    thread::sleep(Duration::from_micros(500));
    io.inb(EC_DATA_PORT)
}

fn is_msi_hardware() -> bool {
    let Ok(key) =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")
    else {
        return false;
    };
    let manufacturer = key
        .get_value::<String, _>("SystemManufacturer")
        .unwrap_or_default()
        .to_lowercase();
    let board = key
        .get_value::<String, _>("BaseBoardManufacturer")
        .unwrap_or_default()
        .to_lowercase();
    manufacturer.contains("micro-star")
        || manufacturer.contains("msi")
        || board.contains("micro-star")
        || board.contains("msi")
}

pub struct TempReader {
    ec: Option<InpOut>,
    ps_value: Option<f32>,
    ps_last_query: Option<Instant>,
}

impl Default for TempReader {
    fn default() -> Self {
        let ec = if is_msi_hardware() {
            InpOut::open()
        } else {
            None
        };
        Self {
            ec,
            ps_value: None,
            ps_last_query: None,
        }
    }
}

impl TempReader {
    pub fn sample(&mut self) -> Option<f32> {
        if let Some(io) = &self.ec {
            if let Some(raw) = ec_read_byte(io, EC_CPU_TEMP_REG) {
                if raw > 0 && raw < 120 {
                    return Some(raw as f32);
                }
            }
        }

        let interval = if self.ps_value.is_some() {
            TEMP_CACHE_OK
        } else {
            TEMP_CACHE_RETRY
        };
        let stale = self
            .ps_last_query
            .map_or(true, |t| t.elapsed() >= interval);
        if stale {
            self.ps_last_query = Some(Instant::now());
            self.ps_value = query_cpu_temperature();
        }
        self.ps_value
    }
}

fn query_cpu_temperature() -> Option<f32> {
    let script = r#"
$t = $null
try {
    $s = Get-CimInstance -Namespace 'root/LibreHardwareMonitor' -ClassName Sensor -ErrorAction Stop |
        Where-Object { $_.SensorType -eq 'Temperature' -and $_.Name -match 'CPU|Package|Tctl|Tdie' } |
        Sort-Object Value -Descending | Select-Object -First 1
    if ($s -and $s.Value -gt 0) { $t = [double]$s.Value }
} catch {}
if ($null -eq $t) {
    try {
        $s = Get-CimInstance -Namespace 'root/OpenHardwareMonitor' -ClassName Sensor -ErrorAction Stop |
            Where-Object { $_.SensorType -eq 'Temperature' -and $_.Name -match 'CPU|Package' } |
            Sort-Object Value -Descending | Select-Object -First 1
        if ($s -and $s.Value -gt 0) { $t = [double]$s.Value }
    } catch {}
}
if ($null -eq $t) {
    try {
        $z = Get-CimInstance -Namespace 'root/WMI' -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction Stop |
            Select-Object -ExpandProperty CurrentTemperature
        if ($z) {
            $max = ($z | Measure-Object -Maximum).Maximum
            $t = [math]::Round(($max / 10) - 273.15, 1)
        }
    } catch {}
}
if ($null -ne $t -and $t -gt 0 -and $t -lt 150) { Write-Output $t }
"#;
    let mut cmd = Command::new("powershell");
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-Command")
        .arg(script);
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let value: f32 = text.trim().parse().ok()?;
    if value.is_finite() && value > 0.0 && value < 150.0 {
        Some((value * 10.0).round() / 10.0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_reads() {
        let mem = get_memory_info();
        assert!(mem.total_bytes > 0);
        assert!(mem.percent <= 100);
    }

    #[test]
    fn clean_memory_runs() {
        let (before, after, trimmed, total) = clean_memory();
        println!("clean_memory: {before}% -> {after}% ({trimmed}/{total} processes)");
        assert!(before <= 100 && after <= 100);
        assert!(trimmed <= total);
    }

    #[test]
    fn ec_probe_if_available() {
        if !is_msi_hardware() {
            return;
        }
        let Some(io) = InpOut::open() else {
            return;
        };
        if let Some(v) = ec_read_byte(&io, EC_CPU_TEMP_REG) {
            assert!(v > 0 && v < 120, "unexpected EC temp reading: {v}");
        }
    }
}
