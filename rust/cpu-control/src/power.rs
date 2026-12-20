use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Output};

use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, PowerEnumerate,
    PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerReadFriendlyName,
    PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex, ProcessorInformation,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RegType};
use winreg::{RegKey, RegValue};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const GPU_PREF_PATH: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

const SUBGROUP_PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const SETTING_MAX: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);
const SETTING_MIN: GUID = GUID::from_u128(0x893dee8e_2bef_41e0_89c6_b55d0929964c);
const SETTING_BOOST: GUID = GUID::from_u128(0xbe337238_0d82_4146_a960_4f3749d470c7);
const DEFAULT_SCHEME: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const DEFAULT_SCHEME_GUID: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const BOOST_BACKUP_PATH: &str = r"Software\CpuControl";

pub fn log(msg: &str) {
    cpu_common::log_line("cpu_control_rs.log", msg);
}

#[derive(Clone, Debug, Default)]
pub struct CpuInfo {
    pub name: String,
    pub max_clock_speed: u64,
    pub cores: u64,
    pub threads: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct ProcessorState {
    pub ac: u32,
}

impl Default for ProcessorState {
    fn default() -> Self {
        Self { ac: 100 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Frequency {
    pub current_mhz: u64,
}

#[derive(Clone, Debug, Default)]
pub struct PowerScheme {
    pub guid: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub vendor: String,
    pub vram: u64,
    pub preferred: bool,
}

fn hidden_output(mut cmd: ProcessCommand) -> Option<Output> {
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().ok()
}

fn ps_json(script: &str) -> Option<Value> {
    let mut cmd = ProcessCommand::new("powershell");
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-Command")
        .arg(script);
    let output = hidden_output(cmd)?;
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(text.trim()).ok()
}

fn first_object(value: &Value) -> Option<&Value> {
    match value {
        Value::Array(items) => items.first(),
        Value::Object(_) => Some(value),
        _ => None,
    }
}

fn as_array(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(_) => vec![value],
        _ => Vec::new(),
    }
}

fn u64_field(obj: &Value, key: &str) -> u64 {
    obj.get(key).and_then(Value::as_u64).unwrap_or(0)
}

pub fn get_cpu_info() -> Option<CpuInfo> {
    let script = "Get-CimInstance Win32_Processor | Select-Object Name,MaxClockSpeed,NumberOfCores,NumberOfLogicalProcessors | ConvertTo-Json";
    if let Some(obj) = ps_json(script).as_ref().and_then(first_object) {
        return Some(CpuInfo {
            name: obj
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .trim()
                .to_string(),
            max_clock_speed: u64_field(obj, "MaxClockSpeed"),
            cores: u64_field(obj, "NumberOfCores"),
            threads: u64_field(obj, "NumberOfLogicalProcessors"),
        });
    }

    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .ok();
    let name = key
        .as_ref()
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString").ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "Unknown".to_string());
    let max_clock_speed = key
        .as_ref()
        .and_then(|k| k.get_value::<u32, _>("~MHz").ok())
        .map(u64::from)
        .unwrap_or(0);
    let threads = std::thread::available_parallelism()
        .map(|v| v.get() as u64)
        .unwrap_or(0);
    Some(CpuInfo {
        name,
        max_clock_speed,
        cores: 0,
        threads,
    })
}

fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

unsafe fn active_scheme_guid() -> Option<GUID> {
    let mut ptr: *mut GUID = std::ptr::null_mut();
    let ret = unsafe { PowerGetActiveScheme(None, &mut ptr) };
    if ret.0 != 0 || ptr.is_null() {
        return None;
    }
    let guid = unsafe { *ptr };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(ptr as *mut c_void)));
    }
    Some(guid)
}

unsafe fn read_friendly_name(guid: &GUID) -> Option<String> {
    let mut size = 0u32;
    let first = unsafe { PowerReadFriendlyName(None, Some(guid), None, None, None, &mut size) };
    if first.0 != 0 && first.0 != 234 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ret = unsafe {
        PowerReadFriendlyName(
            None,
            Some(guid),
            None,
            None,
            Some(buf.as_mut_ptr()),
            &mut size,
        )
    };
    if ret.0 != 0 {
        return None;
    }
    let words: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
    let name = String::from_utf16_lossy(&words[..end]).trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

pub fn get_power_schemes() -> Vec<PowerScheme> {
    let mut schemes = Vec::new();
    unsafe {
        let mut index = 0u32;
        while index < 256 {
            let mut guid = GUID::from_u128(0);
            let mut size = size_of::<GUID>() as u32;
            let ret = PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut guid as *mut GUID as *mut u8),
                &mut size,
            );
            if ret.0 != 0 || size < 16 {
                break;
            }
            let guid_str = guid_to_string(&guid);
            let name = read_friendly_name(&guid).unwrap_or_else(|| guid_str.clone());
            schemes.push(PowerScheme {
                guid: guid_str,
                name,
            });
            index += 1;
        }
    }
    schemes
}

pub fn get_current_scheme_guid() -> String {
    unsafe { active_scheme_guid() }
        .map(|g| guid_to_string(&g))
        .unwrap_or_else(|| DEFAULT_SCHEME_GUID.to_string())
}

pub fn get_processor_state(alias: &str) -> ProcessorState {
    let scheme = unsafe { active_scheme_guid() }.unwrap_or(DEFAULT_SCHEME);
    let setting = if alias == "max" { SETTING_MAX } else { SETTING_MIN };
    let mut ac = 100u32;
    unsafe {
        let r1 = PowerReadACValueIndex(
            None,
            Some(&scheme),
            Some(&SUBGROUP_PROCESSOR),
            Some(&setting),
            &mut ac,
        );
        if r1.0 != 0 {
            ac = 100;
        }
    }
    ProcessorState { ac }
}

fn write_processor_values(scheme: &GUID, setting: &GUID, ac: u32, dc: u32) -> (u32, u32) {
    unsafe {
        let r1 = PowerWriteACValueIndex(
            None,
            scheme,
            Some(&SUBGROUP_PROCESSOR),
            Some(setting),
            ac,
        );
        let r2 = PowerWriteDCValueIndex(
            None,
            scheme,
            Some(&SUBGROUP_PROCESSOR),
            Some(setting),
            dc,
        );
        (r1.0, r2)
    }
}

fn activate_scheme(scheme: &GUID) -> u32 {
    unsafe { PowerSetActiveScheme(None, Some(scheme)).0 }
}

fn read_processor_values(scheme: &GUID, setting: &GUID) -> Option<(u32, u32)> {
    let mut ac = 0u32;
    let mut dc = 0u32;
    unsafe {
        let r1 = PowerReadACValueIndex(
            None,
            Some(scheme),
            Some(&SUBGROUP_PROCESSOR),
            Some(setting),
            &mut ac,
        );
        let r2 = PowerReadDCValueIndex(
            None,
            Some(scheme),
            Some(&SUBGROUP_PROCESSOR),
            Some(setting),
            &mut dc,
        );
        match (r1.0 == 0, r2 == 0) {
            (true, true) => Some((ac, dc)),
            (true, false) => Some((ac, ac)),
            (false, true) => Some((dc, dc)),
            (false, false) => None,
        }
    }
}

fn save_boost_backup(ac: u32, dc: u32) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok((key, _)) = hkcu.create_subkey(BOOST_BACKUP_PATH) {
        let _ = key.set_value("BoostAc", &ac);
        let _ = key.set_value("BoostDc", &dc);
    }
}

fn load_boost_backup() -> Option<(u32, u32)> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(BOOST_BACKUP_PATH)
        .ok()?;
    let ac = key.get_value::<u32, _>("BoostAc").ok()?;
    let dc = key.get_value::<u32, _>("BoostDc").ok()?;
    Some((ac, dc))
}

fn clear_boost_backup() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok((key, _)) = hkcu.create_subkey(BOOST_BACKUP_PATH) {
        let _ = key.delete_value("BoostAc");
        let _ = key.delete_value("BoostDc");
    }
}

/// When capping max processor state below 100%, Windows may still let the CPU boost
/// past the cap (notably on AMD Ryzen). Disable processor performance boost mode and
/// remember its original values so setting max back to 100% can restore it.
fn disable_boost_values(scheme: &GUID) -> Option<(u32, u32)> {
    let current = read_processor_values(scheme, &SETTING_BOOST);
    if matches!(current, Some((0, 0))) {
        return None;
    }
    let (orig_ac, orig_dc) = current.unwrap_or((1, 1));
    if orig_ac != 0 || orig_dc != 0 {
        save_boost_backup(orig_ac, orig_dc);
    }
    Some((0, 0))
}

fn restore_boost_values() -> Option<(u32, u32)> {
    let backup = load_boost_backup();
    if let Some(pair) = backup {
        clear_boost_backup();
        Some(pair)
    } else {
        None
    }
}

fn set_processor_state(alias: &str, ac: u32, dc: u32) -> Result<(), String> {
    if !is_admin() {
        return Err("需要管理员权限".to_string());
    }
    let scheme = unsafe { active_scheme_guid() }.unwrap_or(DEFAULT_SCHEME);
    let setting = if alias == "max" { SETTING_MAX } else { SETTING_MIN };
    let (e1, e2) = write_processor_values(&scheme, &setting, ac, dc);
    let e3 = activate_scheme(&scheme);
    if e1 == 0 && e2 == 0 && e3 == 0 {
        Ok(())
    } else {
        Err(format!(
            "powercfg failed: ac=0x{:x} dc=0x{:x} active=0x{:x}",
            e1, e2, e3
        ))
    }
}

pub fn set_max_percent(value: u32) -> Result<(), String> {
    if !is_admin() {
        return Err("需要管理员权限".to_string());
    }
    let v = value.min(100);
    let scheme = unsafe { active_scheme_guid() }.unwrap_or(DEFAULT_SCHEME);
    let mut errors = Vec::new();
    let (e1, e2) = write_processor_values(&scheme, &SETTING_MAX, v, v);
    if e1 != 0 || e2 != 0 {
        errors.push(format!("max ac=0x{e1:x} dc=0x{e2:x}"));
    }
    let boost = if v < 100 {
        disable_boost_values(&scheme)
    } else {
        restore_boost_values()
    };
    if let Some((bac, bdc)) = boost {
        let (b1, b2) = write_processor_values(&scheme, &SETTING_BOOST, bac, bdc);
        if b1 != 0 || b2 != 0 {
            errors.push(format!("boost ac=0x{b1:x} dc=0x{b2:x}"));
        }
    }
    let e3 = activate_scheme(&scheme);
    if e3 != 0 {
        errors.push(format!("active=0x{e3:x}"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("powercfg failed: {}", errors.join(", ")))
    }
}

pub fn set_min_percent(value: u32) -> Result<(), String> {
    let v = value.min(100);
    set_processor_state("min", v, v)
}

pub fn preset_values(mode: &str) -> (u32, u32) {
    match mode {
        "powersave" => (0, 50),
        "balanced" => (5, 80),
        "performance" => (10, 100),
        "max" => (100, 100),
        _ => (5, 100),
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

#[derive(Default)]
pub struct UsageSampler {
    prev: Option<(u64, u64, u64)>,
}

impl UsageSampler {
    pub fn sample(&mut self) -> f64 {
        let (mut idle, mut kernel, mut user) = (
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
        );
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err()
        {
            return 0.0;
        }
        let cur = (
            filetime_to_u64(idle),
            filetime_to_u64(kernel),
            filetime_to_u64(user),
        );
        let usage = match self.prev {
            Some((pi, pk, pu)) => {
                let di = cur.0.saturating_sub(pi);
                let dk = cur.1.saturating_sub(pk);
                let du = cur.2.saturating_sub(pu);
                let total = dk + du;
                if total == 0 {
                    0.0
                } else {
                    ((total.saturating_sub(di)) as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
                }
            }
            None => 0.0,
        };
        self.prev = Some(cur);
        (usage * 10.0).round() / 10.0
    }
}

pub struct PerfSampler {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    last_percent: Option<f64>,
}

impl PerfSampler {
    pub fn new() -> Self {
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) == 0 {
                let path = wide(r"\Processor Information(_Total)\% Processor Performance");
                if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
                    counter = PDH_HCOUNTER::default();
                }
            }
        }
        Self {
            query,
            counter,
            last_percent: None,
        }
    }

    pub fn percent_performance(&mut self) -> Option<f64> {
        if self.query.is_invalid() || self.counter.is_invalid() {
            return self.last_percent;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return self.last_percent;
            }
            let mut value = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, None, &mut value) == 0
                && value.CStatus == 0
            {
                let v = value.Anonymous.doubleValue;
                if v.is_finite() && v > 0.0 {
                    self.last_percent = Some(v);
                }
            }
        }
        self.last_percent
    }

    pub fn current_mhz(&mut self, base_mhz: u64) -> Option<u64> {
        if base_mhz == 0 {
            return None;
        }
        let pct = self.percent_performance()?;
        Some((base_mhz as f64 * pct / 100.0).round() as u64)
    }
}

impl Drop for PerfSampler {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

pub fn get_cpu_frequencies() -> Frequency {
    let count = std::thread::available_parallelism()
        .map(|v| v.get())
        .unwrap_or(1)
        .max(1);
    let mut infos = vec![PROCESSOR_POWER_INFORMATION::default(); count];
    let bytes = (count * size_of::<PROCESSOR_POWER_INFORMATION>()) as u32;
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(infos.as_mut_ptr() as *mut c_void),
            bytes,
        )
    };
    if status.0 >= 0 {
        let sum: u64 = infos.iter().map(|p| p.CurrentMhz as u64).sum();
        Frequency {
            current_mhz: sum / count as u64,
        }
    } else {
        Frequency::default()
    }
}

pub fn get_gpu_info() -> Vec<Gpu> {
    let script = "Get-CimInstance Win32_VideoController | Where-Object { $_.Name } | Select-Object Name,AdapterCompatibility,AdapterRAM,Status | ConvertTo-Json";
    let Some(value) = ps_json(script) else {
        return Vec::new();
    };
    as_array(&value)
        .into_iter()
        .map(|obj| Gpu {
            name: obj
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .trim()
                .to_string(),
            vendor: obj
                .get("AdapterCompatibility")
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .to_string(),
            vram: u64_field(obj, "AdapterRAM"),
            preferred: false,
        })
        .collect()
}

pub fn preferred_gpu_names() -> HashSet<String> {
    let mut names = HashSet::new();
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(GPU_PREF_PATH) else {
        return names;
    };
    for item in key.enum_values() {
        if let Ok((name, _)) = item {
            names.insert(name);
        }
    }
    names
}

pub fn set_preferred_gpu(name: &str) -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok((key, _)) = hkcu.create_subkey(GPU_PREF_PATH) else {
        return false;
    };
    let value = RegValue {
        bytes: Cow::Borrowed(&[1u8, 0, 0, 0][..]),
        vtype: RegType::REG_BINARY,
    };
    let ok = key.set_raw_value(name, &value).is_ok();
    log(&format!("set_preferred_gpu({name})={ok}"));
    ok
}

pub fn is_admin() -> bool {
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
            size_of::<TOKEN_ELEVATION>() as u32,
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

pub fn request_elevation() {
    if std::env::args().any(|arg| arg == "--elevated") {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cpu_control_rs.exe"));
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
    if (result.0 as isize) <= 32 {
        log("request_elevation failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_format() {
        assert_eq!(guid_to_string(&DEFAULT_SCHEME), DEFAULT_SCHEME_GUID);
    }

    #[test]
    fn presets() {
        assert_eq!(preset_values("powersave"), (0, 50));
        assert_eq!(preset_values("balanced"), (5, 80));
        assert_eq!(preset_values("performance"), (10, 100));
        assert_eq!(preset_values("max"), (100, 100));
        assert_eq!(preset_values("unknown"), (5, 100));
    }

    #[test]
    fn native_power_reads() {
        let schemes = get_power_schemes();
        assert!(!schemes.is_empty());
        let state = get_processor_state("max");
        assert!(state.ac <= 100);
        let freq = get_cpu_frequencies();
        assert!(freq.current_mhz > 0);
        let mut perf = PerfSampler::new();
        let first = perf.percent_performance();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let second = perf.current_mhz(2501);
        assert!(
            first.is_some() || second.is_some(),
            "PDH percent performance unavailable"
        );
    }

    #[test]
    #[ignore]
    fn boost_roundtrip_manual() {
        set_max_percent(80).expect("cap 80");
        let scheme = unsafe { active_scheme_guid() }.expect("scheme");
        assert_eq!(read_processor_values(&scheme, &SETTING_MAX), Some((80, 80)));
        assert_eq!(
            read_processor_values(&scheme, &SETTING_BOOST),
            Some((0, 0))
        );
        set_max_percent(100).expect("restore 100");
        assert_eq!(
            read_processor_values(&scheme, &SETTING_BOOST),
            Some((1, 1))
        );
        set_max_percent(80).expect("cap 80 final");
    }
}
