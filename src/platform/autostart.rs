use std::ffi::OsString;
use std::io;
use std::mem::size_of_val;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND,
    RRF_RT_REG_SZ,
};

use crate::config::localization::tr;

pub const ARGUMENT: &str = "--trans-autostart";
pub const LEGACY_ARGUMENT: &str = "--autostart";
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("Thaintus.Trans");
const MAX_COMMAND: usize = 260;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Disabled,
    Enabled,
    OtherLocation,
}

pub(crate) fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|error| {
        format!(
            "{} {error}",
            tr("无法获取 Trans 程序路径", "Cannot locate Trans.exe")
        )
    })
}

fn command(exe: &Path) -> Result<Vec<u16>, String> {
    let mut line = OsString::from("\"");
    line.push(exe);
    line.push("\" ");
    line.push(ARGUMENT);
    let mut data: Vec<_> = line.encode_wide().collect();
    if data.len() > MAX_COMMAND {
        return Err(tr(
            "开机自启命令过长，请将 Trans 移至路径较短的目录后重试",
            "The startup command is too long. Move Trans to a shorter path and try again.",
        )
        .into());
    }
    data.push(0);
    Ok(data)
}

// 只管理 Trans 自己登记的带引号路径和启动参数，保留同名的其他命令
fn registered_exe(data: &[u16], current: &Path) -> Option<PathBuf> {
    let quoted = data.strip_prefix(&[b'"' as u16])?;
    let end = quoted.iter().position(|&ch| ch == b'"' as u16)?;
    if quoted[..end].contains(&0) {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&quoted[..end]));
    let argument = quoted[end + 1..]
        .strip_prefix(&[b' ' as u16])?
        .strip_suffix(&[0])?;
    let has_arg = |value: &str| argument.iter().copied().eq(value.encode_utf16());
    // 旧参数也可能由其他程序使用，仅兼容当前路径和原名 Trans.exe
    let legacy = has_arg(LEGACY_ARGUMENT)
        && (path.as_os_str().eq_ignore_ascii_case(current.as_os_str())
            || path
                .file_name()?
                .eq_ignore_ascii_case(std::ffi::OsStr::new("Trans.exe")));
    (path.is_absolute() && (has_arg(ARGUMENT) || legacy)).then_some(path)
}

pub fn state() -> Result<State, String> {
    let mut data = [0u16; MAX_COMMAND + 1];
    let mut bytes = size_of_val(&data) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Ok(State::Disabled),
        ERROR_SUCCESS => {}
        code => {
            return Err(format!(
                "{} {}",
                tr("无法读取开机自启设置", "Cannot read the startup setting"),
                io::Error::from_raw_os_error(code as i32)
            ))
        }
    }
    let current = current_exe()?;
    let exe = registered_exe(&data[..bytes as usize / 2], &current).ok_or_else(|| {
        tr(
            "同名 Windows 启动项已被其他命令占用，请检查启动项 Thaintus.Trans",
            "Another command uses the Windows startup entry Thaintus.Trans. Check the entry before trying again.",
        ).to_owned()
    })?;
    Ok(
        if exe.as_os_str().eq_ignore_ascii_case(current.as_os_str()) {
            State::Enabled
        } else {
            State::OtherLocation
        },
    )
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let previous = state()?;
    let result = if enabled {
        if previous == State::Enabled {
            return Ok(());
        }
        let data = command(&current_exe()?)?;
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                REG_SZ,
                data.as_ptr().cast(),
                size_of_val(data.as_slice()) as u32,
            )
        }
    } else {
        if previous == State::Disabled {
            return Ok(());
        }
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) }
    };
    if !enabled && matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(());
    }
    if result != ERROR_SUCCESS {
        return Err(format!(
            "{} {}",
            tr("无法更新开机自启设置", "Cannot change the startup setting"),
            io::Error::from_raw_os_error(result as i32)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_command_preserves_the_full_path_and_rejects_other_commands() {
        let exe = Path::new(r"C:\应用 程序\Trans.exe");
        let data = command(exe).unwrap();
        assert_eq!(registered_exe(&data, exe).as_deref(), Some(exe));
        for other in [
            r#""C:\应用 程序\Trans.exe""#,
            r#""Trans.exe" --autostart"#,
            r#""C:\应用 程序\Trans.exe" --autostart --smoke-test"#,
            r#""Trans.exe" --trans-autostart"#,
            r#""C:\应用 程序\Trans.exe" --trans-autostart --smoke-test"#,
        ] {
            let raw: Vec<_> = other.encode_utf16().chain([0]).collect();
            assert!(registered_exe(&raw, exe).is_none());
        }
    }

    #[test]
    fn unrelated_autostart_command_is_not_a_moved_trans() {
        let current = Path::new(r"C:\Tools\Trans.exe");
        let raw: Vec<_> =
            r#""C:\Tools\OtherApp.exe" --autostart"#.encode_utf16().chain([0]).collect();
        assert!(registered_exe(&raw, current).is_none());
        let old = Path::new(r"C:\Old\Trans.exe");
        let legacy: Vec<_> =
            r#""C:\Old\Trans.exe" --autostart"#.encode_utf16().chain([0]).collect();
        assert_eq!(registered_exe(&legacy, current).as_deref(), Some(old));
        let renamed = Path::new(r"C:\Old\Trans-portable.exe");
        assert_eq!(
            registered_exe(&command(renamed).unwrap(), current).as_deref(),
            Some(renamed)
        );
    }

    #[test]
    fn startup_length_limit_includes_quotes_and_argument() {
        let path = Path::new(r"C:\Trans.exe");
        let spare = MAX_COMMAND + 1 - command(path).unwrap().len();
        let limit = format!(r"C:\{}Trans.exe", "中".repeat(spare));
        assert_eq!(command(Path::new(&limit)).unwrap().len(), MAX_COMMAND + 1);
        assert!(command(Path::new(&format!("{limit}x"))).is_err());
    }
}
